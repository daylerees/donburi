import Quickshell.Services.Pipewire
import QtQuick

Label {
    id: root

    readonly property var sink: Pipewire.defaultAudioSink

    visible: sink?.audio != null
    text: sink?.audio?.muted ? "muted" : "vol " + Math.round((sink?.audio?.volume ?? 0) * 100) + "%"

    // The volume is only known for what is tracked.
    PwObjectTracker {
        objects: [root.sink]
    }
}
