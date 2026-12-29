mod backend;
mod hub;
mod instance;
mod row_model;
mod tray;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQuickStyle, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

fn main() {
    if !instance::claim() {
        return;
    }
    // KDE's desktop style paints with QtWidgets, so this needs the widgets application class.
    let mut app = QApplication::new();
    QGuiApplication::set_desktop_file_name(&QString::from("io.github.kbubbles"));
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        QQuickStyle::set_style(&QString::from("org.kde.desktop"));
    }
    // Main.qml decides, because the window can also be hidden while the tray icon stays.
    backend::qobject::QGuiApplication::set_quit_on_last_window_closed(false);
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/io/github/kbubbles/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
