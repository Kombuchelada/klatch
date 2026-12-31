//! Starting along with the desktop.

use std::{fs, io::ErrorKind, path::Path};

use anyhow::{Context, Result};
use ashpd::desktop::background::Background;

/// Makes the app start without showing its window.
pub const BACKGROUND: &str = "--background";

/// Whether the desktop starts the app, which can also be changed in the desktop's own settings.
/// Those may leave the file there and turn it off inside.
pub fn starts(entry: &Path) -> bool {
    fs::read_to_string(entry).is_ok_and(|text| {
        !text.lines().any(|line| {
            let line = line.replace(' ', "").to_lowercase();
            line == "hidden=true" || line == "x-gnome-autostart-enabled=false"
        })
    })
}

pub fn set(entry: &Path, on: bool) -> Result<()> {
    if !on {
        return match fs::remove_file(entry) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let program = std::env::current_exe()?;
    // Linux adds this once an update has replaced the running program.
    let program = program.to_str().context("the program has an odd path")?;
    let program = program.trim_end_matches(" (deleted)");
    if let Some(folder) = entry.parent() {
        fs::create_dir_all(folder)?;
    }
    // With `TryExec`, an entry left behind by a removed package does nothing.
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Klatch\nIcon=io.github.kombuchelada.klatch\n\
         TryExec={program}\nExec=\"{program}\" {BACKGROUND}\n"
    );
    Ok(fs::write(entry, text)?)
}

/// From inside a sandbox, only the desktop can do it, and it may ask the user first. Returns
/// whether the app starts from now on.
pub async fn ask(on: bool) -> Result<bool> {
    let answer = Background::request()
        .reason("Klatch can start when you log in, so that messages reach you.")
        .auto_start(on)
        .command(["klatch", BACKGROUND])
        .dbus_activatable(false)
        .send()
        .await?
        .response()?;
    Ok(answer.auto_start())
}
