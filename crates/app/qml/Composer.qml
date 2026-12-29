import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

QQC2.ToolBar {
    id: root

    signal sent

    /// The chat the text belongs to. Follows Backend.chat, after putting the old text away.
    property string chat
    property list<string> files
    /// Files chosen for other chats, by chat.
    property var otherFiles: ({})

    readonly property bool online: Backend.phase === "online" || Backend.phase === "syncing"
    readonly property bool ready: online && (input.text.trim().length > 0 || files.length > 0)

    position: QQC2.ToolBar.Footer

    function focusText() {
        input.forceActiveFocus();
    }
    function addFiles(urls) {
        for (const url of urls) {
            const file = url.toString();
            if (file.startsWith("file://") && !files.includes(file))
                files.push(file);
        }
        focusText();
    }
    function save() {
        if (saveSoon.running) {
            saveSoon.stop();
            Backend.saveDraft(chat, input.text);
        }
    }
    function send() {
        if (!ready)
            return;
        Backend.sendMessage(chat, input.text, files);
        input.clear();
        saveSoon.stop();
        files = [];
        sent();
    }

    Connections {
        target: Backend
        function onChatChanged() {
            root.save();
            root.otherFiles[root.chat] = root.files;
            root.chat = Backend.chat;
            root.files = root.otherFiles[root.chat] ?? [];
            input.text = Backend.draft;
            input.cursorPosition = input.length;
            saveSoon.stop();
        }
        function onCompose(text, files) {
            if (text) {
                input.text = input.text.trim() ? input.text + "\n" + text : text;
                input.cursorPosition = input.length;
            }
            root.addFiles(files);
        }
    }

    Timer {
        id: saveSoon
        interval: 500
        onTriggered: Backend.saveDraft(root.chat, input.text)
    }

    FileDialog {
        id: picker
        title: "Attach files"
        fileMode: FileDialog.OpenFiles
        onAccepted: root.addFiles(selectedFiles)
    }

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        Flow {
            Layout.fillWidth: true
            visible: root.files.length > 0
            spacing: Kirigami.Units.smallSpacing
            Repeater {
                model: root.files
                Kirigami.Chip {
                    required property string modelData
                    required property int index
                    width: Math.min(implicitWidth, Kirigami.Units.gridUnit * 14)
                    text: decodeURIComponent(modelData.substring(modelData.lastIndexOf("/") + 1))
                    icon.name: "mail-attachment-symbolic"
                    checkable: false
                    closable: true
                    onRemoved: root.files.splice(index, 1)
                }
            }
        }

        RowLayout {
            visible: Backend.chooseService
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label {
                Layout.leftMargin: Kirigami.Units.largeSpacing
                text: "Start with:"
            }
            QQC2.RadioButton {
                text: "iMessage"
                checked: !Backend.sms
                onToggled: Backend.sms = false
            }
            QQC2.RadioButton {
                text: "Text message"
                checked: Backend.sms
                onToggled: Backend.sms = true
            }
            QQC2.Label {
                Layout.fillWidth: true
                text: "Choose “Text message” for people without an Apple device."
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                elide: Text.ElideRight
            }
        }

        RowLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.ToolButton {
                Layout.alignment: Qt.AlignBottom
                icon.name: "mail-attachment-symbolic"
                text: "Attach files"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.text: text
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: picker.open()
            }

            QQC2.ScrollView {
                Layout.fillWidth: true
                Layout.maximumHeight: Kirigami.Units.gridUnit * 9
                QQC2.TextArea {
                    id: input
                    placeholderText: root.online ? "Message" : "Not connected. You can write, and send once it's back."
                    wrapMode: TextEdit.Wrap
                    textFormat: TextEdit.PlainText
                    onTextChanged: saveSoon.restart()
                    Accessible.name: "Message to " + Backend.chatTitle
                    Keys.onPressed: event => {
                        const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter;
                        if (enter && !(event.modifiers & Qt.ShiftModifier)) {
                            event.accepted = true;
                            root.send();
                        }
                    }
                }
            }

            QQC2.ToolButton {
                Layout.alignment: Qt.AlignBottom
                icon.name: "document-send-symbolic"
                text: "Send"
                enabled: root.ready
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.text: "Send (Enter)"
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: root.send()
            }
        }
    }
}
