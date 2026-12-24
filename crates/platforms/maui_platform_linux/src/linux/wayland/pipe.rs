//! Wayland clipboard and drag-and-drop transfers.
use std::{
    io::{self, PipeReader, Read},
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    time::{Duration, Instant},
};

use calloop::{LoopHandle, PostAction};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, ioctl_fionbio},
};

const READ_TIMEOUT: Duration = Duration::from_secs(4);

/// Wayland duplicates the writer during the request. Close our copy before
/// reading so the peer can signal EOF, even for an empty offer.
pub(super) fn receive(request: impl FnOnce(BorrowedFd<'_>)) -> io::Result<PipeReader> {
    let (reader, writer) = io::pipe()?;
    request(writer.as_fd());
    Ok(reader)
}

pub(super) fn read(reader: PipeReader) -> io::Result<Vec<u8>> {
    read_with_timeout(reader, READ_TIMEOUT)
}

fn read_with_timeout(mut reader: PipeReader, timeout: Duration) -> io::Result<Vec<u8>> {
    ioctl_fionbio(&reader, true)?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    // Only actual progress renews the timeout. Signals and spurious
    // readiness must not keep a stalled transfer alive indefinitely.
    let mut last_progress = Instant::now();
    loop {
        let remaining = timeout
            .checked_sub(last_progress.elapsed())
            .ok_or(io::ErrorKind::TimedOut)?;
        let wait = Timespec::try_from(remaining).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut fds = [PollFd::new(&reader, PollFlags::IN)];
        match poll(&mut fds, Some(&wait)) {
            Ok(0) => return Err(io::ErrorKind::TimedOut.into()),
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(err) => return Err(err.into()),
        }
        // A hangup can arrive with the last chunk of data.
        match reader.read(&mut chunk) {
            Ok(0) => return Ok(buffer),
            Ok(len) => {
                buffer.extend_from_slice(&chunk[..len]);
                last_progress = Instant::now();
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(err) => return Err(err),
        }
    }
}

/// Leave the event loop free to service the reader when the pipe fills up.
pub(super) fn send(handle: &LoopHandle<'_, ()>, fd: OwnedFd, bytes: Vec<u8>) {
    if let Err(error) = ioctl_fionbio(&fd, true) {
        log::error!("Failed to configure the Wayland clipboard pipe: {error}");
        return;
    }

    let mut written = 0;
    let source = calloop::generic::Generic::new(fd, calloop::Interest::WRITE, calloop::Mode::Level);
    if let Err(error) = handle.insert_source(source, move |_, pipe, _| {
        match rustix::io::write(pipe.as_fd(), &bytes[written..]) {
            Ok(0) => Ok(PostAction::Remove),
            Ok(n) => {
                written += n;
                Ok(if written == bytes.len() {
                    PostAction::Remove
                } else {
                    PostAction::Continue
                })
            }
            Err(Errno::AGAIN | Errno::INTR) => Ok(PostAction::Continue),
            Err(_) => Ok(PostAction::Remove),
        }
    }) {
        log::error!("Failed to register the Wayland clipboard pipe: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn reads_data_written_before_close() {
        let reader = receive(|writer| {
            rustix::io::write(writer, b"hello clipboard").unwrap();
        })
        .unwrap();
        let bytes = read(reader).unwrap();
        assert_eq!(bytes, b"hello clipboard");
    }

    #[test]
    fn returns_empty_when_writer_closes_without_writing() {
        let reader = receive(|_| {}).unwrap();
        let bytes = read(reader).unwrap();
        assert!(bytes.is_empty());
    }

    #[test]
    fn times_out_when_writer_never_writes() {
        let (reader, _write) = io::pipe().unwrap();

        let err = read_with_timeout(reader, Duration::from_millis(50)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn times_out_when_writer_stalls_after_partial_write() {
        let (reader, mut write) = io::pipe().unwrap();
        write.write_all(b"partial").unwrap();

        let err = read_with_timeout(reader, Duration::from_millis(50)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn slow_writer_resets_deadline_between_chunks() {
        let (reader, mut write) = io::pipe().unwrap();
        let chunks = 12;
        let gap = Duration::from_millis(40);
        let timeout = Duration::from_millis(400);

        let writer = std::thread::spawn(move || {
            for _ in 0..chunks {
                std::thread::sleep(gap);
                write.write_all(&[b'x'; 1000]).unwrap();
            }
        });
        // The total transfer (~480ms) exceeds the timeout; this only
        // passes because the timeout is re-armed per chunk.
        let bytes = read_with_timeout(reader, timeout).unwrap();
        writer.join().unwrap();
        assert_eq!(bytes, vec![b'x'; 1000 * chunks]);
    }

    #[test]
    fn reads_payload_larger_than_pipe_capacity() {
        let (reader, mut write) = io::pipe().unwrap();
        // Exceeds the 64 KiB pipe capacity, forcing the writer to block.
        let payload = vec![b'z'; 1024 * 1024];

        let writer = std::thread::spawn({
            let payload = payload.clone();
            move || write.write_all(&payload).unwrap()
        });
        let bytes = read_with_timeout(reader, READ_TIMEOUT).unwrap();
        writer.join().unwrap();
        assert_eq!(bytes, payload);
    }

    #[test]
    fn a_slow_clipboard_reader_does_not_block_the_event_loop() {
        let mut events = calloop::EventLoop::try_new().unwrap();
        let (mut input, output) = std::io::pipe().unwrap();
        let bytes = (0..=255).cycle().take(2 * 1024 * 1024).collect::<Vec<u8>>();
        send(&events.handle(), output.into(), bytes.clone());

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
}
