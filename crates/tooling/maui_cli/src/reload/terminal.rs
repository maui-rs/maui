//! Put only stdin in single-key mode. Keep output processing and Ctrl+C
//! handling intact, including while invoking Cargo or the device toolchain.
use anyhow::{Context, Result};
use std::io::{self, IsTerminal, Read};

#[cfg(unix)]
mod platform {
    use super::*;
    use nix::sys::termios::{
        LocalFlags, SetArg, SpecialCharacterIndices, Termios, tcgetattr, tcsetattr,
    };

    pub(super) struct Mode(Termios);

    impl Mode {
        pub(super) fn enter() -> Result<Self> {
            let input = io::stdin();
            let saved = tcgetattr(&input)?;
            let mut keys = saved.clone();
            keys.local_flags
                .remove(LocalFlags::ICANON | LocalFlags::ECHO);
            keys.control_chars[SpecialCharacterIndices::VMIN as usize] = 1;
            keys.control_chars[SpecialCharacterIndices::VTIME as usize] = 0;
            tcsetattr(&input, SetArg::TCSANOW, &keys)?;
            Ok(Self(saved))
        }
    }

    impl Drop for Mode {
        fn drop(&mut self) {
            let _ = tcsetattr(io::stdin(), SetArg::TCSANOW, &self.0);
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Console::{
        ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, GetConsoleMode, SetConsoleMode,
    };

    pub(super) struct Mode(u32);

    impl Mode {
        pub(super) fn enter() -> Result<Self> {
            let input = io::stdin();
            let mut saved = 0;
            // SAFETY: the standard input handle is borrowed for both calls.
            // GetConsoleMode writes one initialized DWORD to saved.
            unsafe {
                if GetConsoleMode(input.as_raw_handle(), &mut saved) == 0
                    || SetConsoleMode(
                        input.as_raw_handle(),
                        saved & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT),
                    ) == 0
                {
                    return Err(io::Error::last_os_error().into());
                }
            }
            Ok(Self(saved))
        }
    }

    impl Drop for Mode {
        fn drop(&mut self) {
            // SAFETY: restore the mode on the borrowed standard input handle.
            unsafe { SetConsoleMode(io::stdin().as_raw_handle(), self.0) };
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Key {
    Reload,
    Restart,
    Help,
    Quit,
}

#[must_use]
pub(super) struct Terminal {
    _mode: Option<platform::Mode>,
}

/// The caller owns the guard, so the terminal is restored even if the input
/// thread is still blocked when the app exits or Ctrl+C is received.
pub(super) fn listen(send: impl Fn(Key) + Send + Clone + 'static) -> Result<Terminal> {
    let stop = send.clone();
    ctrlc::set_handler(move || stop(Key::Quit))?;
    let mode = io::stdin()
        .is_terminal()
        .then(platform::Mode::enter)
        .transpose()
        .context("could not set up terminal input")?;
    std::thread::Builder::new()
        .name("maui-keys".into())
        .spawn(move || {
            let mut bytes = io::stdin().lock().bytes().map_while(Result::ok);
            while let Some(byte) = bytes.next() {
                let key = match byte {
                    b'r' => Key::Reload,
                    b'R' => Key::Restart,
                    b'h' => Key::Help,
                    b'q' | b'Q' | 3 | 4 => Key::Quit,
                    // Skip function keys and cursor reports, which can end in R.
                    0x1b => {
                        if matches!(bytes.next(), Some(b'[' | b'O')) {
                            let _ = bytes.find(|b| (0x40..=0x7e).contains(b));
                        }
                        continue;
                    }
                    _ => continue,
                };
                send(key);
                if matches!(key, Key::Quit) {
                    break;
                }
            }
        })?;
    Ok(Terminal { _mode: mode })
}
