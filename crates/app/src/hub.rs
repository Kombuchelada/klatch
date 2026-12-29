//! Hands engine updates to whichever Qt objects want them.

use std::sync::{Mutex, OnceLock};

use kbubbles_core::{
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
