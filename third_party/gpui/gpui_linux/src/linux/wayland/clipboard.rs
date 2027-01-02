use std::{
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

use calloop::{InsertError, LoopHandle, PostAction};
use filedescriptor::{FileDescriptor, Pipe};
use strum::IntoEnumIterator;
use wayland_client::{Connection, Proxy as _, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::linux::external_drop::{DropReader, TEXT_MIME_TYPES};
use crate::linux::platform::{
    MAX_PIPE_READ_BYTES, PIPE_READ_TIMEOUT, clipboard_image, read_fd_up_to,
};
use gpui::{BackgroundExecutor, ClipboardEntry, ClipboardItem, Image, ImageFormat, hash};

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];
const MAX_FALLBACK_SENDS: usize = 2;
const FALLBACK_WRITE_CHUNK: usize = 64 * 1024;

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, ()>,
    background_executor: BackgroundExecutor,
    fallback_sends: Arc<AtomicUsize>,
    self_mime: String,

    // Internal clipboard
    contents: Option<Arc<ClipboardItem>>,
    primary_contents: Option<ClipboardItem>,

    // External clipboard
    cached_read: Option<ClipboardItem>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) -> bool;
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) -> bool {
        self.receive(mime_type, fd);
        self.is_alive()
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) -> bool {
        self.receive(mime_type, fd);
        self.is_alive()
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub inner: T,
    mime_types: Vec<String>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
        }
    }

    pub fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    pub fn drop_reader(&self) -> DropReader {
        let offered: Vec<&str> = self.mime_types.iter().map(String::as_str).collect();
        DropReader::new(&offered)
    }

    fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    fn read_bytes(
        &self,
        connection: &Connection,
        mime_type: &str,
        deadline: Instant,
    ) -> Option<Vec<u8>> {
        if Instant::now() >= deadline {
            return None;
        }
        let pipe = Pipe::new().ok()?;
        let requested = self.inner.receive_data(mime_type.to_string(), unsafe {
            BorrowedFd::borrow_raw(pipe.write.as_raw_fd())
        });
        if !requested {
            return None;
        }
        let fd = pipe.read;
        drop(pipe.write);

        connection.flush().ok()?;

        match read_fd_up_to(fd, MAX_PIPE_READ_BYTES, deadline) {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                log::error!("error reading clipboard pipe: {err:?}");
                None
            }
        }
    }

    fn read_text(&self, connection: &Connection, deadline: Instant) -> Option<ClipboardItem> {
        let mime_type = self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })?;
        let bytes = self.read_bytes(connection, mime_type, deadline)?;
        let text_content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(e) => {
                log::error!("Failed to convert clipboard content to UTF-8: {}", e);
                return None;
            }
        };

        let result = text_content.replace("\r\n", "\n");
        Some(ClipboardItem::new_string(result))
    }

    fn read_image(&self, connection: &Connection, deadline: Instant) -> Option<ClipboardItem> {
        for format in ImageFormat::iter() {
            let mime_type = format.mime_type();
            if !self.has_mime_type(mime_type) {
                continue;
            }

            if let Some(bytes) = self.read_bytes(connection, mime_type, deadline) {
                let id = hash(&bytes);
                return Some(ClipboardItem {
                    entries: vec![ClipboardEntry::Image(Image { format, bytes, id })],
                });
            }
        }
        None
    }
}

impl Clipboard {
    pub fn new(
        connection: Connection,
        loop_handle: LoopHandle<'static, ()>,
        background_executor: BackgroundExecutor,
    ) -> Self {
        Self {
            connection,
            loop_handle,
            background_executor,
            fallback_sends: Arc::new(AtomicUsize::new(0)),
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,

            cached_read: None,
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub fn set(&mut self, item: ClipboardItem) -> Arc<ClipboardItem> {
        let item = Arc::new(item);
        self.contents = Some(item.clone());
        item
    }

    pub fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
    }

    pub fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        self.cached_read = None;
        self.current_offer = data_offer;
    }

