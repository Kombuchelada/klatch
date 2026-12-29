//! The icon in the system tray. It is what makes closing the window different from quitting.

use klatch_core::engine::UiEvent;
use ksni::{Error, Handle, MenuItem, ToolTip, Tray, TrayMethods, menu::StandardItem};
use tokio::sync::watch;

use crate::hub::{self, Desktop};

struct Icon {
    /// Known senders with unread messages.
    unread: usize,
}

impl Tray for Icon {
    fn id(&self) -> String {
        "io.github.kombuchelada.klatch".into()
    }

    fn title(&self) -> String {
        "Klatch".into()
    }

    fn icon_name(&self) -> String {
        // The dot is a shape of its own, so it doesn't depend on telling colours apart.
        if self.unread > 0 {
            "io.github.kombuchelada.klatch-unread".into()
        } else {
            "io.github.kombuchelada.klatch".into()
        }
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Klatch".into(),
            description: match self.unread {
                0 => "No unread messages".into(),
                1 => "1 unread chat".into(),
                n => format!("{n} unread chats"),
            },
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, token: Option<String>) {
        hub::tell(Desktop::Toggle(token.unwrap_or_default()));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Open Klatch".into(),
                activate: Box::new(|_, token| {
                    hub::tell(Desktop::Show(token.unwrap_or_default()));
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_, _| hub::tell(Desktop::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn tray_available(&self) {
        hub::tell(Desktop::Tray(true));
    }

    fn tray_unavailable(&self, _reason: Error) -> bool {
        // The panel may only be restarting, so keep waiting for it.
        hub::tell(Desktop::Tray(false));
        true
    }
}

/// How many chats are unread, from now on.
pub fn unread() -> watch::Receiver<usize> {
    let (tx, rx) = watch::channel(0);
    hub::listen(move |event| {
        if let UiEvent::Counts(c) = event {
            tx.send_replace(c.messages);
        }
    });
    rx
}

/// Shows the icon until the app quits.
pub async fn run(mut unread: watch::Receiver<usize>) {
    // Inside Flatpak only the app's own name may be claimed, and the tray manages without one.
    let sandboxed = std::path::Path::new("/.flatpak-info").exists();
    let icon = |unread| Icon { unread }.disable_dbus_name(sandboxed);
    let now = *unread.borrow_and_update();
    let handle: Handle<Icon> = match icon(now).spawn().await {
        Ok(handle) => {
            hub::tell(Desktop::Tray(true));
            handle
        }
        // Probably just not there yet, as during login. `tray_available` follows once it is.
        Err(_) => match icon(now).assume_sni_available(true).spawn().await {
            Ok(handle) => handle,
            Err(e) => return eprintln!("No tray icon: {e}"),
        },
    };
    while unread.changed().await.is_ok() {
        let now = *unread.borrow_and_update();
        handle.update(|icon| icon.unread = now).await;
    }
}
