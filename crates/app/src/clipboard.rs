//! Copying without a window. On Wayland only the focused window may fill the clipboard, so a
//! notification's button asks Plasma's clipboard manager to do it.

use std::thread;

use zbus::Connection;

async fn ask(text: &str) -> zbus::Result<()> {
    Connection::session()
        .await?
        .call_method(
            Some("org.kde.klipper"),
            "/klipper",
            Some("org.kde.klipper.klipper"),
            "setClipboardContents",
            &text,
        )
        .await?;
    Ok(())
}

/// `failed` is called where there is no such manager, or the sandbox keeps it out of reach.
pub fn copy(text: String, failed: impl FnOnce() + Send + 'static) {
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if !runtime.is_ok_and(|r| r.block_on(ask(&text)).is_ok()) {
            failed();
        }
    });
}
