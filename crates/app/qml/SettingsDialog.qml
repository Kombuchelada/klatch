import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

/// Every change takes effect at once. Made anew each time, like GroupDialog.
Kirigami.Dialog {
    id: dialog

    title: "Settings"
    preferredWidth: Kirigami.Units.gridUnit * 26
    standardButtons: Kirigami.Dialog.NoButton
    padding: Kirigami.Units.largeSpacing
    bottomPadding: Kirigami.Units.largeSpacing * 2

    onClosed: destroy()

    component Hint: QQC2.Label {
        Layout.fillWidth: true
        // So that a long one wraps instead of widening the form.
        Layout.preferredWidth: 0
        wrapMode: Text.Wrap
        font: Kirigami.Theme.smallFont
        opacity: 0.7
    }

    Kirigami.FormLayout {
        QQC2.ComboBox {
            Kirigami.FormData.label: "Colors:"
            textRole: "text"
            valueRole: "scheme"
            model: [
                {
                    text: "Same as the desktop",
                    scheme: ""
                },
                {
                    text: "Light",
                    scheme: "BreezeLight"
                },
                {
                    text: "Dark",
                    scheme: "BreezeDark"
                }
            ]
            currentIndex: model.findIndex(c => c.scheme === Backend.colors)
            onActivated: Backend.chooseColors(currentValue)
        }

        Item {
            Kirigami.FormData.isSection: true
        }

        QQC2.CheckBox {
            Kirigami.FormData.label: "Closing the window:"
            text: "Keep running in the tray"
            enabled: Backend.hasTray
            checked: Backend.hasTray && !Backend.quitOnClose
            onToggled: Backend.chooseQuitOnClose(!checked)
        }
        Hint {
            text: Backend.hasTray ? "Messages and notifications only arrive while Klatch is running." : "This desktop has no tray, so closing the window quits."
        }

        Item {
            Kirigami.FormData.isSection: true
        }

        QQC2.CheckBox {
            Kirigami.FormData.label: "Logging in:"
            text: Backend.hasTray ? "Start Klatch in the tray" : "Start Klatch"
            checked: Backend.startAtLogin
            onToggled: {
                Backend.chooseStartAtLogin(checked);
                // The desktop may refuse, so this shows what is, not what was asked.
                checked = Qt.binding(() => Backend.startAtLogin);
            }
        }

        Item {
            Kirigami.FormData.isSection: true
        }

        QQC2.CheckBox {
            Kirigami.FormData.label: "Other programs:"
            text: "Allow Applets"
            checked: Backend.applets
            onToggled: Backend.allowApplets(checked)
        }
        Hint {
            text: "Applets and scripts can then read your chats and reply as you."
        }
    }
}
