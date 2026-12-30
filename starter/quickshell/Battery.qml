import Quickshell.Services.UPower
import QtQuick

Label {
    readonly property var battery: UPower.displayDevice

    visible: battery?.isLaptopBattery ?? false
    text: "bat " + Math.round((battery?.percentage ?? 0) * 100) + "%"
    color: (battery?.percentage ?? 1) < 0.15 ? Theme.bad : Theme.text
}
