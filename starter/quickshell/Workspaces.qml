import Quickshell
import Quickshell.WindowManager
import QtQuick

// Works with every compositor that has the ext-workspace protocol.
Row {
    id: root

    required property var screen
    readonly property var all: WindowManager.screenProjection(screen)?.windowsets ?? []

    spacing: 3

    Repeater {
        model: root.all.filter(w => w.shouldDisplay)

        Rectangle {
            required property var modelData
            required property int index

            width: Math.max(26, name.implicitWidth + 16)
            height: 26
            radius: Math.min(Math.max(0, Theme.radius - 4), height / 2)
            color: modelData.active ? Theme.accent : mouse.containsMouse ? Theme.surface : "transparent"

            Behavior on color {
                ColorAnimation { duration: 150 }
            }

            Label {
                id: name
                text: parent.modelData.name || parent.index + 1
                color: parent.modelData.active ? Theme.accentText : Theme.text
                anchors.centerIn: parent
            }

            MouseArea {
                id: mouse
                anchors.fill: parent
                hoverEnabled: true
                onClicked: parent.modelData.activate()
            }
        }
    }
}
