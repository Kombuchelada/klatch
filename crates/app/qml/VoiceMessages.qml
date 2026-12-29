import QtQuick
import io.github.kombuchelada.klatch

/// Plays voice messages, one at a time.
Item {
    id: root

    /// The attachment that is playing, paused, or on its way from the server.
    property string guid
    readonly property bool playing: loader.item?.playing ?? false
    readonly property int position: loader.item?.position ?? 0
    readonly property int duration: loader.item?.duration ?? 0
    /// What is left of it.
    readonly property string time: {
        const seconds = Math.ceil((duration - position) / 1000);
        return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
    }

    property bool waiting: false

    function toggle(guid, path) {
        if (guid === root.guid && loader.item && !waiting) {
            playing ? loader.item.pause() : loader.item.play();
            return;
        }
        stop();
        root.guid = guid;
        waiting = true;
        if (path)
            arrived(guid, path);
        else
            Backend.fetch(guid, false);
    }
    function arrived(guid, path) {
        if (!waiting || guid !== root.guid)
            return;
        waiting = false;
        // Qt's multimedia library is big, so it is only loaded for somebody who listens.
        loader.active = true;
        if (!loader.item) {
            root.guid = "";
            Backend.fetch(guid, true);
            return;
        }
        loader.item.source = "file://" + path;
        loader.item.play();
    }
    function seek(position) {
        loader.item.position = position;
    }
    function stop() {
        loader.item?.stop();
        waiting = false;
        guid = "";
    }

    Loader {
        id: loader
        active: false
        source: "SoundPlayer.qml"
    }
}
