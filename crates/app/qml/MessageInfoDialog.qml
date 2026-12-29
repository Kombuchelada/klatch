import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

/// Made anew each time, because a Kirigami dialog keeps the size its content had at first.
Kirigami.Dialog {
    id: dialog

    /// Pairs of label and text.
    required property var lines

    title: "Message Info"
    preferredWidth: Kirigami.Units.gridUnit * 28
    standardButtons: Kirigami.Dialog.NoButton
    padding: Kirigami.Units.largeSpacing

    onClosed: destroy()

    GridLayout {
        columns: 2
        columnSpacing: Kirigami.Units.largeSpacing
        rowSpacing: Kirigami.Units.smallSpacing
        Repeater {
            // Label, text, label, text…
            model: dialog.lines.reduce((all, line) => all.concat(line), [])
            Kirigami.SelectableLabel {
                required property string modelData
                required property int index
                readonly property bool isLabel: index % 2 === 0
                Layout.fillWidth: !isLabel
                Layout.alignment: Qt.AlignTop | (isLabel ? Qt.AlignRight : Qt.AlignLeft)
                text: isLabel ? modelData + ":" : modelData
                textFormat: TextEdit.PlainText
                wrapMode: isLabel ? TextEdit.NoWrap : TextEdit.WrapAtWordBoundaryOrAnywhere
                opacity: isLabel ? 0.7 : 1
            }
        }
    }
}
