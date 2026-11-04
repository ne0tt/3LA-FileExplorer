import QtQuick
import QtQuick.Layouts
import ThreeLA.FileExplorer

MilDialog {
    id: d

    property string path: ""
    property bool isDir: true

    function show(path, isDir) {
        d.path = path
        d.isDir = isDir
        open()
    }

    header: "ACCESS DENIED"
    tag: "RESTRICTED"
    danger: true
    cardWidth: 420
    buttonRow: footer

    MilTitle { text: "Permission denied" }
    MilText {
        text: d.isDir ? "You do not have permission to view this folder."
                      : "You do not have permission to view this file."
    }
    MilText { text: d.path; color: Theme.textFaint; wrapMode: Text.WrapAnywhere }

    MilFooter {
        id: footer
        MilButton { text: "Close"; destructive: true; onClicked: d.close() }
    }
}
