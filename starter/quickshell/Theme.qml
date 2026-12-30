pragma Singleton

import Quickshell
import QtQuick

// Colours and sizes, for every part of the shell.
Singleton {
    readonly property color background: "<<background>>"
    readonly property color surface: "<<surface>>"
    readonly property color dim: "<<dim>>"
    readonly property color text: "<<text>>"
    readonly property color accent: "<<accent>>"
    readonly property color accentText: "<<on>>"
    readonly property color bad: "<<red>>"
    readonly property string font: "<<font>>"
    readonly property int radius: <<radius>>
    readonly property int gap: <<gap>>
}
