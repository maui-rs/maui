//! The development server exposes only the staged Web build at its deployment path.
use anyhow::{Context, Result};
use maui_build::BaseHref;
use percent_encoding::percent_decode_str;
use std::{
    fs::{self, File},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};
use tiny_http::{Header, Method, Request, Response, Server};

// The dev script and revision endpoint only exist on this preview server.
// A published build never contains a reload client.
pub(super) struct Live {
    revision: Arc<AtomicU64>,
    server: Arc<Server>,
}

impl Live {
    pub(super) fn refresh(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

fn preview_url(mut address: SocketAddr, prefix: &str) -> String {
    if address.ip().is_unspecified() {
        address.set_ip(if address.is_ipv4() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv6Addr::LOCALHOST.into()
        });
    }
    format!("http://{address}{prefix}")
}

#[expect(
    clippy::disallowed_methods,
    reason = "the browser runs independently of the preview server"
)]
fn open_browser(executable: &Path, url: &str) -> Result<()> {
    let mut command = Command::new(executable);
    // Never close the user's browser when the preview is stopped with Ctrl+C.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut browser = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("could not open {url} with {}", executable.display()))?;
    thread::spawn(move || {
        if let Ok(status) = browser.wait()
            && !status.success()
        {
            eprintln!("Browser exited with {status}. Open the preview URL manually.");
        }
    });
    Ok(())
}

pub(super) struct Preview {
    server: Arc<Server>,
    root: PathBuf,
    prefix: String,
    threads: bool,
}

impl Preview {
    pub(super) fn bind(
        root: &Path,
        base: Option<&BaseHref>,
        host: Option<IpAddr>,
        port: Option<u16>,
        threads: bool,
        browser: Option<&Path>,
    ) -> Result<Self> {
        let host = host.unwrap_or(Ipv4Addr::LOCALHOST.into());
        let listener = TcpListener::bind((host, port.unwrap_or(8080)))
            .or_else(|err| {
                if port.is_none() && err.kind() == io::ErrorKind::AddrInUse {
                    TcpListener::bind((host, 0))
                } else {
                    Err(err)
                }
            })
            .context("could not start web preview, check --web-hostname and --web-port")?;
        let address = listener.local_addr()?;
        let server =
            Server::from_listener(listener, None).map_err(|err| anyhow::anyhow!("{err}"))?;
        let root = root.canonicalize()?;
        let prefix = base.map_or("/", BaseHref::as_str);
        let url = preview_url(address, prefix);
        println!("{url}");
        if let Some(executable) = browser {
            open_browser(executable, &url)?;
        }
        Ok(Self {
            server: Arc::new(server),
            root,
            prefix: prefix.to_owned(),
            threads,
        })
    }

    pub(super) fn serve(self) {
        self.run(None);
    }

    pub(super) fn live(self) -> Result<Live> {
        let server = self.server.clone();
        let revision = Arc::new(AtomicU64::new(1));
        let current = revision.clone();
        thread::Builder::new()
            .name("maui-preview".into())
            .spawn(move || self.run(Some(&current)))?;
        Ok(Live { server, revision })
    }

    fn run(self, revision: Option<&AtomicU64>) {
        for request in self.server.incoming_requests() {
            if let Err(error) = respond(
                request,
                &self.root,
                &self.prefix,
                self.threads,
                revision.map(|n| n.load(Ordering::Relaxed)),
            ) {
                eprintln!("Web preview: {error}");
            }
        }
    }
}

fn route(prefix: &str, url: &str) -> Option<String> {
    let raw = url.split('?').next()?;
    let url = percent_decode_str(raw).decode_utf8().ok()?;
    if url == prefix || url == prefix.strip_suffix('/')? {
        Some("index.html".to_owned())
    } else {
        Some(url.strip_prefix(prefix)?.to_owned())
    }
}

fn asset(root: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = root.to_owned();
    for segment in relative.split('/') {
        if segment.is_empty() || segment.starts_with('.') || segment.contains(['\\', ':', '\0']) {
            return None;
        }
        path.push(segment);
    }
    let file = path.canonicalize().ok()?;
    (file.starts_with(root) && file.is_file()).then_some(file)
}

