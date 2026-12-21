//! Opt-in activation for desktop hosts without a native app delegate.
//! The socket and its owner lock are local to this user's profile.
#[cfg(not(target_os = "macos"))]
use super::{App, Application, ReceivesRelaunch};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(not(target_os = "macos"))]
use std::rc::Rc;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

const LIMIT: usize = 64 * 1024;
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(2));

struct Primary {
    _lock: File,
    path: PathBuf,
    stopping: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Primary {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        // A short local connection wakes the blocking accept without a polling timer.
        if UnixStream::connect(&self.path).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

fn receive(stream: &mut UnixStream, tx: &async_channel::Sender<Vec<String>>) -> anyhow::Result<()> {
    stream.set_read_timeout(TIMEOUT)?;
    stream.set_write_timeout(TIMEOUT)?;
    let mut header = [0u8; 4];
    stream.read_exact(&mut header)?;
    let len = u32::from_le_bytes(header) as usize;
    anyhow::ensure!(len <= LIMIT, "launch data too long");
    let mut payload = vec![0; len];
    stream.read_exact(&mut payload)?;
    let args: Vec<String> = serde_json::from_slice(&payload)?;
    let urls = crate::PlatformInfo::launch_urls(args.into_iter().map(Into::into));
    tx.try_send(urls)
        .map_err(|_| anyhow::anyhow!("activation queue unavailable"))?;
    stream.write_all(&[1])?;
    Ok(())
}

fn acquire(
    dir: &Path,
    id: &str,
    urls: &[String],
    tx: async_channel::Sender<Vec<String>>,
) -> anyhow::Result<Option<Primary>> {
    anyhow::ensure!(
        !id.is_empty()
            && id.len() <= 255
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)),
        "invalid application identifier"
    );
    // Keep the path short on platforms with a small sockaddr_un.
    let key = id.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    let path = dir.join(format!("{key:016x}.sock"));
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        Err(fs::TryLockError::WouldBlock) => {
            let data = serde_json::to_vec(urls)?;
            anyhow::ensure!(data.len() <= LIMIT, "launch data too long");
            let mut attempts = 0;
            let mut stream = loop {
                match UnixStream::connect(&path) {
                    Ok(stream) => break stream,
                    Err(_) if attempts < 40 => {
                        attempts += 1;
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            stream.set_read_timeout(TIMEOUT)?;
            stream.set_write_timeout(TIMEOUT)?;
            stream.write_all(&(data.len() as u32).to_le_bytes())?;
            stream.write_all(&data)?;
            let mut ack = [0];
            stream.read_exact(&mut ack)?;
            anyhow::ensure!(ack == [1], "launch was not accepted");
            return Ok(None);
        }
    }
    if let Err(e) = fs::remove_file(&path)
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(e.into());
    }
    let listener = UnixListener::bind(&path)?;
    let stopping = Arc::new(AtomicBool::new(false));
    let stop = stopping.clone();
    let thread = std::thread::Builder::new()
        .name("maui-activation".into())
        .spawn(move || {
            while !stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let _ = receive(&mut stream, &tx);
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        })?;
    Ok(Some(Primary {
        _lock: lock,
        path,
        stopping,
        thread: Some(thread),
    }))
}

#[cfg(not(target_os = "macos"))]
impl Application {
    /// Run one instance per application ID and local user. Subsequent launches
    /// deliver URLs through `on_open_urls` and then invoke `on_reopen`.
    /// The caller chooses whether to focus an existing window or open a new one.
    pub fn run_single_instance(
        self,
        id: &str,
        launch: impl FnOnce(&mut App) + 'static,
    ) -> anyhow::Result<()> {
        #[cfg(windows)]
        let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        #[cfg(unix)]
        let root = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .or_else(|| std::env::home_dir().map(|p| p.join(".cache")));
        let dir = root
            .ok_or_else(|| anyhow::anyhow!("No user runtime directory"))?
            .join("maui-activation");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let info = fs::symlink_metadata(&dir)?;
            anyhow::ensure!(
                info.is_dir() && info.mode() & 0o077 == 0,
                "Expected a private runtime directory at {}",
                dir.display()
            );
        }
        let urls = crate::PlatformInfo::launch_urls(std::env::args_os().skip(1));
        let (tx, rx) = async_channel::bounded(32);
        let Some(_primary) = acquire(&dir, id, &urls, tx)? else {
            return Ok(());
        };
        self.run(move |cx| {
            cx.set_global(ReceivesRelaunch);
            let weak = Rc::downgrade(&cx.platform);
            cx.foreground_executor()
                .spawn(async move {
                    while let Ok(urls) = rx.recv().await {
                        let Some(platform) = weak.upgrade() else {
                            break;
                        };
                        platform.handle_relaunch(urls);
                    }
                })
                .detach();
            launch(cx);
        });
        Ok(())
    }
}

#[test]
fn second_launch_forwards_urls_and_releases_the_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = async_channel::bounded(3);
    let primary = acquire(dir.path(), "dev.maui", &[], tx.clone())
        .unwrap()
        .unwrap();
    let urls = ["maui://activate/one".to_string(), "--ignored".to_string()];
    assert!(
        acquire(dir.path(), "dev.maui", &urls, tx.clone())
            .unwrap()
            .is_none()
    );
    assert_eq!(rx.try_recv().unwrap(), ["maui://activate/one"]);
    assert!(
        acquire(dir.path(), "dev.maui", &[], tx.clone())
            .unwrap()
            .is_none()
    );
    assert!(rx.try_recv().unwrap().is_empty());
    drop(primary);
    assert!(acquire(dir.path(), "dev.maui", &[], tx).unwrap().is_some());
}
