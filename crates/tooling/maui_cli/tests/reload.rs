//! Exercise a real Cargo project and a running child without a GUI or device.
#![allow(
    clippy::disallowed_methods,
    reason = "integration tests launch the CLI as a child process"
)]

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

fn project(dir: &Path, name: &str, kind: &str, body: &str) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n[workspace]\n"),
    )
    .unwrap();
    fs::write(dir.join(format!("src/{kind}.rs")), body).unwrap();
}

struct Session {
    child: Child,
    output: Receiver<String>,
}
impl Session {
    fn start(root: &Path, args: &[&str]) -> Self {
        Self::with_stdin(root, args, Stdio::piped())
    }

    fn with_stdin(root: &Path, args: &[&str], stdin: Stdio) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_maui"))
            .args(args)
            .current_dir(root)
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", root.join("target"))
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, output) = mpsc::channel();
        for pipe in [
            Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>,
            Box::new(child.stderr.take().unwrap()),
        ] {
            let tx = tx.clone();
            thread::spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        Self { child, output }
    }

    fn wait_for(&self, expected: &str) -> String {
        let [line] = self.wait_for_all([expected]);
        line
    }

    // The CLI and its child write to separate pipes, in either order.
    fn wait_for_all<const N: usize>(&self, expected: [&str; N]) -> [String; N] {
        let mut lines = [const { String::new() }; N];
        let start = Instant::now();
        let mut log = String::new();
        let timeout = Duration::from_secs(25);
        while let Ok(line) = self
            .output
            .recv_timeout(timeout.saturating_sub(start.elapsed()))
        {
            for (needle, matched) in expected.iter().zip(&mut lines) {
                if line.contains(needle) {
                    matched.clone_from(&line);
                }
            }
            if lines.iter().all(|matched| !matched.is_empty()) {
                return lines;
            }
            log.push_str(&line);
            log.push('\n');
            if start.elapsed() >= timeout {
                break;
            }
        }
        panic!("did not see {expected:?} in {log}");
    }

    fn send(&mut self, key: &str) {
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(key.as_bytes())
            .unwrap();
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn manual_reload_rebuilds_path_dependencies_and_recovers_after_bad_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let app = root.join("app");
    let local = root.join("local");
    project(&local, "local", "lib", "pub const VALUE:u8=1;");
    project(
        &app,
        "demo",
        "main",
        r#"
fn main() {
    println!("started {} {} {}", local::VALUE, std::env::args().nth(1).unwrap(), std::process::id());
    loop {std::thread::park();}
}"#,
    );
    fs::OpenOptions::new()
        .append(true)
        .open(app.join("Cargo.toml"))
        .unwrap()
        .write_all(b"[dependencies]\nlocal={path='../local'}\n")
        .unwrap();
    let mut session = Session::start(
        root,
        &[
            "run",
            "--hot",
            "--manifest-path",
            "app/Cargo.toml",
            "--offline",
            "--",
            "-d",
        ],
    );
    let [first, _] = session.wait_for_all(["started 1 -d", "MAUI run key commands"]);
    let file = local.join("src/lib.rs");
    fs::write(&file, "not valid Rust").unwrap();
    session.send("r");
    session.wait_for("press r or R to retry");
    fs::write(&file, "pub const VALUE:u8=22;").unwrap();
    session.send("r");
    let next = session.wait_for("started 22 -d");
    assert_ne!(
        first.split_whitespace().last(),
        next.split_whitespace().last()
    );
    session.send("R");
    assert_ne!(next, session.wait_for("started 22 -d"));
    session.send("q");
    assert!(session.child.wait().unwrap().success());
}

#[cfg(unix)]
fn assert_input_restored(tty: &fs::File, original: &nix::sys::termios::Termios) {
    use nix::sys::termios::{LocalFlags, tcgetattr};
    let restored = tcgetattr(tty).unwrap();
    // macOS can set PENDIN when canonical input resumes. Check every
    // setting touched by the CLI independently of transient kernel flags.
    let mask = LocalFlags::ICANON | LocalFlags::ECHO | LocalFlags::ISIG;
    assert_eq!(restored.local_flags & mask, original.local_flags & mask);
    assert_eq!(restored.control_chars, original.control_chars);
    assert_eq!(restored.output_flags, original.output_flags);
}

