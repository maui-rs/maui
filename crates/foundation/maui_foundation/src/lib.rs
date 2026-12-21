#![doc = include_str!("../README.md")]

use std::{env, ops::AddAssign, sync::OnceLock, time::Instant};

/// Resolves a single helper filename beside the running executable, without
/// searching `PATH` or checking the filesystem for the helper.
#[cfg(feature = "diagnostics")]
pub fn sibling_executable(name: &str) -> anyhow::Result<std::path::PathBuf> {
    let filename = std::path::Path::new(name);
    anyhow::ensure!(
        filename.file_name() == Some(filename.as_os_str()) && !name.contains('\0'),
        "expected an executable filename, got {name:?}"
    );
    #[cfg(target_os = "windows")]
    {
        anyhow::ensure!(!name.contains(':'), "invalid executable filename {name:?}");
        if !filename
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Ok(env::current_exe()?.with_file_name(format!("{name}.exe")));
        }
    }
    Ok(env::current_exe()?.with_file_name(filename))
}

pub mod arc_cow;
#[cfg(feature = "collections")]
pub mod collections;
#[cfg(feature = "diagnostics")]
mod error;
#[cfg(feature = "collections")]
#[doc(hidden)]
pub mod font_data_cache;
#[cfg(feature = "diagnostics")]
mod future;
mod hash;
mod scope;
mod string;

#[cfg(feature = "diagnostics")]
pub use error::*;
#[cfg(feature = "diagnostics")]
pub use future::*;
pub use hash::{TypeIdHashBuilder, TypeIdHasher};
pub use scope::{Deferred, defer};
pub use string::SharedString;

#[inline]
pub const fn is_utf8_char_boundary(u8: u8) -> bool {
    // This is bit magic equivalent to: b < 128 || b >= 192
    (u8 as i8) >= -0x40
}

pub fn post_inc<T: From<u8> + AddAssign<T> + Copy>(value: &mut T) -> T {
    let prev = *value;
    *value += T::from(1);
    prev
}

/// The bits of `value` with the sign of zero normalised away.
///
/// `PartialEq` for `f32` treats `0.0` and `-0.0` as equal, so a hash built on
/// `to_bits` has to collapse them as well or equal keys land in different buckets.
pub fn canonical_float_bits(value: f32) -> u32 {
    if value == 0.0 {
        0.0f32.to_bits()
    } else {
        value.to_bits()
    }
}

pub fn measure<R>(label: &str, f: impl FnOnce() -> R) -> R {
    static MAUI_MEASUREMENTS: OnceLock<bool> = OnceLock::new();
    let maui_measurements = MAUI_MEASUREMENTS.get_or_init(|| {
        env::var("MAUI_MEASUREMENTS")
            .map(|measurements| measurements == "1" || measurements == "true")
            .unwrap_or(false)
    });

    if *maui_measurements {
        let start = Instant::now();
        let result = f();
        let elapsed = start.elapsed();
        eprintln!("{}: {:?}", label, elapsed);
        result
    } else {
        f()
    }
}

#[track_caller]
pub fn some_or_debug_panic<T>(option: Option<T>) -> Option<T> {
    #[cfg(debug_assertions)]
    if option.is_none() {
        panic!("Unexpected None");
    }
    option
}

/// Expands to an immediately-invoked function expression. Good for using the ? operator
/// in functions which do not return an Option or Result.
///
/// Accepts a normal block, an async block, or an async move block.
#[macro_export]
macro_rules! maybe {
    ($block:block) => {
        (|| $block)()
    };
    (async $block:block) => {
        (async || $block)()
    };
    (async move $block:block) => {
        (async move || $block)()
    };
}
pub fn truncate_to_bottom_n_sorted_by<T, F>(items: &mut Vec<T>, limit: usize, compare: &F)
where
    F: Fn(&T, &T) -> std::cmp::Ordering,
{
    if limit == 0 {
        items.clear();
    }
    if items.len() <= limit {
        items.sort_by(compare);
        return;
    }
    // When limit is near to items.len() it may be more efficient to sort the whole list and
    // truncate, rather than always doing selection first as is done below. It's hard to analyze
    // where the threshold for this should be since the quickselect style algorithm used by
    // `select_nth_unstable_by` makes the prefix partially sorted, and so its work is not wasted -
    // the expected number of comparisons needed by `sort_by` is less than it is for some arbitrary
    // unsorted input.
    items.select_nth_unstable_by(limit, compare);
    items.truncate(limit);
    items.sort_by(compare);
}

#[cfg(all(test, feature = "diagnostics"))]
mod logging_tests {
    use super::{ResultExt, TryFutureExt, TryFutureExtBacktrace};
    use log::{Level, Log, Metadata, Record};
    use std::{
        cell::RefCell,
        future::ready,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    #[test]
    fn logging_preserves_diagnostics_and_callers() {
        log::set_logger(&TestLogger).expect("failed to install test logger");
        let error = anyhow::anyhow!("root failure")
            .context("inner context")
            .context("outer context");
        let display = "outer context: inner context: root failure";
        let debug = format!("{error:?}");
        let line = line!() + 1;
        assert_eq!(Err::<(), _>(&error).log_err(), None);
        assert_logged(line, display);
        let line = line!() + 1;
        assert_eq!(Err::<(), _>(&error).log_err_with_backtrace(), None);
        assert_logged(line, &debug);
        let mut context = Context::from_waker(Waker::noop());
        let line = line!() + 1;
        let mut future = pin!(ready(Err::<(), _>(&error)).log_err());
        assert_eq!(future.as_mut().poll(&mut context), Poll::Ready(None));
        assert_logged(line, display);
        let line = line!() + 1;
        let mut future = pin!(ready(Err::<(), _>(&error)).log_err_with_backtrace());
        assert_eq!(future.as_mut().poll(&mut context), Poll::Ready(None));
        assert_logged(line, &debug);
    }

    thread_local! {
        static RECORDS: RefCell<Vec<(Option<u32>, String)>> = const { RefCell::new(Vec::new()) };
    }

    struct TestLogger;

    impl Log for TestLogger {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &Record<'_>) {
            assert_eq!(record.target(), "maui_foundation::lib");
            assert_eq!(
                record.module_path(),
                Some("crates/foundation/maui_foundation/src/lib.rs")
            );
            assert_eq!(record.file(), Some(file!()));
            assert_eq!(record.level(), Level::Error);
            RECORDS.with_borrow_mut(|records| {
                records.push((record.line(), record.args().to_string()));
            });
        }

        fn flush(&self) {}
    }

    fn assert_logged(line: u32, message: &str) {
        assert_eq!(RECORDS.take(), [(Some(line), message.to_owned())]);
    }
}
