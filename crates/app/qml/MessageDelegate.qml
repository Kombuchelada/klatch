import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.kbubbles

Item {
    id: root

    required property string guid
    required property bool isEvent
    required property bool fromMe
    required property string body
    required property string html
    required property bool bigEmoji
    required property string sender
    required property string avatar
    required property bool firstInRun
    required property bool lastInRun
    required property string day
    required property string time
    required property string status
    required property bool failed
    required property string reactions
    required property string reactionNames
    required property string replyTo
    required property string attachments
    required property string error
    required property bool pending
    required property bool canRetry
    required property bool canDiscard

    readonly property bool inGroup: sender.length > 0
    readonly property int avatarSpace: inGroup ? Kirigami.Units.iconSizes.medium + Kirigami.Units.largeSpacing : 0
    readonly property int maxBubble: Math.min((width - avatarSpace) * 0.75, Kirigami.Units.gridUnit * 32)

    implicitHeight: layout.implicitHeight

    // Lights up the message a search result pointed to.
    Rectangle {
        anchors.fill: parent
        color: Kirigami.Theme.textColor
        opacity: root.guid === root.ListView.view?.found ? 0.18 : 0
        Behavior on opacity {
            NumberAnimation {
                duration: Kirigami.Units.veryLongDuration
            }
        }
    }

    ColumnLayout {
        id: layout

        anchors {
            left: parent.left
            right: parent.right
            leftMargin: Kirigami.Units.largeSpacing
            rightMargin: Kirigami.Units.largeSpacing
        }
        spacing: Kirigami.Units.smallSpacing / 2

        Kirigami.Heading {
            visible: root.day.length > 0
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: Kirigami.Units.gridUnit
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            level: 5
            text: root.day
            opacity: 0.7
        }

        QQC2.Label {
            visible: root.isEvent
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            font: Kirigami.Theme.smallFont
            opacity: 0.7
            text: root.body
        }

        QQC2.Label {
            visible: root.inGroup && root.firstInRun && !root.isEvent
            Layout.leftMargin: root.avatarSpace + Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.largeSpacing
            textFormat: Text.PlainText
            font.weight: Font.Bold
            text: root.sender
        }

        RowLayout {
            visible: !root.isEvent
            Layout.fillWidth: true
            Layout.topMargin: root.firstInRun && !root.inGroup ? Kirigami.Units.largeSpacing : 0
            spacing: Kirigami.Units.largeSpacing

            ContactAvatar {
                visible: root.inGroup
                opacity: root.lastInRun ? 1 : 0
                Layout.alignment: Qt.AlignBottom
                implicitWidth: Kirigami.Units.iconSizes.medium
                implicitHeight: implicitWidth
                name: root.sender
                photo: root.avatar
            }

            Item {
                visible: root.fromMe
                Layout.fillWidth: true
            }

            ColumnLayout {
                spacing: Kirigami.Units.smallSpacing / 2
                Layout.maximumWidth: root.maxBubble
                opacity: root.pending ? 0.6 : 1

                Repeater {
                    model: root.attachments ? JSON.parse(root.attachments) : []
                    AttachmentItem {
                        required property var modelData
                        attachment: modelData
                        maxWidth: Math.min(root.maxBubble, Kirigami.Units.gridUnit * 20)
                        Layout.alignment: root.fromMe ? Qt.AlignRight : Qt.AlignLeft
                    }
                }

                QQC2.Control {
                    id: bubble

                    visible: root.body.length > 0
                    Layout.alignment: root.fromMe ? Qt.AlignRight : Qt.AlignLeft
                    Layout.maximumWidth: root.maxBubble
                    padding: root.bigEmoji ? 0 : Kirigami.Units.largeSpacing
                    topPadding: root.bigEmoji ? 0 : Kirigami.Units.mediumSpacing
                    bottomPadding: topPadding

                    background: Rectangle {
                        visible: !root.bigEmoji
                        radius: Kirigami.Units.cornerRadius * 2
                        color: root.fromMe ? Kirigami.ColorUtils.tintWithAlpha(Kirigami.Theme.backgroundColor, Kirigami.Theme.highlightColor, 0.3) : Kirigami.Theme.alternateBackgroundColor
                        border.width: 1
                        border.color: Kirigami.ColorUtils.linearInterpolation(color, Kirigami.Theme.textColor, 0.12)
                    }

                    contentItem: ColumnLayout {
                        spacing: Kirigami.Units.smallSpacing

                        RowLayout {
                            visible: root.replyTo.length > 0
                            spacing: Kirigami.Units.smallSpacing
                            opacity: 0.75
                            Rectangle {
                                Layout.fillHeight: true
                                implicitWidth: 2
                                color: Kirigami.Theme.textColor
                            }
                            QQC2.Label {
                                Layout.fillWidth: true
                                text: root.replyTo
                                textFormat: Text.PlainText
                                font: Kirigami.Theme.smallFont
                                elide: Text.ElideRight
                                maximumLineCount: 1
                            }
                        }

                        Kirigami.SelectableLabel {
                            id: message
                            Layout.fillWidth: true
                            text: root.html || root.body
                            textFormat: root.html ? TextEdit.RichText : TextEdit.PlainText
                            wrapMode: TextEdit.Wrap
                            font.pointSize: Kirigami.Theme.defaultFont.pointSize * (root.bigEmoji ? 3 : 1)
                            onLinkActivated: link => Qt.openUrlExternally(link)
                        }
                    }
                }

                QQC2.Label {
                    id: reactionLabel
                    visible: root.reactions.length > 0
                    Layout.alignment: root.fromMe ? Qt.AlignRight : Qt.AlignLeft
                    Layout.topMargin: -Kirigami.Units.mediumSpacing
                    Layout.bottomMargin: Kirigami.Units.mediumSpacing + Kirigami.Units.smallSpacing
                    Layout.leftMargin: Kirigami.Units.largeSpacing
                    Layout.rightMargin: Kirigami.Units.largeSpacing
                    leftPadding: Kirigami.Units.mediumSpacing
                    rightPadding: leftPadding
                    text: root.reactions
                    textFormat: Text.PlainText
                    font: Kirigami.Theme.smallFont
                    background: Rectangle {
                        radius: height / 2
                        color: Kirigami.Theme.backgroundColor
                        border.width: 1
                        border.color: Kirigami.ColorUtils.linearInterpolation(color, Kirigami.Theme.textColor, 0.25)
                    }
                    HoverHandler {
                        id: reactionHover
                    }
                    QQC2.ToolTip.text: root.reactionNames
                    QQC2.ToolTip.visible: reactionHover.hovered
                }

                RowLayout {
                    visible: root.lastInRun || root.failed || root.status.length > 0
                    Layout.alignment: root.fromMe ? Qt.AlignRight : Qt.AlignLeft
                    Layout.leftMargin: Kirigami.Units.smallSpacing
                    Layout.rightMargin: Kirigami.Units.smallSpacing
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    Kirigami.Icon {
                        visible: root.failed
                        source: "data-error-symbolic"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                    QQC2.Label {
                        text: root.time + (root.status ? " · " + root.status : "")
                        font.pointSize: Kirigami.Theme.smallFont.pointSize
                        font.weight: root.failed ? Font.Bold : Font.Normal
                        opacity: root.failed ? 1 : 0.6
                        HoverHandler {
                            id: statusHover
                        }
                        QQC2.ToolTip.text: root.error
                        QQC2.ToolTip.visible: root.error.length > 0 && statusHover.hovered
                    }
                    QQC2.ToolButton {
                        visible: root.canRetry
                        text: "Send again"
                        icon.name: "view-refresh-symbolic"
                        font: Kirigami.Theme.smallFont
                        onClicked: Backend.resend(root.guid)
                    }
                    QQC2.ToolButton {
                        visible: root.canDiscard
                        text: "Discard"
                        icon.name: "edit-delete-symbolic"
                        font: Kirigami.Theme.smallFont
                        onClicked: Backend.discard(root.guid)
                    }
                }
            }

            Item {
                visible: !root.fromMe
                Layout.fillWidth: true
            }
        }
    }
}