#[cfg(unix)]
#[test]
fn debug_run_accepts_single_keys_and_restores_the_terminal() {
    use nix::{
        pty::openpty,
        sys::termios::{LocalFlags, tcgetattr},
    };
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = |n| {
        format!(
            r#"fn main() {{
        println!("app {n} {{}}", std::process::id());
        loop {{ std::thread::park(); }}
    }}"#
        )
    };
    project(root, "demo", "main", &source(1));
    let pty = openpty(None, None).unwrap();
    let mut input = fs::File::from(pty.master);
    let tty = fs::File::from(pty.slave);
    let original = tcgetattr(&tty).unwrap();
    let mut session =
        Session::with_stdin(root, &["run", "--offline"], tty.try_clone().unwrap().into());
    session.wait_for_all(["app 1 ", "q     Quit."]);
    let flags = tcgetattr(&tty).unwrap().local_flags;
    assert!(!flags.intersects(LocalFlags::ICANON | LocalFlags::ECHO));
    // No newline, and no automatic build just because the file was saved.
    fs::write(root.join("src/main.rs"), source(22)).unwrap();
    input.write_all(b"h").unwrap();
    session.wait_for("q     Quit.");
    assert!(
        session
            .output
            .recv_timeout(Duration::from_millis(400))
            .is_err()
    );
    input.write_all(b"r").unwrap();
    let first = session.wait_for("app 22 ");
    input.write_all(b"R").unwrap();
    assert_ne!(first, session.wait_for("app 22 "));
    input.write_all(b"q").unwrap();
    assert!(session.child.wait().unwrap().success());
    assert_input_restored(&tty, &original);
}

#[cfg(unix)]
#[test]
fn closing_the_app_ends_the_session_and_preserves_its_exit_code() {
    use nix::{pty::openpty, sys::termios::tcgetattr};
    let tmp = tempfile::tempdir().unwrap();
    project(
        tmp.path(),
        "demo",
        "main",
        "fn main() { std::process::exit(42) }",
    );
    let pty = openpty(None, None).unwrap();
    let tty = fs::File::from(pty.slave);
    let original = tcgetattr(&tty).unwrap();
    let mut session = Session::with_stdin(
        tmp.path(),
        &["run", "--offline"],
        tty.try_clone().unwrap().into(),
    );
    session.wait_for("MAUI run key commands");
    assert_eq!(session.child.wait().unwrap().code(), Some(42));
    assert_input_restored(&tty, &original);
}

#[cfg(target_os = "macos")]
#[test]
fn hot_restarts_the_executable_inside_the_macos_bundle() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    project(
        root,
        "demo",
        "main",
        r#"fn main() {
            println!("bundle {} {}", std::process::id(), std::env::current_exe().unwrap().display());
            loop { std::thread::park(); }
        }"#,
    );
    let mut session = Session::start(root, &["run", "-d", "macos", "--hot", "--offline"]);
    let [first, _] = session.wait_for_all(["bundle ", "MAUI run key commands"]);
    assert!(first.ends_with("demo.app/Contents/MacOS/demo"), "{first}");
    session.send("R");
    assert_ne!(first, session.wait_for("bundle "));
    session.send("q");
    assert!(session.child.wait().unwrap().success());
}

#[test]
fn watch_builds_sources_and_assets_without_launching_the_app() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let body = r#"fn main() { std::fs::write("unexpected-launch", "").unwrap(); }"#;
    project(root, "demo", "main", body);
    fs::create_dir(root.join("assets")).unwrap();
    let mut session = Session::start(root, &["build", "--watch", "--offline"]);
    session.wait_for("Watching local sources");
    for (file, data) in [
        ("src/main.rs", format!("{body}\n")),
        ("assets/icon.txt", "icon".into()),
    ] {
        fs::write(root.join(file), data).unwrap();
        session.wait_for("Rebuilding");
        session.wait_for("Finished");
    }
    session.send("q");
    assert!(session.child.wait().unwrap().success());
    assert!(!root.join("unexpected-launch").exists());
}

#[test]
fn clean_only_removes_generated_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    project(root, "demo", "main", "fn main() {}");
    let dir = root.join("build/web");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("index.html");
    fs::write(&file, "keep me").unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_maui"))
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    run(&["clean", "web"]);
    assert!(file.exists());
    fs::write(dir.join(".maui-generated"), "").unwrap();
    run(&["clean", "web", "--dry-run"]);
    assert!(file.exists());
    run(&["clean", "web"]);
    assert!(!dir.exists() && root.join("src/main.rs").exists());
}