    pub fn set_primary_offer(&mut self, data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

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

    pub fn send(&self, contents: &ClipboardItem, mime_type: String, fd: OwnedFd) {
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

    pub fn send_primary(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub fn read(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_offer.as_ref()?;
        if let Some(cached) = self.cached_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.contents.as_deref().cloned();
        }

        let deadline = Instant::now() + PIPE_READ_TIMEOUT;
        let item = offer
            .read_text(&self.connection, deadline)
            .or_else(|| offer.read_image(&self.connection, deadline))?;

        self.cached_read = Some(item.clone());
        Some(item)
    }

    pub fn read_primary(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        let deadline = Instant::now() + PIPE_READ_TIMEOUT;
        let item = offer
            .read_text(&self.connection, deadline)
            .or_else(|| offer.read_image(&self.connection, deadline))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    pub fn send_bytes(&self, fd: OwnedFd, bytes: Vec<u8>) {
        let mut file = FileDescriptor::new(fd);
        if let Err(error) = file.set_non_blocking(true) {
            log::warn!("Failed to make Wayland transfer nonblocking: {error}");
            return;
        }
        let bytes = Arc::new(bytes);
        let mut written = 0;
        let inserted = self.loop_handle.insert_source(
            calloop::generic::Generic::new(file, calloop::Interest::WRITE, calloop::Mode::Level),
            {
                let bytes = bytes.clone();
                move |_, file, _| {
                    let file = unsafe { file.get_mut() };
                    Ok(write_available(file, &bytes, &mut written))
                }
            },
        );
        let Err(InsertError { inserted, error }) = inserted else {
            return;
        };
        if self
            .fallback_sends
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < MAX_FALLBACK_SENDS).then_some(count + 1)
            })
            .is_err()
        {
            log::warn!("dropping Wayland clipboard fallback write: too many concurrent transfers");
            return;
        }
        log::debug!("writing clipboard contents in the background: {error}");
        let mut fd = inserted.unwrap();
        let fallback_sends = self.fallback_sends.clone();
        let deadline = Instant::now() + PIPE_READ_TIMEOUT;
        self.background_executor
            .spawn(async move {
                let _guard = FallbackSendGuard(fallback_sends);
                let result = fd
                    .set_non_blocking(false)
                    .map_err(anyhow::Error::from)
                    .and_then(|()| write_all_until(&mut fd, &bytes, deadline));
                if let Err(err) = result {
                    log::error!("error writing clipboard contents: {err:?}");
                }
            })
            .detach();
    }
}

struct FallbackSendGuard(Arc<AtomicUsize>);

impl Drop for FallbackSendGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

