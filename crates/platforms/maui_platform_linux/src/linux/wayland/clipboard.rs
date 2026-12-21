use std::{
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd},
};

use calloop::{LoopHandle, PostAction};
use filedescriptor::{FileDescriptor, Pipe};
use wayland_client::{Connection, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::linux::platform::{PIPE_READ_TIMEOUT, clipboard_image, read_fd_with_timeout};
use maui::{ClipboardImagePreferences, ClipboardItem, Image, ImageFormat};

/// Text mime types that we'll offer to other programs.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const FILE_LIST_MIME_TYPE: &str = "text/uri-list";

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

const MAX_IMAGE_READ_ATTEMPTS: usize = 9;

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, ()>,
    self_mime: String,

    // Internal clipboard
    contents: Option<ClipboardItem>,
    primary_contents: Option<ClipboardItem>,

    // External clipboard
    cached_read: Option<ClipboardItem>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>);
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub(super) inner: T,
    mime_types: Vec<String>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub(super) fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
        }
    }

    pub(super) fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    fn read_bytes(&self, connection: &Connection, mime_type: &str) -> Option<Vec<u8>> {
        let pipe = Pipe::new().ok()?;
        self.inner.receive_data(mime_type.to_string(), unsafe {
            // SAFETY: The write end stays open through the receive request.
            BorrowedFd::borrow_raw(pipe.write.as_raw_fd())
        });
        let fd = pipe.read;
        drop(pipe.write);

        connection.flush().ok()?;

        match read_fd_with_timeout(fd, PIPE_READ_TIMEOUT) {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                log::error!("error reading clipboard pipe: {err:?}");
                None
            }
        }
    }

    fn read_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        let mime_type = self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })?;
        let bytes = self.read_bytes(connection, mime_type)?;
        let text_content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(e) => {
                log::error!("Failed to convert clipboard content to UTF-8: {}", e);
                return None;
            }
        };

        // Normalize the text to unix line endings, otherwise
        // copying from eg: firefox inserts a lot of blank
        // lines, and that is super annoying.
        let result = text_content.replace("\r\n", "\n");
        Some(ClipboardItem::new_string(result))
    }

    fn read_image(
        &self,
        connection: &Connection,
        preferences: &ClipboardImagePreferences,
    ) -> Option<ClipboardItem> {
        let mut candidates = self
            .mime_types
            .iter()
            .filter_map(|mime| Some((ImageFormat::from_mime_type(mime)?, mime)))
            .collect::<Vec<_>>();
        candidates.sort_by_key(|(format, _)| preferences.rank(format));
        candidates
            .into_iter()
            .take(MAX_IMAGE_READ_ATTEMPTS)
            .find_map(|(format, mime)| {
                let bytes = self
                    .read_bytes(connection, mime)
                    .filter(|bytes| !bytes.is_empty())?;
                Some(Image::from_bytes(format, bytes).into())
            })
    }
}

impl Clipboard {
    pub(super) fn new(connection: Connection, loop_handle: LoopHandle<'static, ()>) -> Self {
        Self {
            connection,
            loop_handle,
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,

            cached_read: None,
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub(super) fn set(&mut self, item: ClipboardItem) {
        self.contents = Some(item);
    }

    pub(super) fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
    }

    pub(super) fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        self.cached_read = None;
        self.current_offer = data_offer;
    }

    pub(super) fn set_primary_offer(
        &mut self,
        data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
    ) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub(super) fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

    /// The mime types to offer for `item`: its image's, then text.
    pub(super) fn mime_types(item: &ClipboardItem) -> Vec<String> {
        let mut types = Vec::new();
        if let Some(image) = clipboard_image(item) {
            types.push(image.format.mime_type().to_string());
        }
        if item.text().is_some() {
            types.extend(TEXT_MIME_TYPES.map(str::to_owned));
        }
        types
    }

    pub(super) fn send(&self, mime_type: String, fd: OwnedFd) {
        let Some(contents) = self.contents.as_ref() else {
            return;
        };
        if let Some(image) = clipboard_image(contents)
            && image.format.mime_type() == mime_type
        {
            self.send_bytes(fd, image.bytes.clone());
        } else if TEXT_MIME_TYPES.contains(&mime_type.as_str())
            && let Some(text) = contents.text()
        {
            self.send_bytes(fd, text.into_bytes());
        }
    }

