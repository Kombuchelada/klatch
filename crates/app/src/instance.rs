//! Keeps the app to one copy. Starting it again brings up the window of the one that's running,
//! which may be sitting in the tray.

use std::{collections::HashMap, sync::mpsc, thread};

use zbus::{Connection, OwnedVariant, Variant, connection::Builder};

use crate::{
    hub::{self, Desktop},
    tray,
};

const NAME: &str = "io.github.kombuchelada.klatch";
const PATH: &str = "/io/github/kombuchelada/klatch";
const INTERFACE: &str = "org.freedesktop.Application";
const TOKEN: &str = "activation-token";

struct Application;

#[zbus::interface(name = "org.freedesktop.Application")]
impl Application {
    #[allow(clippy::needless_pass_by_value)]
    fn activate(&self, platform_data: HashMap<String, OwnedVariant>) {
        let token = platform_data
            .get(TOKEN)
            .and_then(|t| t.downcast_ref::<String>().ok());
        hub::tell(Desktop::Show(token.unwrap_or_default()));
    }
}

async fn serve() -> zbus::Result<Connection> {
    Builder::session()
        .serve_at(PATH, Application)
        .name(NAME)
        // By default a second copy would take the name away from the first.
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .build()
        .await
}

/// Lets the running copy take the focus this one was started with.
async fn show_other() -> zbus::Result<()> {
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let data = HashMap::from([(TOKEN, Variant::from(token))]);
    let bus = Connection::session().await?;
    bus.call_method(Some(NAME), PATH, Some(INTERFACE), "Activate", &data)
        .await?;
    Ok(())
}

/// Claims the app's place on the desktop, tray icon included. False means another copy is
/// running and has been told to show itself.
pub fn claim() -> bool {
    // The demo runs next to the real app, and leaves its name and tray icon alone.
    if std::env::var_os("KLATCH_DEMO").is_some() {
        return true;
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        // Without a session bus there is no way to tell, and no reason not to start.
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(async {
            match serve().await {
                Ok(_connection) => {
                    let unread = tray::unread();
                    _ = tx.send(true);
                    tray::run(unread).await;
                    std::future::pending::<()>().await;
                }
                Err(zbus::Error::NameTaken) => {
                    if let Err(e) = show_other().await {
                        eprintln!("Klatch is already running, but doesn't respond: {e}");
                    }
                    _ = tx.send(false);
                }
                Err(_) => _ = tx.send(true),
            }
        });
    });
    rx.recv().unwrap_or(true)
}