fn write_all_until(fd: &mut impl Write, bytes: &[u8], deadline: Instant) -> anyhow::Result<()> {
    let mut written = 0;
    while written < bytes.len() {
        if Instant::now() >= deadline {
            anyhow::bail!("timed out writing clipboard contents after {PIPE_READ_TIMEOUT:?}");
        }
        let end = (written + FALLBACK_WRITE_CHUNK).min(bytes.len());
        match fd.write(&bytes[written..end]) {
            Ok(0) => anyhow::bail!("clipboard peer closed pipe before transfer finished"),
            Ok(n) => written += n,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

fn write_available(fd: &mut impl Write, bytes: &[u8], written: &mut usize) -> PostAction {
    while *written < bytes.len() {
        match fd.write(&bytes[*written..]) {
            Ok(0) => return PostAction::Remove,
            Ok(n) => *written += n,
            Err(err) if err.kind() == ErrorKind::WouldBlock => return PostAction::Continue,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(_) => return PostAction::Remove,
        }
    }
    PostAction::Remove
}

#[cfg(test)]
mod tests {
    use std::{
        io::{ErrorKind, Read, Seek, Write, pipe},
        os::{fd::AsRawFd, fd::BorrowedFd, unix::net::UnixStream},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Instant,
    };

    use super::{
        Clipboard, DataOffer, FALLBACK_WRITE_CHUNK, MAX_FALLBACK_SENDS, MAX_PIPE_READ_BYTES,
        PIPE_READ_TIMEOUT, ReceiveData, TEXT_MIME_TYPES, read_fd_up_to, write_all_until,
        write_available,
    };
    use calloop::{EventLoop, PostAction};
    use filedescriptor::FileDescriptor;
    use gpui::{BackgroundExecutor, ClipboardItem, Image, ImageFormat, TestDispatcher};

    fn clipboard(events: &EventLoop<'static, ()>) -> Clipboard {
        let (client, _server) = UnixStream::pair().unwrap();
        Clipboard::new(
            wayland_client::Connection::from_socket(client).unwrap(),
            events.handle(),
            BackgroundExecutor::new(Arc::new(TestDispatcher::new(0))),
        )
    }

    #[test]
    fn a_full_pipe_yields_to_the_event_loop() {
        let mut events = EventLoop::try_new().unwrap();
        let clipboard = clipboard(&events);
        let (_reader, mut writer) = pipe().unwrap();
        clipboard.send_bytes(writer.try_clone().unwrap().into(), vec![1; 4 * 1024 * 1024]);
        let flags = unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_GETFL) };
        assert!(flags >= 0 && flags & libc::O_NONBLOCK != 0);
        events.dispatch(std::time::Duration::ZERO, &mut ()).unwrap();
        assert_eq!(
            writer.write(&[2]).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
    }

    #[test]
    fn a_delayed_send_uses_the_original_offer() {
        let mut events = EventLoop::try_new().unwrap();
        let mut clipboard = clipboard(&events);
        let png = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
        let original = clipboard.set(ClipboardItem::new_image(&png));
        clipboard.set(ClipboardItem::new_string("later".into()));
        for (mime, expected) in [("image/png", png.bytes.as_slice()), ("text/plain", &[][..])] {
            let (reader, writer) = pipe().unwrap();
            clipboard.send(&original, mime.into(), writer.into());
            events.dispatch(std::time::Duration::ZERO, &mut ()).unwrap();
            assert_eq!(
                read_fd_up_to(
                    FileDescriptor::new(reader),
                    MAX_PIPE_READ_BYTES,
                    Instant::now() + PIPE_READ_TIMEOUT
                )
                .unwrap(),
                expected
            );
        }
    }

    #[test]
    fn sending_to_a_regular_file_does_not_panic() {
        let events = EventLoop::try_new().unwrap();
        let dispatcher = Arc::new(TestDispatcher::new(0));
        let (client, _server) = UnixStream::pair().unwrap();
        let clipboard = Clipboard::new(
            wayland_client::Connection::from_socket(client).unwrap(),
            events.handle(),
            BackgroundExecutor::new(dispatcher.clone()),
        );
        let mut file = tempfile::tempfile().unwrap();
        let payload = b"from clipboard";
        clipboard.send_bytes(file.try_clone().unwrap().into(), payload.to_vec());
        dispatcher.run_until_parked();
        let mut contents = Vec::new();
        file.rewind().unwrap();
        file.read_to_end(&mut contents).unwrap();
        assert_eq!(contents, payload);
    }

    #[test]
    fn fallback_send_respects_concurrency_cap_and_deadline() {
        let mut expired = Vec::new();
        assert!(write_all_until(&mut expired, b"data", Instant::now()).is_err());
        assert!(expired.is_empty());

        let payload = vec![b'x'; FALLBACK_WRITE_CHUNK + 17];
        let mut out = Vec::new();
        write_all_until(&mut out, &payload, Instant::now() + PIPE_READ_TIMEOUT).unwrap();
        assert_eq!(out, payload);

        let events = EventLoop::try_new().unwrap();
        let dispatcher = Arc::new(TestDispatcher::new(0));
        let (client, _server) = UnixStream::pair().unwrap();
        let clipboard = Clipboard::new(
            wayland_client::Connection::from_socket(client).unwrap(),
            events.handle(),
            BackgroundExecutor::new(dispatcher.clone()),
        );
        clipboard
            .fallback_sends
            .store(MAX_FALLBACK_SENDS, Ordering::SeqCst);
        let mut dropped = tempfile::tempfile().unwrap();
        clipboard.send_bytes(dropped.try_clone().unwrap().into(), b"dropped".to_vec());
        dispatcher.run_until_parked();
        let mut contents = Vec::new();
        dropped.rewind().unwrap();
        dropped.read_to_end(&mut contents).unwrap();
        assert!(contents.is_empty());
        assert_eq!(
            clipboard.fallback_sends.load(Ordering::SeqCst),
            MAX_FALLBACK_SENDS
        );

        clipboard
            .fallback_sends
            .store(MAX_FALLBACK_SENDS - 1, Ordering::SeqCst);
        let mut written = tempfile::tempfile().unwrap();
        clipboard.send_bytes(written.try_clone().unwrap().into(), b"accepted".to_vec());
        dispatcher.run_until_parked();
        let mut contents = Vec::new();
        written.rewind().unwrap();
        written.read_to_end(&mut contents).unwrap();
        assert_eq!(contents, b"accepted");
        assert_eq!(
            clipboard.fallback_sends.load(Ordering::SeqCst),
            MAX_FALLBACK_SENDS - 1
        );
    }

    #[test]
    fn write_available_retries_interrupted_and_stops_on_zero() {
        struct Flaky {
            step: usize,
            out: Vec<u8>,
        }
        impl Write for Flaky {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.step += 1;
                match self.step {
                    1 => Err(std::io::Error::from(ErrorKind::Interrupted)),
                    2 => {
                        self.out.push(buf[0]);
                        Ok(1)
                    }
                    _ => Ok(0),
                }
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut writer = Flaky {
            step: 0,
            out: Vec::new(),
        };
        let mut written = 0;
        let action = write_available(&mut writer, b"abc", &mut written);
        assert!(matches!(action, PostAction::Remove));
        assert_eq!(written, 1);
        assert_eq!(writer.out, b"a");
    }

    #[test]
    fn read_bytes_skips_dead_offer_and_expired_deadline() {
        struct CountingOffer {
            alive: bool,
            calls: AtomicUsize,
        }
        impl ReceiveData for CountingOffer {
            fn receive_data(&self, _: String, _: BorrowedFd<'_>) -> bool {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.alive
            }
        }
        let (client, _server) = UnixStream::pair().unwrap();
        let connection = wayland_client::Connection::from_socket(client).unwrap();
        let dead = DataOffer::new(CountingOffer {
            alive: false,
            calls: AtomicUsize::new(0),
        });
        assert!(
            dead.read_bytes(
                &connection,
                "text/plain",
                Instant::now() + PIPE_READ_TIMEOUT
            )
            .is_none()
        );
        assert_eq!(dead.inner.calls.load(Ordering::SeqCst), 1);

        let expired = DataOffer::new(CountingOffer {
            alive: true,
            calls: AtomicUsize::new(0),
        });
        assert!(
            expired
                .read_bytes(&connection, "text/plain", Instant::now())
                .is_none()
        );
        assert_eq!(expired.inner.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_image_is_offered_in_its_own_format_and_text_as_text() {
        let png = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
        let image = ClipboardItem::new_image(&png);
        assert_eq!(Clipboard::mime_types(&image), [png.format.mime_type()]);
        let text = ClipboardItem::new_string("hello".into());
        assert_eq!(Clipboard::mime_types(&text), TEXT_MIME_TYPES);
        let mixed = ClipboardItem {
            entries: vec![png.clone().into(), "hello".to_owned().into()],
        };
        let mut expected = vec![png.format.mime_type()];
        expected.extend(TEXT_MIME_TYPES);
        assert_eq!(Clipboard::mime_types(&mixed), expected);
    }
}
