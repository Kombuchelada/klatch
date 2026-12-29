//! Hands engine updates to whichever Qt objects want them.

use std::sync::{Mutex, OnceLock};

use klatch_core::{
    config::Paths,
    engine::{self, Handle, UiEvent},
};

type Listener = Box<dyn Fn(&UiEvent) + Send>;

static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());
static ENGINE: OnceLock<Result<Handle, String>> = OnceLock::new();

pub fn listen(listener: impl Fn(&UiEvent) + Send + 'static) {
    LISTENERS
        .lock()
        .expect("listeners don't panic")
        .push(Box::new(listener));
}

/// Things the desktop asks of the window. Tokens prove to it that the user asked.
#[derive(Clone)]
pub enum Desktop {
    Show(String),
    /// Show the window, or hide it if it's in front.
    Toggle(String),
    /// Show the window with this chat open.
    Open {
        chat: String,
        token: String,
    },
    Quit,
    /// Whether there is a tray for the icon to be in.
    Tray(bool),
}

struct Window {
    react: Option<Box<dyn Fn(Desktop) + Send>>,
    /// Told before there was a window.
    early: Vec<Desktop>,
}

static WINDOW: Mutex<Window> = Mutex::new(Window {
    react: None,
    early: Vec::new(),
});

pub fn on_desktop(react: impl Fn(Desktop) + Send + 'static) {
    let mut window = WINDOW.lock().expect("reacting doesn't panic");
    window.early.drain(..).for_each(&react);
    window.react = Some(Box::new(react));
}

pub fn tell(what: Desktop) {
    let mut window = WINDOW.lock().expect("reacting doesn't panic");
    match &window.react {
        Some(react) => react(what),
        None => window.early.push(what),
    }
}

/// The engine, started on first use.
pub fn engine() -> Result<&'static Handle, &'static str> {
    ENGINE
        .get_or_init(|| {
            let paths = Paths::standard().map_err(|e| e.to_string())?;
            Ok(engine::spawn(paths, |event| {
                for listener in LISTENERS.lock().expect("listeners don't panic").iter() {
                    listener(&event);
                }
            }))
        })
        .as_ref()
        .map_err(String::as_str)
}