fn live_index(mut html: String, prefix: &str, revision: u64) -> String {
    let script = format!(r#"<script src="{prefix}__maui_reload.js?v={revision}" defer></script>"#);
    let index = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(index, &script);
    html
}

fn respond(
    request: Request,
    root: &Path,
    prefix: &str,
    threads: bool,
    revision: Option<u64>,
) -> io::Result<()> {
    if !matches!(request.method(), Method::Get | Method::Head) {
        return request.respond(Response::empty(405));
    }
    let Some(relative) = route(prefix, request.url()) else {
        return request.respond(Response::empty(404));
    };
    let (mime, mut response) = match (revision, relative.as_str()) {
        (Some(n), "__maui_revision") => (
            "text/plain".to_string(),
            Response::from_string(n.to_string()).boxed(),
        ),
        (Some(_), "__maui_reload.js") => (
            "text/javascript".to_string(),
            Response::from_string(include_str!("reload.js")).boxed(),
        ),
        _ => {
            let Some(path) = asset(root, &relative) else {
                return request.respond(Response::empty(404));
            };
            let mime = mime_guess::from_path(&path)
                .first_or_octet_stream()
                .to_string();
            let response = if let Some(n) = revision
                && path == root.join("index.html")
            {
                Response::from_string(live_index(fs::read_to_string(&path)?, prefix, n)).boxed()
            } else {
                Response::from_file(File::open(path)?).boxed()
            };
            (mime, response)
        }
    };
    let mut header = |name: &str, value: &str| {
        response.add_header(Header::from_bytes(name, value).expect("valid preview header"));
    };
    header("Content-Type", &mime);
    header("Cache-Control", "no-store");
    if threads {
        header("Cross-Origin-Opener-Policy", "same-origin");
        header("Cross-Origin-Embedder-Policy", "require-corp");
    }
    request.respond(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn browser_url_uses_the_listening_port_and_a_reachable_host() -> Result<()> {
        for (listen, host) in [
            ("0.0.0.0:1245", "127.0.0.1"),
            ("[::]:1245", "[::1]"),
            ("192.0.2.1:1245", "192.0.2.1"),
        ] {
            assert_eq!(
                preview_url(listen.parse()?, "/gallery/"),
                format!("http://{host}:1245/gallery/")
            );
        }
        Ok(())
    }

    #[test]
    fn live_preview_keeps_script_and_revision_under_the_base_path() {
        let html = live_index("<html><body>app</body></html>".into(), "/示例/", 3);
        assert!(
            html.contains(r#"<script src="/示例/__maui_reload.js?v=3" defer></script></body>"#)
        );
        assert_eq!(
            route("/示例/", "/%E7%A4%BA%E4%BE%8B/__maui_revision?v=3").as_deref(),
            Some("__maui_revision")
        );
        assert!(route("/示例/", "/__maui_revision").is_none());
    }

    #[test]
    fn preview_is_scoped_to_the_deployment_directory() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?.join("web");
        fs::create_dir(&root)?;
        let index = root.join("index.html");
        fs::write(&index, "")?;
        fs::write(root.join("my file.js"), "")?;
        fs::write(root.join(".maui-generated"), "")?;
        let outside = dir.path().join("file.txt");
        fs::write(&outside, "")?;
        let page = |url| route("/demo/", url).and_then(|path| asset(&root, &path));
        assert_eq!(page("/demo"), Some(index.clone()));
        assert_eq!(page("/demo/?x"), Some(index));
        assert_eq!(route("/", "/").as_deref(), Some("index.html"));
        assert_eq!(
            page("/demo/my%20file.js?v=1"),
            Some(root.join("my file.js"))
        );
        for url in [
            "/",
            "/demox/",
            "/demo//index.html",
            "/demo/%2e%2e/file.txt",
            "/demo/.maui-generated",
            "/demo/..%5cfile.txt",
            "/demo/C:/file.txt",
        ] {
            assert_eq!(page(url), None, "{url}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside, root.join("link.txt"))?;
            assert!(page("/demo/link.txt").is_none());
        }
        Ok(())
    }
}
