import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kombuchelada.klatch

Item {
    id: root

    required property var attachment
    required property int maxWidth
    required property VoiceMessages voices
    required property bool onScreen

    readonly property bool isImage: attachment.kind === "image" && !attachment.error
    readonly property bool isAudio: attachment.kind === "audio" && !attachment.error
    // The ending comes from the content, not from the sender.
    readonly property bool moves: isImage && attachment.path.endsWith(".gif")
    readonly property real ratio: attachment.width > 0 ? attachment.height / attachment.width : 0.75
    readonly property int maxHeight: Kirigami.Units.gridUnit * 20
    // The size is reserved up front, so a picture arriving doesn't push the conversation around.
    readonly property int imageWidth: Math.min(maxWidth, maxHeight / ratio, attachment.width || maxWidth)

    implicitWidth: isImage ? imageWidth : isAudio ? Math.min(maxWidth, Kirigami.Units.gridUnit * 16) : Math.min(maxWidth, file.implicitWidth)
    implicitHeight: isImage ? Math.round(imageWidth * ratio) : isAudio ? audio.implicitHeight : file.implicitHeight

    Component.onCompleted: {
        // Voice messages too: Messages may delete them from the Mac minutes after they are heard.
        if ((isImage || isAudio) && !attachment.path)
            Backend.fetch(attachment.guid, false);
        // A download replaces this item, so whoever asked for it is not around any more.
        if (isAudio && attachment.path)
            voices.arrived(attachment.guid, attachment.path);
    }

    Rectangle {
        anchors.fill: parent
        visible: root.isImage && picture.status !== Image.Ready && !animation.item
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
        source: root.isImage && !root.moves && root.attachment.path ? "file://" + root.attachment.path : ""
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

    Loader {
        id: animation
        anchors.fill: parent
        active: root.moves
        sourceComponent: AnimatedImage {
            source: "file://" + root.attachment.path
            sourceSize.width: root.imageWidth * Screen.devicePixelRatio
            fillMode: Image.PreserveAspectFit
            asynchronous: true
            // Every frame would stay in memory otherwise.
            cache: false
            paused: !root.onScreen || !root.Window.window?.visible
            layer.enabled: true
            layer.effect: Kirigami.ShadowedTexture {
                radius: Kirigami.Units.cornerRadius
            }
        }
    }

    QQC2.Frame {
        id: audio
        anchors.fill: parent
        visible: root.isAudio
        padding: Kirigami.Units.smallSpacing
        readonly property bool current: root.voices.guid === root.attachment.guid
        readonly property bool playing: current && root.voices.playing

        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing
            QQC2.ToolButton {
                icon.name: audio.playing ? "media-playback-pause-symbolic" : "media-playback-start-symbolic"
                text: audio.playing ? "Pause" : "Play"
                display: QQC2.AbstractButton.IconOnly
                Accessible.name: text + " " + root.attachment.name
                onClicked: root.voices.toggle(root.attachment.guid, root.attachment.path)
            }
            QQC2.Slider {
                Layout.fillWidth: true
                enabled: audio.current && root.voices.duration > 0
                to: Math.max(1, root.voices.duration)
                value: audio.current ? root.voices.position : 0
                Accessible.name: "Position"
                onMoved: root.voices.seek(value)
            }
            QQC2.Label {
                font: Kirigami.Theme.smallFont
                text: audio.current && root.voices.duration > 0 ? root.voices.time : root.attachment.size
            }
            QQC2.ToolButton {
                icon.name: "document-open-symbolic"
                text: "Open in Another App"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.text: root.attachment.name + "\n" + text
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                onClicked: Backend.fetch(root.attachment.guid, true)
            }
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
        visible: !root.isImage && !root.isAudio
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
