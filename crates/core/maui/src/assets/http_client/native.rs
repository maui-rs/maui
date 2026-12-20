use super::{AsyncBody, HttpClient, HttpRequest};
use async_lock::{Semaphore, SemaphoreGuardArc};
use std::{io::Read, sync::Arc};

// Keep blocking DNS, TLS and socket I/O off the UI and rendering executors.
// The permit follows the reader, including when a download is abandoned.
struct Download {
    reader: ureq::BodyReader<'static>,
    _slot: SemaphoreGuardArc,
}

impl Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.reader.read(buf)
    }
}

pub(crate) fn native_client() -> Arc<dyn HttpClient> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build(),
    );
    client_with_agent(agent)
}

fn client_with_agent(agent: ureq::Agent) -> Arc<dyn HttpClient> {
    let slots = Arc::new(Semaphore::new(8));
    Arc::new(move |request: HttpRequest| {
        let agent = agent.clone();
        let slots = slots.clone();
        async move {
            let slot = slots.acquire_arc().await;
            blocking::unblock(move || {
                let response = agent
                    .get(request.url.as_str())
                    .config()
                    .timeout_global(Some(request.timeout))
                    .build()
                    .call()?;
                Ok(response.map(|body| {
                    let reader = Download {
                        reader: body.into_reader(),
                        _slot: slot,
                    };
                    AsyncBody::from_reader(blocking::Unblock::with_capacity(64 * 1024, reader))
                }))
            })
            .await
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{AsyncReadExt as _, executor::block_on};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        time::Duration,
    };

    #[test]
    fn native_get_follows_redirects_and_streams_http_errors() -> anyhow::Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?;
        let server = std::thread::spawn(move || -> std::io::Result<()> {
            for (path, response) in [
                (
                    "/start",
                    "302 Found\r\nLocation: /image\r\nContent-Length: 0",
                ),
                ("/image", "404 Not Found\r\nTransfer-Encoding: chunked"),
            ] {
                let (mut stream, _) = listener.accept()?;
                stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut lines = BufReader::new(&stream).lines();
                assert_eq!(lines.next().unwrap()?, format!("GET {path} HTTP/1.1"));
                for line in lines {
                    if line?.is_empty() {
                        break;
                    }
                }
                write!(stream, "HTTP/1.1 {response}\r\nConnection: close\r\n\r\n")?;
                if path == "/image" {
                    stream.write_all(b"3\r\nnot\r\n6\r\n found\r\n0\r\n\r\n")?;
                }
            }
            Ok(())
        });
        // Don't depend on the machine's proxy settings for a loopback test.
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .build();
        let client = client_with_agent(ureq::Agent::new_with_config(agent));
        let mut request = HttpRequest::new(&format!("http://{address}/start"))?;
        request.timeout = Duration::from_secs(5);
        let mut response = block_on(client.get(request))?;
        assert_eq!(response.status(), 404);
        let mut bytes = Vec::new();
        block_on(response.body_mut().read_to_end(&mut bytes))?;
        assert_eq!(bytes, b"not found");
        server.join().unwrap()?;
        Ok(())
    }
}
