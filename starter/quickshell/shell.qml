// The shell starts here. Quickshell reads changes as soon as they are saved.
// Types: https://quickshell.org/docs/types
import Quickshell

ShellRoot {
    // One bar on every monitor.
    Variants {
        model: Quickshell.screens

        Bar {
            required property var modelData
            screen: modelData
        }
    }

    // Add your own panels here. If one takes over a job, such as notifications, list it under
    // `provides` in donburi.toml, and turn off the program that did it before.
}
