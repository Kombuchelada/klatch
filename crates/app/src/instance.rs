//! Keeps the app to one copy. Starting it again brings up the window of the one that's running,
//! which may be sitting in the tray.

use std::{collections::HashMap, sync::mpsc, thread};

use zbus::{Connection, OwnedVariant, Variant, connection::Builder};

use crate::{
    applets::{self, Applets},
    hub::{self, Desktop},
    tray,
};

const NAME: &str = "io.github.kombuchelada.klatch";
/// The demo's, so that applets can be tried with invented chats next to the real app.
const DEMO: &str = "io.github.kombuchelada.klatch.Demo";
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

async fn serve(name: &'static str, applets: Applets) -> zbus::Result<Connection> {
    Builder::session()
        .serve_at(PATH, Application)
        .serve_at(PATH, applets)
        .name(name)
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
/// running and has been told to show itself, unless this one was to stay in the `background`.
pub fn claim(background: bool) -> bool {
    // The demo runs next to the real app, and leaves its name and tray icon alone.
    let demo = std::env::var_os("KLATCH_DEMO").is_some();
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
            let news = applets::news();
            let name = if demo { DEMO } else { NAME };
            match serve(name, Applets::new(news.clone())).await {
                Ok(connection) => {
                    let unread = tray::unread();
                    _ = tx.send(true);
                    let icon = async {
                        if !demo {
                            tray::run(unread).await;
                        }
                    };
                    let (result, ()) = tokio::join!(applets::run(&connection, PATH, news), icon);
                    if let Err(e) = result {
                        eprintln!("Applets get no more news: {e}");
                    }
                    std::future::pending::<()>().await;
                }
                Err(_) if demo => _ = tx.send(true),
                Err(zbus::Error::NameTaken) => {
                    if !background && let Err(e) = show_other().await {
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
