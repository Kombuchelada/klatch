import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

Kirigami.Dialog {
    id: dialog

    title: "Connect to BlueBubbles"
    preferredWidth: Kirigami.Units.gridUnit * 24
    closePolicy: QQC2.Popup.NoAutoClose
    showCloseButton: false
    standardButtons: Kirigami.Dialog.NoButton
    customFooterActions: Kirigami.Action {
        text: Backend.phase === "connecting" ? "Connecting…" : "Connect"
        icon.name: "network-connect-symbolic"
        enabled: server.text.length > 0 && password.text.length > 0 && Backend.phase !== "connecting"
        onTriggered: Backend.signIn(server.text, password.text, remember.checked)
    }

    ColumnLayout {
        spacing: 0
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: Backend.detail.length > 0
            type: Kirigami.MessageType.Error
            text: Backend.detail
        }
        Kirigami.FormLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            QQC2.TextField {
                id: server
                Kirigami.FormData.label: "Server address:"
                Layout.fillWidth: true
                placeholderText: "https://my-mac.example.ts.net"
                text: Backend.server
                onAccepted: password.forceActiveFocus()
            }
            Kirigami.PasswordField {
                id: password
                Kirigami.FormData.label: "Password:"
                Layout.fillWidth: true
                onAccepted: dialog.customFooterActions[0].trigger()
            }
            QQC2.CheckBox {
                id: remember
                text: "Remember in the system keyring"
                checked: true
            }
        }
    }
}
