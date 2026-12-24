//! The development server exposes only the staged Web build at its deployment path.
use anyhow::{Context, Result};
use futures_util::{
    TryStreamExt,
    future::{Either, select},
};
use http_body_util::{BodyExt, Full, StreamBody, combinators::BoxBody};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Frame, Incoming},
    header::{self, HeaderValue},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use maui_build::BaseHref;
use percent_encoding::percent_decode_str;
use std::{
    convert::Infallible,
    fs::{self, File},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    pin::pin,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};
use tokio::{
    net::TcpListener,
    runtime::{Builder, Runtime},
    sync::{Semaphore, oneshot},
};
use tokio_util::io::ReaderStream;

type Body = BoxBody<Bytes, io::Error>;

// The dev script and revision endpoint only exist on this preview server.
// A published build never contains a reload client.
pub(super) struct Live {
    revision: Arc<AtomicU64>,
    shutdown: Option<(oneshot::Sender<()>, thread::JoinHandle<()>)>,
}

impl Live {
    pub(super) fn refresh(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some((stop, worker)) = self.shutdown.take() {
            let _ = stop.send(());
            // Release the port and all keep-alive connections before returning.
            let _ = worker.join();
        }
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
    runtime: Runtime,
    listener: TcpListener,
    site: Site,
}

struct Site {
    root: PathBuf,
    prefix: String,
    threads: bool,
    revision: Option<Arc<AtomicU64>>,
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
        let runtime = Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let listener = runtime
            .block_on(async {
                match TcpListener::bind((host, port.unwrap_or(8080))).await {
                    Err(err) if port.is_none() && err.kind() == io::ErrorKind::AddrInUse => {
                        TcpListener::bind((host, 0)).await
                    }
                    result => result,
                }
            })
            .context("could not start web preview, check --web-hostname and --web-port")?;
        let address = listener.local_addr()?;
        let root = root.canonicalize()?;
        let prefix = base.map_or("/", BaseHref::as_str);
        let url = preview_url(address, prefix);
        println!("{url}");
        if let Some(executable) = browser {
            open_browser(executable, &url)?;
        }
        Ok(Self {
            runtime,
            listener,
            site: Site {
                root,
                prefix: prefix.to_owned(),
                threads,
                revision: None,
            },
        })
    }

    pub(super) fn serve(self) -> io::Result<()> {
        self.runtime.block_on(self.site.serve(self.listener))
    }

    pub(super) fn live(mut self) -> Result<Live> {
        let revision = Arc::new(AtomicU64::new(1));
        self.site.revision = Some(revision.clone());
        let (stop, stopped) = oneshot::channel();
        let worker = thread::Builder::new()
            .name("maui-preview".into())
            .spawn(move || {
                let serving = pin!(self.site.serve(self.listener));
                if let Either::Right((Err(error), _)) =
                    self.runtime.block_on(select(stopped, serving))
                {
                    eprintln!("Web preview: {error}");
                }
            })?;
        Ok(Live {
            revision,
            shutdown: Some((stop, worker)),
        })
    }
}

