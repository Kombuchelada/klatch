import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.components as Components

/// Someone's picture, or their initials on a quiet background. The add-ons' own avatar draws a
/// saturated ring and text when there is no picture, which can't be turned off.
Item {
    id: root

    required property string name
    property string photo
    property bool isGroup: false

    readonly property bool hasInitials: !isGroup && /^[^\s\d(+]/.test(name)
    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    // Everyone gets the same lightness and only a hint of colour.
    readonly property color tint: Components.NameUtils.colorsFromString(name)
    readonly property color fill: hasInitials ? Qt.hsla(Math.max(0, tint.hslHue), dark ? 0.16 : 0.24, dark ? 0.36 : 0.83, 1) : Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, dark ? 0.2 : 0.14)

    Accessible.ignored: true

    Rectangle {
        anchors.fill: parent
        visible: picture.status !== Image.Ready
        radius: width / 2
        color: root.fill

        QQC2.Label {
            anchors.centerIn: parent
            visible: root.hasInitials
            text: Components.NameUtils.initialsFromString(root.name)
            textFormat: Text.PlainText
            font.pixelSize: Math.round(root.height * 0.4)
            font.weight: Font.DemiBold
            opacity: 0.85
        }
        Kirigami.Icon {
            anchors.centerIn: parent
            visible: !root.hasInitials
            source: root.isGroup ? "system-users-symbolic" : "user-symbolic"
            width: Math.round(root.width * 0.55)
            height: width
            color: Kirigami.Theme.textColor
            isMask: true
            opacity: 0.75
        }
    }

    Kirigami.ShadowedImage {
        id: picture
        // Paints white while it has nothing to show.
        visible: status === Image.Ready
        anchors.fill: parent
        radius: width / 2
        source: root.photo ? "file://" + root.photo : ""
        sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
    }
}
