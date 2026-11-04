import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import ThreeLA.FileExplorer

MilDialog {
    id: d

    property var pickFn: null
    property var shells: []
    property bool loading: false
    property string mode: "off"
    property int pid: 0
    // Highlighted row: "off", "any" or a shell pid.
    property string chosen: "off"

    readonly property string currentKey: mode === "shell" ? String(pid) : mode
    // The highlighted row is what's followed now: the button stops following.
    readonly property bool unfollow: chosen === currentKey && currentKey !== "off"
    // The highlighted shell's Hyprland window flashes between its active and
    // inactive border while the dialog is open; every way out restores it.
    readonly property string flashTarget: {
        if (!opened) return ""
        const r = rows.find(x => x.key === chosen)
        return r && r.shell ? r.shell.address || "" : ""
    }
    property string flashLit: ""
    property bool flashPhase: false
    readonly property var rows: [
        { key: "off", title: "Off", detail: "Don't follow any terminal" },
        { key: "any", title: "Any terminal", detail: "Follow cd from every zsh" }
    ].concat(shells.map(s => ({
        key: String(s.pid),
        shell: s,
        title: [s.terminal, s.workspace ? "ws " + s.workspace : "", s.tty].filter(x => x).join("  ·  "),
        detail: s.cwdDisplay + (s.title ? "  —  " + s.title : "")
    })))

    function ask(mode, pid) {
        d.mode = mode
        d.pid = pid
        chosen = currentKey
        refresh()
        open()
    }

    function flash(address, on) {
        if (flashLit && (flashLit !== address || !on)) {
            Sys.flashWindow(flashLit, false)
            flashLit = ""
        }
        if (address && on) {
            Sys.flashWindow(address, true)
            flashLit = address
        }
    }

    onFlashTargetChanged: {
        flashPhase = flashTarget !== ""
        flash(flashTarget, flashPhase)
    }
    onClosed: flash("", false)
    Component.onDestruction: flash("", false)

    Timer {
        interval: 450
        repeat: true
        running: d.flashTarget !== ""
        onTriggered: {
            d.flashPhase = !d.flashPhase
            d.flash(d.flashTarget, d.flashPhase)
        }
    }

    function refresh() {
        loading = true
        Sys.requestShells()
    }

    function move(step) {
        const i = rows.findIndex(r => r.key === chosen)
        const j = Math.max(0, Math.min(rows.length - 1, i + step))
        chosen = rows[j].key
        list.positionViewAtIndex(j, ListView.Contain)
    }

    function accept() {
        const r = rows.find(x => x.key === chosen)
        if (!r || !Sys.followServer) return
        close()
        if (unfollow) pickFn("off", 0, "")
        else if (r.shell) pickFn("shell", r.shell.pid, r.shell.terminal + " " + r.shell.tty)
        else pickFn(r.key, 0, "")
    }

    Connections {
        target: Sys
        function onShellsReady(json) {
            d.shells = JSON.parse(json)
            d.loading = false
            if (!d.rows.some(r => r.key === d.chosen)) d.chosen = "off"
        }
    }

    header: "FOLLOW TERMINAL"
    tag: "SURVEILLANCE"
    cardWidth: 560
    buttonRow: footer
    onOpened: list.forceActiveFocus()

    MilTitle { text: "Follow terminal" }
    MilText { text: "A cd in the chosen zsh moves the active tab there. 2-way shells also cd along with the tab." }
    MilText {
        visible: !Sys.followServer
        text: "Another 3LA window is already following terminals."
        color: Theme.danger
    }
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: 300
        color: "transparent"
        border.color: Theme.border
        ListView {
            id: list
            anchors { fill: parent; margins: 1 }
            clip: true
            focus: true
            model: d.rows
            ScrollBar.vertical: TScrollBar {}
            Keys.onUpPressed: d.move(-1)
            Keys.onDownPressed: d.move(1)
            Keys.onReturnPressed: d.accept()
            Keys.onEnterPressed: d.accept()
            delegate: MilRow {
                id: row
                required property var modelData
                width: list.width
                height: 44
                current: d.chosen === modelData.key
                hot: ma.containsMouse
                RowLayout {
                    anchors { fill: parent; leftMargin: 10; rightMargin: 10 }
                    spacing: 10
                    Text {
                        text: row.modelData.shell ? G.terminal : row.modelData.key === "any" ? G.link : G.close
                        color: row.current ? Theme.primary : Theme.textDim
                        font.family: Theme.glyphFamily
                        font.pixelSize: 16
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        // Titles and paths are set by other programs: never render them as markup.
                        MilText { text: row.modelData.title; textFormat: Text.PlainText; color: row.current ? Theme.primary : Theme.text; elide: Text.ElideRight; wrapMode: Text.NoWrap }
                        MilText { text: row.modelData.detail; textFormat: Text.PlainText; color: Theme.textFaint; font.pixelSize: 11; elide: Text.ElideMiddle; wrapMode: Text.NoWrap }
                    }
                    MilLabel {
                        visible: !!row.modelData.shell && row.modelData.shell.twoWay
                        text: "2-way"
                        color: Theme.textDim
                    }
                    MilLabel {
                        visible: row.modelData.key === d.currentKey
                        text: "Current"
                        color: Theme.primary
                    }
                }
                MouseArea {
                    id: ma
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: d.chosen = row.modelData.key
                    onDoubleClicked: { d.chosen = row.modelData.key; d.accept() }
                }
            }
        }
    }
    MilLabel {
        text: d.loading ? "Scanning shells…" : d.shells.length + " zsh session" + (d.shells.length === 1 ? "" : "s")
    }

    MilFooter {
        id: footer
        MilButton { text: "Refresh"; onClicked: d.refresh() }
        MilButton { text: "Cancel"; onClicked: d.close() }
        MilButton { text: d.unfollow ? "Unfollow" : "Follow"; enabled: Sys.followServer; onClicked: d.accept() }
    }
}