impl Site {
    async fn serve(self, listener: TcpListener) -> io::Result<()> {
        let site = Arc::new(self);
        let mut http = http1::Builder::new();
        http.timer(TokioTimer::new());
        // Bound open sockets and in-flight file streams, including slow clients.
        let connections = Arc::new(Semaphore::new(128));
        loop {
            let permit = connections
                .clone()
                .acquire_owned()
                .await
                .expect("semaphore stays open");
            let (stream, _) = listener.accept().await?;
            let site = site.clone();
            let service = service_fn(move |request| site.clone().respond(request));
            let connection = http.serve_connection(TokioIo::new(stream), service);
            tokio::spawn(async move {
                let _permit = permit;
                if let Err(error) = connection.await
                    && !error.is_incomplete_message()
                    && !error.is_closed()
                {
                    eprintln!("Web preview: {error}");
                }
            });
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

fn bytes(data: impl Into<Bytes>) -> Body {
    Full::new(data.into())
        .map_err(|never| match never {})
        .boxed()
}

fn empty(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(bytes(Bytes::new()));
    *response.status_mut() = status;
    response
}

fn content(mime: &'static str, length: u64, body: Body) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, length)
        .body(body)
        .expect("valid preview response headers")
}

fn text(mime: &'static str, data: impl Into<Bytes>) -> Response<Body> {
    let data = data.into();
    content(mime, data.len() as u64, bytes(data))
}

impl Site {
    async fn respond(
        self: Arc<Self>,
        request: Request<Incoming>,
    ) -> Result<Response<Body>, Infallible> {
        let threads = self.threads;
        let mut response = self.response(request).await.unwrap_or_else(|error| {
            eprintln!("Web preview: {error}");
            empty(StatusCode::INTERNAL_SERVER_ERROR)
        });
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if threads {
            headers.insert(
                "cross-origin-opener-policy",
                HeaderValue::from_static("same-origin"),
            );
            headers.insert(
                "cross-origin-embedder-policy",
                HeaderValue::from_static("require-corp"),
            );
        }
        Ok(response)
    }

    async fn response(self: Arc<Self>, request: Request<Incoming>) -> io::Result<Response<Body>> {
        let head = match *request.method() {
            Method::GET => false,
            Method::HEAD => true,
            _ => {
                let mut response = empty(StatusCode::METHOD_NOT_ALLOWED);
                response
                    .headers_mut()
                    .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
                return Ok(response);
            }
        };
        let Some(relative) = route(&self.prefix, request.uri().path()) else {
            return Ok(empty(StatusCode::NOT_FOUND));
        };
        let revision = self.revision.as_ref().map(|n| n.load(Ordering::Relaxed));
        match (revision, relative.as_str()) {
            (Some(n), "__maui_revision") => Ok(text("text/plain", n.to_string())),
            (Some(_), "__maui_reload.js") => Ok(text("text/javascript", include_str!("reload.js"))),
            // Resolve paths and open files off the I/O thread. Only the live index
            // needs to be read in full to inject the reload script.
            _ => tokio::task::spawn_blocking(move || self.file(&relative, revision, head)).await?,
        }
    }

    fn file(
        &self,
        relative: &str,
        revision: Option<u64>,
        head: bool,
    ) -> io::Result<Response<Body>> {
        let Some(path) = asset(&self.root, relative) else {
            return Ok(empty(StatusCode::NOT_FOUND));
        };
        let mime = mime_guess::from_path(&path)
            .first_raw()
            .unwrap_or("application/octet-stream");
        if let Some(n) = revision
            && path == self.root.join("index.html")
        {
            return Ok(text(
                mime,
                live_index(fs::read_to_string(path)?, &self.prefix, n),
            ));
        }
        if head {
            return Ok(content(mime, path.metadata()?.len(), bytes(Bytes::new())));
        }
        let file = File::open(path)?;
        let length = file.metadata()?.len();
        let chunks = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024);
        Ok(content(
            mime,
            length,
            StreamBody::new(chunks.map_ok(Frame::data)).boxed(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpStream,
        time::Duration,
    };

    fn request(address: SocketAddr, target: &str) -> Result<(String, BufReader<TcpStream>)> {
        let timeout = Duration::from_secs(5);
        let mut socket = TcpStream::connect_timeout(&address, timeout)?;
        socket.set_read_timeout(Some(timeout))?;
        write!(
            socket,
            "{target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
        )?;
        let mut reader = BufReader::new(socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            anyhow::ensure!(reader.read_line(&mut headers)? > 0, "incomplete response");
        }
        Ok((headers, reader))
    }

    fn fetch(address: SocketAddr, target: &str) -> Result<(String, Vec<u8>)> {
        let (headers, mut reader) = request(address, target)?;
        let mut body = Vec::new();
        reader.read_to_end(&mut body)?;
        Ok((headers, body))
    }

    #[test]
    fn stalled_wasm_download_does_not_block_assets_reload_or_shutdown() -> Result<()> {
        let root = tempfile::tempdir()?;
        File::create(root.path().join("app.wasm"))?.set_len(64 * 1024 * 1024)?;
        fs::write(root.path().join("index.html"), "<body></body>")?;
        let base = "/gallery/".parse()?;
        let preview = Preview::bind(root.path(), Some(&base), None, Some(0), true, None)?;
        let address = preview.listener.local_addr()?;
        let live = preview.live()?;

        // Leave the bulk response unread so its socket cannot finish writing.
        let (headers, mut stalled) = request(address, "GET /gallery/app.wasm")?;
        assert!(headers.starts_with("HTTP/1.1 200"));
        assert!(headers.contains("content-type: application/wasm\r\n"));
        assert!(headers.contains("content-length: 67108864\r\n"));
        stalled.read_exact(&mut [0; 4])?;

        let (headers, html) = fetch(address, "GET /gallery/?v=1")?;
        assert!(headers.contains("cross-origin-opener-policy: same-origin\r\n"));
        assert!(headers.contains("cross-origin-embedder-policy: require-corp\r\n"));
        assert!(headers.contains("cache-control: no-store\r\n"));
        assert_eq!(
            html,
            live_index("<body></body>".into(), "/gallery/", 1).as_bytes()
        );
        assert_eq!(
            fetch(address, "GET /gallery/__maui_reload.js?v=1")?.1,
            include_bytes!("reload.js")
        );
        live.refresh();
        assert_eq!(fetch(address, "GET /gallery/__maui_revision")?.1, b"2");
        assert_eq!(
            fetch(address, "GET /gallery/")?.1,
            live_index("<body></body>".into(), "/gallery/", 2).as_bytes()
        );
        drop(live);
        assert!(TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_err());
        drop(stalled);
        Ok(())
    }

    #[test]
    fn standalone_preview_streams_files_and_omits_live_routes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let data: Vec<u8> = (0..=255).cycle().take(160_003).collect();
        fs::write(root.path().join("app data.bin"), &data)?;
        fs::write(root.path().join("index.html"), "<body></body>")?;
        let preview = Preview::bind(root.path(), None, None, Some(0), false, None)?;
        let address = preview.listener.local_addr()?;
        preview.runtime.block_on(async move {
            tokio::spawn(preview.site.serve(preview.listener));
            tokio::task::spawn_blocking(move || -> Result<()> {
                let (headers, body) = fetch(address, "GET /app%20data.bin?v=1")?;
                assert_eq!(body, data);
                assert!(!headers.contains("cross-origin-"));
                let (headers, body) = fetch(address, "HEAD /app%20data.bin")?;
                assert!(headers.contains("content-length: 160003\r\n"));
                assert!(body.is_empty());
                assert_eq!(fetch(address, "GET /")?.1, b"<body></body>");
                for path in ["/__maui_revision", "/__maui_reload.js", "/missing"] {
                    assert!(
                        fetch(address, &format!("GET {path}"))?
                            .0
                            .starts_with("HTTP/1.1 404")
                    );
                }
                assert!(fetch(address, "POST /")?.0.starts_with("HTTP/1.1 405"));
                Ok(())
            })
            .await?
        })
    }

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
