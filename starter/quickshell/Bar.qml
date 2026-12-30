import Quickshell
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: bar

    anchors {
        top: true
        left: true
        right: true
    }
    margins {
        top: Theme.gap
        left: Theme.gap
        right: Theme.gap
    }
    implicitHeight: 38
    color: "transparent"

    Rectangle {
        anchors.fill: parent
        color: Theme.background
        border.color: Theme.surface
        border.width: 2
        radius: Math.min(Theme.radius, height / 2)

        Workspaces {
            screen: bar.screen
            anchors.left: parent.left
            anchors.leftMargin: 6
            anchors.verticalCenter: parent.verticalCenter
        }

        Label {
            text: Qt.formatDateTime(clock.date, "ddd d MMM  hh:mm")
            font.bold: true
            anchors.centerIn: parent

            SystemClock {
                id: clock
                precision: SystemClock.Minutes
            }
        }

        RowLayout {
            spacing: 16
            anchors.right: parent.right
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter

            Volume {}
            Battery {}
        }
    }
}
