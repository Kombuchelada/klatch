use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("io.github.kombuchelada.klatch").qml_files([
        "qml/Main.qml",
        "qml/ChatListPage.qml",
        "qml/ConversationPage.qml",
        "qml/MessageDelegate.qml",
        "qml/AttachmentItem.qml",
        "qml/Composer.qml",
        "qml/ContactAvatar.qml",
        "qml/GroupDialog.qml",
        "qml/MessageInfoDialog.qml",
        "qml/Notifier.qml",
        "qml/RecipientDialog.qml",
        "qml/SelectionBar.qml",
        "qml/SettingsDialog.qml",
        "qml/SignInDialog.qml",
        "qml/SoundPlayer.qml",
        "qml/VoiceMessages.qml",
    ]))
    .files(["src/backend.rs", "src/row_model.rs"])
    .include_dir("/usr/include/KF6/KColorScheme")
    .include_dir("/usr/include/KF6/KIconThemes")
    .build();
    println!("cargo::rustc-link-lib=KF6ColorScheme");
    println!("cargo::rustc-link-lib=KF6IconThemes");
}
