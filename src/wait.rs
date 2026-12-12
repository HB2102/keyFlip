//! Short waits used only while a flip is in progress.
//!
//! KeyFlip's window becomes the clipboard owner whenever it writes to the
//! clipboard. When another app later calls `EmptyClipboard` (e.g. on Ctrl+C),
//! Windows *sends* `WM_DESTROYCLIPBOARD` to the owner and blocks that app until
//! the owner answers. A plain `Sleep` would therefore freeze the target app for
//! the whole wait, so these waits keep answering sent messages.

use std::time::{Duration, Instant};

use windows::Win32::UI::WindowsAndMessaging::{
    MsgWaitForMultipleObjects, PeekMessageW, MSG, PM_NOREMOVE, PM_QS_SENDMESSAGE, QS_SENDMESSAGE,
};

/// Sleeps for `duration` while handling messages sent by other threads.
/// Posted messages (hotkey, tray clicks) stay queued for the main loop.
pub fn sleep(duration: Duration) {
    let deadline = Instant::now() + duration;
    loop {
        dispatch_sent_messages();
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let ms = (deadline - now).as_millis().clamp(1, u32::MAX as u128) as u32;
        unsafe {
            MsgWaitForMultipleObjects(None, false, ms, QS_SENDMESSAGE);
        }
    }
}

/// `PeekMessage` delivers pending sent messages to their window procedures
/// before it looks at the posted-message queue; `PM_QS_SENDMESSAGE` makes it
/// look at nothing else and `PM_NOREMOVE` leaves the queue untouched.
fn dispatch_sent_messages() {
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
    }
}
