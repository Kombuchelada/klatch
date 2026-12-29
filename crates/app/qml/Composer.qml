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
    // A new group needs a text to start with, and an edited message has to say something.
    readonly property bool needsText: Backend.isNew || editing.length > 0
    readonly property bool ready: online && (input.text.trim().length > 0 || files.length > 0 && !needsText)

    /// The message being answered or edited, and what it says.
    property string answering
    property string editing
    property string about
    /// What was being written before editing.
    property string setAside
    /// The text changes, but not because someone is writing.
    property bool filling: false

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
    function fill(text) {
        filling = true;
        input.text = text;
        input.cursorPosition = input.length;
        filling = false;
    }
    function answer(message, text) {
        stopEditing();
        answering = message;
        about = text || "Attachment";
        focusText();
    }
    function edit(message, text) {
        stopEditing();
        save();
        answering = "";
        setAside = input.text;
        editing = message;
        about = text;
        fill(text);
        focusText();
    }
    function stopEditing() {
        if (!editing)
            return;
        editing = "";
        fill(setAside);
        setAside = "";
    }
    function cancel() {
        stopEditing();
        answering = "";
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
        if (editing) {
            const text = input.text.trim();
            if (text !== about)
                Backend.edit(editing, text);
            return stopEditing();
        }
        Backend.sendMessage(chat, input.text, files, answering);
        fill("");
        stopped.stop();
        saveSoon.stop();
        files = [];
        answering = "";
        sent();
    }

    Connections {
        target: Backend
        function onChatChanged() {
            // The group exists now, and more may have been written meanwhile.
            if (root.chat && root.chat === Backend.chatWas) {
                root.chat = Backend.chat;
                saveSoon.restart();
                return;
            }
            root.stopEditing();
            root.answering = "";
            stopped.stop();
            root.save();
            root.otherFiles[root.chat] = root.files;
            root.chat = Backend.chat;
            root.files = root.otherFiles[root.chat] ?? [];
            root.fill(Backend.draft);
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

    /// Pausing for a while counts as having stopped.
    Timer {
        id: stopped
        interval: 10000
        onTriggered: Backend.tellTyping(false)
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
            visible: root.answering.length > 0 || root.editing.length > 0
            spacing: Kirigami.Units.smallSpacing
            Kirigami.Icon {
                Layout.leftMargin: Kirigami.Units.largeSpacing
                source: root.editing ? "document-edit-symbolic" : "mail-reply-sender-symbolic"
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
            }
            QQC2.Label {
                text: root.editing ? "Editing" : "Reply to"
                font.weight: Font.Bold
            }
            QQC2.Label {
                Layout.fillWidth: true
                text: root.about.replace(/\s+/g, " ")
                textFormat: Text.PlainText
                elide: Text.ElideRight
                opacity: 0.75
            }
            QQC2.ToolButton {
                icon.name: "dialog-cancel-symbolic"
                text: "Cancel"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.text: "Cancel (Esc)"
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: root.cancel()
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
                    onTextChanged: {
                        if (root.filling || root.editing)
                            return;
                        saveSoon.restart();
                        const writing = text.trim().length > 0;
                        Backend.tellTyping(writing);
                        if (writing)
                            stopped.restart();
                    }
                    Accessible.name: "Message to " + Backend.chatTitle
                    Keys.onPressed: event => {
                        const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter;
                        if (enter && !(event.modifiers & Qt.ShiftModifier)) {
                            event.accepted = true;
                            root.send();
                        } else if (event.key === Qt.Key_Escape && (root.answering || root.editing)) {
                            event.accepted = true;
                            root.cancel();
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
