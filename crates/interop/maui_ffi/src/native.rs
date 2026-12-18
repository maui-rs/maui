use super::{ForeignView, Status, Surface};
use maui::{App, AppContext, QuitMode, WindowOptions};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

static STARTED: AtomicBool = AtomicBool::new(false);

struct CloseOnExit(Arc<Surface>);
impl Drop for CloseOnExit {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub(super) fn run(surface: Arc<Surface>) -> Result<(), Status> {
    #[cfg(target_vendor = "apple")]
    {
        unsafe extern "C" {
            fn pthread_main_np() -> i32;
        }
        // SAFETY: pthread_main_np takes no arguments and only inspects the calling thread.
        if unsafe { pthread_main_np() } == 0 {
            return Err(Status::InvalidArgument);
        }
    }
    if STARTED.swap(true, Ordering::AcqRel) {
        return Err(Status::Busy);
    }
    if let Err(status) = surface.claim_view() {
        STARTED.store(false, Ordering::Release);
        return Err(status);
    }
    let _guard = CloseOnExit(surface.clone());
    let opened = Rc::new(Cell::new(false));
    let success = opened.clone();
    maui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let state = surface.clone();
            let task = cx.open_window(WindowOptions::default(), move |_, cx| {
                cx.new(|_| ForeignView(state))
            });
            cx.spawn(async move |cx| {
                let Ok(handle) = task.await else {
                    cx.update(|cx| cx.quit());
                    return;
                };
                success.set(true);
                cx.update(|cx| cx.activate(true));
                surface.ready();
                while surface.frames.recv().await.is_ok() {
                    if handle.update(cx, |_, _, cx| cx.notify()).is_err() {
                        return;
                    }
                }
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            })
            .detach();
        });
    if opened.get() {
        Ok(())
    } else {
        Err(Status::InternalError)
    }
}
