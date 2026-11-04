import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import ThreeLA.FileExplorer

// Answers FileOps.conflict(); the worker thread blocks until we resolve.
MilDialog {
    id: d

    property string source: ""
    property string target: ""
    property var existing: ({})
    property var incoming: ({})
    property bool answered: false

    function answer(single, all) {
        answered = true
        close()
        FileOps.resolveConflict(applyAll.checked ? all : single)
    }

    header: "CONFLICT"
    tag: "ATTENTION"
    // Replace overwrites the existing item.
    danger: true
    cardWidth: 720
    buttonRow: footer
    // Above the progress panel, which may open after this prompt.
    z: 10
    onClosed: if (!answered) FileOps.resolveConflict(FileOps.Cancel)

    Connections {
        target: FileOps
        function onConflict(source, target, sourceInfo, targetInfo) {
            d.source = source
            d.target = target
            d.incoming = JSON.parse(sourceInfo || "{}")
            d.existing = JSON.parse(targetInfo || "{}")
            d.answered = false
            applyAll.checked = false
            d.open()
        }
    }

    component FileCard: Rectangle {
        id: fc
        property string label
        property var info: ({})
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: col.implicitHeight + 20
        color: "transparent"
        border.color: Theme.border

        ColumnLayout {
            id: col
            anchors { left: parent.left; right: parent.right; top: parent.top; margins: 10 }
            spacing: 3
            MilLabel { text: fc.label; Layout.bottomMargin: 3 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Glyph {
                    Layout.alignment: Qt.AlignTop
                    text: fc.info.glyph || G.file
                    size: 24
                    color: Theme.categoryColor(fc.info.category)
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    MilText { text: fc.info.name || ""; font.bold: true; color: Theme.text; wrapMode: Text.WrapAnywhere }
                    MilText { text: (fc.info.type || "") + " · " + (fc.info.size || ""); color: Theme.textFaint; font.pixelSize: 11; elide: Text.ElideRight; wrapMode: Text.NoWrap }
                    MilText { text: fc.info.modified || ""; color: Theme.textFaint; font.pixelSize: 11; elide: Text.ElideRight; wrapMode: Text.NoWrap }
                }
            }
        }
    }

    MilTitle { text: "Name conflict" }
    MilSubject { text: Sys.basename(d.target) }
    MilText {
        text: "already exists in \"" + Sys.parent(d.target) + "\"."
        wrapMode: Text.WrapAnywhere
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: 10
        FileCard { label: "On target"; info: d.existing }
        FileCard { label: "Incoming"; info: d.incoming }
    }
    MilCheck {
        id: applyAll
        Layout.fillWidth: true
        text: "Apply Skip / Keep Both / Replace to all remaining conflicts"
    }

    MilFooter {
        id: footer
        MilButton { text: "Cancel"; onClicked: { d.answered = true; d.close(); FileOps.resolveConflict(FileOps.Cancel) } }
        MilButton { text: "Skip"; onClicked: d.answer(FileOps.Skip, FileOps.SkipAll) }
        MilButton { text: "Skip All"; onClicked: d.answer(FileOps.SkipAll, FileOps.SkipAll) }
        MilButton { text: "Keep Both"; onClicked: d.answer(FileOps.KeepBoth, FileOps.KeepBothAll) }
        MilButton { text: "Replace All"; destructive: true; onClicked: d.answer(FileOps.ReplaceAll, FileOps.ReplaceAll) }
        MilButton { text: "Replace"; destructive: true; onClicked: d.answer(FileOps.Replace, FileOps.ReplaceAll) }
    }
}