    pub(super) fn send_primary(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub(super) fn invalidate_reads(&mut self) {
        self.cached_read = None;
        self.cached_primary_read = None;
    }

    pub(super) fn read(
        &mut self,
        preferences: &ClipboardImagePreferences,
    ) -> Result<Option<ClipboardItem>, maui::ClipboardError> {
        let Some(offer) = self.current_offer.as_ref() else {
            return Ok(None);
        };
        if let Some(cached) = self.cached_read.clone() {
            return Ok(Some(cached));
        }

        if offer.has_mime_type(&self.self_mime) {
            return Ok(self.contents.clone());
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection, preferences))
            .ok_or(maui::ClipboardError::UnsupportedContent)?;

        self.cached_read = Some(item.clone());
        Ok(Some(item))
    }

    pub(super) fn read_primary(
        &mut self,
        preferences: &ClipboardImagePreferences,
    ) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection, preferences))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    pub(super) fn send_bytes(&self, fd: OwnedFd, bytes: Vec<u8>) {
        // A writable pipe may have room for only part of an image. The reader
        // may itself need this event loop to make progress before it drains more.
        let mut pipe = FileDescriptor::new(fd);
        if let Err(error) = pipe.set_non_blocking(true) {
            log::error!("Failed to configure the Wayland clipboard pipe: {error}");
            return;
        }

        let mut written = 0;
        let source =
            calloop::generic::Generic::new(pipe, calloop::Interest::WRITE, calloop::Mode::Level);
        if let Err(error) = self.loop_handle.insert_source(source, move |_, pipe, _| {
            // SAFETY: Writing does not move or replace the registered descriptor.
            let pipe = unsafe { pipe.get_mut() };
            match pipe.write(&bytes[written..]) {
                Ok(0) => Ok(PostAction::Remove),
                Ok(n) => {
                    written += n;
                    Ok(if written == bytes.len() {
                        PostAction::Remove
                    } else {
                        PostAction::Continue
                    })
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    Ok(PostAction::Continue)
                }
                Err(_) => Ok(PostAction::Remove),
            }
        }) {
            log::error!("Failed to register the Wayland clipboard pipe: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, os::unix::net::UnixStream};

    #[test]
    fn a_slow_clipboard_reader_does_not_block_the_event_loop() {
        use std::io::Read;
        use std::time::{Duration, Instant};

        let mut events = calloop::EventLoop::try_new().unwrap();
        let (client, _server) = UnixStream::pair().unwrap();
        let clipboard = Clipboard::new(Connection::from_socket(client).unwrap(), events.handle());
        let (mut input, output) = std::io::pipe().unwrap();
        let bytes = (0..=255).cycle().take(2 * 1024 * 1024).collect::<Vec<u8>>();
        clipboard.send_bytes(output.into(), bytes.clone());

        // Start reading only after the first dispatch returns. Close the pipe on
        // timeout so a blocking write fails the test instead of wedging the runner.
        let (resume, wait) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            let mut received = Vec::new();
            input.read_to_end(&mut received).unwrap();
            received
        });
        events.dispatch(Duration::from_secs(1), &mut ()).unwrap();
        resume
            .send(())
            .expect("the first dispatch blocked on a full pipe");

        let deadline = Instant::now() + Duration::from_secs(10);
        while !reader.is_finished() {
            assert!(Instant::now() < deadline, "clipboard transfer stalled");
            events.dispatch(Duration::from_millis(10), &mut ()).unwrap();
        }
        let received = reader.join().unwrap();
        assert_eq!(received.len(), bytes.len());
        assert!(received == bytes);
    }

    #[test]
    fn an_image_is_offered_in_its_own_format_and_text_as_text() {
        let png = Image::from_bytes(ImageFormat::PNG, vec![1, 2, 3]);
        let image = ClipboardItem::new_image(&png);
        assert_eq!(Clipboard::mime_types(&image), [png.format.mime_type()]);
        let text = ClipboardItem::new_string("hello".into());
        assert_eq!(Clipboard::mime_types(&text), TEXT_MIME_TYPES);
    }

    #[test]
    fn empty_image_transfer_falls_back_to_next_offer() {
        struct Source;

        impl ReceiveData for Source {
            fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
                if mime_type == "image/png" {
                    File::from(fd.try_clone_to_owned().unwrap())
                        .write_all(b"png")
                        .unwrap();
                }
            }
        }

        let (client, _server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let mut offer = DataOffer::new(Source);
        offer.add_mime_type("image/png".into());
        offer.add_mime_type("image/jxl".into());
        let jxl = ImageFormat::from_mime_type("image/jxl").unwrap();
        let preferences = ClipboardImagePreferences::new(&[jxl]);
        assert_eq!(
            offer.read_image(&connection, &preferences),
            Some(Image::from_bytes(ImageFormat::PNG, b"png".to_vec()).into())
        );
    }
}
