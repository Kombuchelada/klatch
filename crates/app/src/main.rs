mod applets;
// Its `notify` signal; the bridge itself takes no such attribute.
#[allow(clippy::too_many_arguments)]
mod backend;
mod clipboard;
mod hub;
mod instance;
mod row_model;
mod tray;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQuickStyle, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use klatch_core::login;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        return println!("klatch {}", env!("CARGO_PKG_VERSION"));
    }
    // Main.qml looks at this too.
    let background = std::env::args().any(|a| a == login::BACKGROUND);
    if !instance::claim(background) {
        return;
    }
    backend::qobject::color_icons();
    // KDE's desktop style paints with QtWidgets, so this needs the widgets application class.
    let mut app = QApplication::new();
    QGuiApplication::set_desktop_file_name(&QString::from("io.github.kombuchelada.klatch"));
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        QQuickStyle::set_style(&QString::from("org.kde.desktop"));
    }
    // Before there is a window, so that it doesn't change colors in front of the user.
    backend::qobject::chosen_colors();
    // Main.qml decides, because the window can also be hidden while the tray icon stays.
    backend::qobject::QGuiApplication::set_quit_on_last_window_closed(false);
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from(
            "qrc:/qt/qml/io/github/kombuchelada/klatch/qml/Main.qml",
        ));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
