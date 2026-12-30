import QtQuick
import QtQuick.Controls
import ThreeLA.FileExplorer

// Thunar-style folder tree for the side pane. Listings are lazy (one
// Sys.requestDirs per expanded folder) and the flat ListModel is diffed
// against the tree on every change, so scroll and hover survive refreshes.
ListView {
    id: tree

    required property var side
    property string currentPath: ""
    property bool showHidden: false
    // Extra roots after Home and File System: mounted drives and network mounts.
    property var mounts: []

    readonly property var roots: [
        { name: "Home", path: Sys.homePath, glyph: G.home, hasChildren: true },
        { name: "File System", path: "/", glyph: G.harddisk, hasChildren: true }
    ].concat(mounts.filter(d => d.mounted && d.mountPoint)
        .map(d => ({ name: d.name, path: d.mountPoint, glyph: d.glyph, hasChildren: true })))

    // A folder can sit under several roots (/home/me under Home and under /),
    // so rows and expansion are keyed "<root>|<path>"; listings by path only.
    property var kids: ({})      // path -> [{name, path, glyph, hasChildren}]
    property var open: ({})      // key -> true
    property var pending: ({})   // path -> true while a listing is in flight
    property string revealRoot: ""
    property string revealPath: ""

    clip: true
    boundsBehavior: Flickable.StopAtBounds
    model: ListModel { id: rows }
    ScrollBar.vertical: TScrollBar {}

    function keyOf(root, path) {
        return root + "|" + path
    }

    function join(dir, name) {
        return dir === "/" ? "/" + name : dir + "/" + name
    }

    function list(path) {
        if (pending[path]) return
        pending[path] = true
        Sys.requestDirs(path, showHidden)
    }

    function flatten() {
        const out = []
        const walk = (root, n, depth) => {
            const key = keyOf(root, n.path)
            const isOpen = !!open[key]
            const k = kids[n.path]
            out.push({
                key, path: n.path, name: n.name, glyph: n.glyph || G.folder, depth,
                hasChildren: k ? k.length > 0 : n.hasChildren,
                expanded: isOpen && !!k && k.length > 0,
                loading: isOpen && !k
            })
            if (isOpen && k)
                for (const c of k) walk(root, c, depth + 1)
        }
        for (const r of roots) walk(r.path, r, 0)
        return out
    }

    // Rows only ever appear or disappear in tree order, so dropping stale
    // keys and then walking both lists in step is enough.
    function sync() {
        const next = flatten()
        const keys = new Set(next.map(r => r.key))
        for (let i = rows.count - 1; i >= 0; --i)
            if (!keys.has(rows.get(i).key)) rows.remove(i)
        for (let i = 0; i < next.length; ++i) {
            const r = next[i]
            if (i < rows.count && rows.get(i).key !== r.key) {
                let j = -1
                for (let k = i + 1; k < rows.count; ++k)
                    if (rows.get(k).key === r.key) { j = k; break }
                if (j >= 0) rows.move(j, i, 1)
                else { rows.insert(i, r); continue }
            } else if (i >= rows.count) {
                rows.append(r)
                continue
            }
            const cur = rows.get(i)
            for (const f of ["name", "glyph", "depth", "hasChildren", "expanded", "loading"])
                if (cur[f] !== r[f]) rows.setProperty(i, f, r[f])
        }
    }

    function indexOfKey(key) {
        for (let i = 0; i < rows.count; ++i)
            if (rows.get(i).key === key) return i
        return -1
    }

    function toggle(key, path) {
        if (open[key]) {
            delete open[key]
        } else {
            open[key] = true
            // Cached children show at once; the fresh listing replaces them.
            list(path)
        }
        sync()
    }

    // Re-read every expanded folder (Show Hidden changed, or the tree was
    // hidden and may be stale); collapsed folders' listings are dropped.
    function relistOpen() {
        const keep = {}
        for (let i = 0; i < rows.count; ++i) {
            const r = rows.get(i)
            if (!open[r.key]) continue
            if (kids[r.path]) keep[r.path] = kids[r.path]
            pending[r.path] = false
            list(r.path)
        }
        kids = keep
    }

    // The main view re-read `path`: its subfolders (and whether its parent
    // still has any) may have changed.
    function refresh(path) {
        if (!visible) return
        if (kids[path]) list(path)
        const parent = Sys.parent(path)
        if (parent && parent !== path && kids[parent]) list(parent)
    }

    function reveal() {
        const p = currentPath
        revealPath = ""
        if (!p || p[0] !== "/") return
        let best = null
        for (const r of roots) {
            const under = p === r.path || p.startsWith(r.path === "/" ? "/" : r.path + "/")
            if (under && (!best || r.path.length > best.path.length)) best = r
        }
        if (!best) return
        revealRoot = best.path
        revealPath = p
        revealStep()
    }

    // Keeps the current folder reachable when `dir`'s listing lacks the next
    // step towards it (hidden while Show Hidden is off, or not listed yet).
    function ensureChild(dir) {
        const pre = dir === "/" ? "/" : dir + "/"
        if (!currentPath.startsWith(pre)) return
        const part = currentPath.slice(pre.length).split("/")[0]
        const next = join(dir, part)
        const k = kids[dir]
        if (!part || k.some(c => c.path === next)) return
        let at = k.findIndex(c => c.name.localeCompare(part) > 0)
        if (at < 0) at = k.length
        k.splice(at, 0, { name: part, path: next, glyph: G.folder, hasChildren: true })
    }

    // Opens each ancestor of revealPath in turn, waiting on listings as needed.
    function revealStep() {
        const root = revealRoot, p = revealPath
        if (!p) return
        const rel = p === root ? [] : p.slice(root === "/" ? 1 : root.length + 1).split("/")
        let cur = root
        for (const part of rel) {
            open[keyOf(root, cur)] = true
            const k = kids[cur]
            if (!k) {
                list(cur)
                sync()
                return
            }
            ensureChild(cur)
            cur = join(cur, part)
        }
        revealPath = ""
        sync()
        const i = indexOfKey(keyOf(root, p))
        if (i >= 0) positionViewAtIndex(i, ListView.Contain)
    }

    Connections {
        target: Sys
        function onDirsReady(path, json) {
            if (!tree.pending[path]) return
            delete tree.pending[path]
            tree.kids[path] = tree.side.parse(json)
            tree.ensureChild(path)
            if (tree.revealPath) tree.revealStep()
            else tree.sync()
        }
    }

    onCurrentPathChanged: if (visible) reveal()
    onRootsChanged: sync()
    onShowHiddenChanged: if (visible) relistOpen()
    onVisibleChanged: if (visible) { relistOpen(); reveal() }
    Component.onCompleted: { sync(); if (visible) reveal() }

    delegate: Rectangle {
        id: r

        required property string key
        required property string path
        required property string name
        required property string glyph
        required property int depth
        required property bool hasChildren
        required property bool expanded
        required property bool loading
        readonly property bool active: path === tree.currentPath

        readonly property color fill: active ? Theme.selection : ma.containsMouse || drop.containsDrag ? Theme.hover : "transparent"
        readonly property int edge: drop.containsDrag ? 2 : 0

        width: ListView.view.width
        height: tree.side.grow(26)
        radius: Theme.radius
        color: Theme.milSpec ? "transparent" : fill
        border.width: Theme.milSpec ? 0 : edge
        border.color: Theme.dropTarget

        MilHighlight {
            fill: r.fill
            stroke: Theme.dropTarget
            strokeWidth: r.edge
        }
        Glyph {
            id: chevron
            x: 4 + r.depth * 14
            width: 16
            anchors.verticalCenter: parent.verticalCenter
            visible: r.hasChildren || r.loading
            text: r.expanded || r.loading ? G.chevronDown : G.chevronRight
            size: 14
            color: r.active ? Theme.selectionText : Theme.textDim
            opacity: r.loading ? 0.4 : 1
        }
        Glyph {
            id: icon
            anchors.left: chevron.right
            anchors.leftMargin: 2
            anchors.verticalCenter: parent.verticalCenter
            width: 20
            text: r.glyph
            size: Math.max(12, Math.round(tree.side.fontSize * 1.5))
            color: r.active ? Theme.selectionText : r.depth === 0 ? Theme.secondary : Theme.primaryContainer
        }
        TText {
            id: label
            anchors.left: icon.right
            anchors.leftMargin: 8
            anchors.right: parent.right
            anchors.rightMargin: 6
            anchors.verticalCenter: parent.verticalCenter
            text: r.name
            elide: Text.ElideRight
            color: r.active ? Theme.selectionText : Theme.text
            font.pointSize: tree.side.fontSize
        }
        MouseArea {
            id: ma
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton)
                    tree.side.menuRequested({ path: r.path, name: r.name }, "folder")
                else if (mouse.button === Qt.MiddleButton)
                    tree.side.newTabRequested(r.path)
                else
                    tree.side.navigateRequested(r.path)
            }
            onDoubleClicked: mouse => { if (mouse.button === Qt.LeftButton) tree.toggle(r.key, r.path) }
        }
        ToolTip.visible: ma.containsMouse && label.truncated
        ToolTip.text: r.name
        ToolTip.delay: 600
        MouseArea {
            x: chevron.x - 4
            width: chevron.width + 6
            height: parent.height
            enabled: chevron.visible
            onClicked: tree.toggle(r.key, r.path)
        }
        DropArea {
            id: drop
            anchors.fill: parent
            onEntered: d => { if (!d.hasUrls) d.accepted = false }
            onDropped: d => tree.side.dropRequested(d, r.path)
        }
    }
}
