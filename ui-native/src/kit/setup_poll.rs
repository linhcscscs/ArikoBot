//! A trait for pages that poll `/api/setup` until the server is ready (FFmpeg, models, …).
use gpui::Context;
use std::time::Duration;

/// Every page that needs FFmpeg or models polls the server setup endpoint with the same 3 s loop.
/// Implement this trait and call `start_setup_poll()` instead of copying the loop.
pub trait SetupPoll: Sized + 'static {
    /// The page's polling flag — return `&mut self.setup_polling`.
    fn setup_polling_mut(&mut self) -> &mut bool;

    /// The page's one-shot check against `/api/setup` (set `setup_polling = false` when done / in error).
    fn check_setup(&mut self, cx: &mut Context<Self>);

    /// Starts the 3-second polling loop. Does nothing when already polling.
    fn start_setup_poll(&mut self, cx: &mut Context<Self>) {
        if *self.setup_polling_mut() {
            return;
        }
        *self.setup_polling_mut() = true;
        self.check_setup(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let keep = this.update(cx, |page, cx| {
                if !*page.setup_polling_mut() {
                    return false;
                }
                page.check_setup(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }
}