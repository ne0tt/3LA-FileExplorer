import QtQuick
import QtQuick.Layouts
import ThreeLA.FileExplorer

// The destination filesystem refused a symlink (SMB, FAT…): skip it or abort.
MilDialog {
    id: d

    property string name: ""
    property string destination: ""
    property bool answered: false

    function answer(choice) {
        answered = true
        close()
        FileOps.resolveConflict(choice)
    }

    header: "SYMLINK"
    tag: "ATTENTION"
    cardWidth: 520
    defaultIndex: 1
    buttonRow: footer
    // Above the progress panel, which may open after this prompt.
    z: 10
    onClosed: if (!answered) FileOps.resolveConflict(FileOps.Cancel)

    Connections {
        target: FileOps
        function onSymlinkConflict(name, destination) {
            d.name = name
            d.destination = destination
            d.answered = false
            d.open()
        }
    }

    MilTitle { text: "Symlinks not supported" }
    MilSubject { text: d.name }
    MilText { text: "The destination cannot store symbolic links. Skip it?" }
    MilText { text: d.destination; color: Theme.textFaint; wrapMode: Text.WrapAnywhere }

    MilFooter {
        id: footer
        MilButton { text: "Cancel"; onClicked: d.answer(FileOps.Cancel) }
        MilButton { text: "Skip"; onClicked: d.answer(FileOps.Skip) }
        MilButton { text: "Skip All"; onClicked: d.answer(FileOps.SkipAll) }
    }
}
