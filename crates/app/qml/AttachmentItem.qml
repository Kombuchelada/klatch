import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

Item {
    id: root

    required property var attachment
    required property int maxWidth

    readonly property bool isImage: attachment.kind === "image" && !attachment.error
    readonly property real ratio: attachment.width > 0 ? attachment.height / attachment.width : 0.75
    readonly property int maxHeight: Kirigami.Units.gridUnit * 20
    // The size is reserved up front, so a picture arriving doesn't push the conversation around.
    readonly property int imageWidth: Math.min(maxWidth, maxHeight / ratio, attachment.width || maxWidth)

    implicitWidth: isImage ? imageWidth : Math.min(maxWidth, file.implicitWidth)
    implicitHeight: isImage ? Math.round(imageWidth * ratio) : file.implicitHeight

    Component.onCompleted: if (isImage && !attachment.path)
        Backend.fetch(attachment.guid, false)

    Rectangle {
        anchors.fill: parent
        visible: root.isImage && picture.status !== Image.Ready
        radius: Kirigami.Units.cornerRadius
        color: Kirigami.Theme.alternateBackgroundColor
        QQC2.BusyIndicator {
            anchors.centerIn: parent
            running: parent.visible && picture.status !== Image.Error
        }
    }

    Kirigami.ShadowedImage {
        id: picture
        anchors.fill: parent
        visible: root.isImage
        radius: Kirigami.Units.cornerRadius
        source: root.isImage && root.attachment.path ? "file://" + root.attachment.path : ""
        sourceSize.width: root.imageWidth * Screen.devicePixelRatio
        fillMode: Image.PreserveAspectFit
        asynchronous: true

        Accessible.role: Accessible.Button
        Accessible.name: "Photo: " + root.attachment.name
        TapHandler {
            onTapped: Backend.fetch(root.attachment.guid, true)
        }
        HoverHandler {
            cursorShape: Qt.PointingHandCursor
        }
    }

    readonly property string label: ({
            image: "Photo",
            video: "Video",
            audio: "Audio message"
        })[attachment.kind] ?? "File"

    TextMetrics {
        id: metrics
        text: root.attachment.name + " (" + root.attachment.size + ")"
        elide: Text.ElideMiddle
        elideWidth: root.maxWidth - Kirigami.Units.gridUnit * 3
    }

    QQC2.Button {
        id: file
        anchors.fill: parent
        visible: !root.isImage
        icon.name: ({
                video: "video-x-generic-symbolic",
                audio: "audio-x-generic-symbolic",
                image: "image-x-generic-symbolic"
            })[root.attachment.kind] ?? "document-open-symbolic"
        text: root.attachment.error ? root.label + " unavailable" : metrics.elidedText
        QQC2.ToolTip.text: root.attachment.name + "\n" + (root.attachment.error ? root.attachment.error + "\nClick to try again." : root.attachment.size)
        QQC2.ToolTip.visible: hovered
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        onClicked: Backend.fetch(root.attachment.guid, true)
    }
}
