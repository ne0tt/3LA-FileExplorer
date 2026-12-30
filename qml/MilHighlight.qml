import QtQuick
import QtQuick.Shapes
import ThreeLA.FileExplorer

// Row highlight in MilCard's shape: top-left and bottom-right corners cut at
// 45°. Hidden unless MilSpec is on, where it replaces the rounded fill.
Shape {
    id: hl

    property color fill: "transparent"
    property color stroke: "transparent"
    property real strokeWidth: 0
    property real chamfer: Math.min(8, height / 2)
    readonly property real o: strokeWidth / 2

    anchors.fill: parent
    visible: Theme.milSpec && (fill.a > 0 || strokeWidth > 0)
    preferredRendererType: Shape.CurveRenderer

    ShapePath {
        fillColor: hl.fill
        strokeColor: hl.strokeWidth > 0 ? hl.stroke : "transparent"
        strokeWidth: hl.strokeWidth > 0 ? hl.strokeWidth : -1
        startX: hl.chamfer
        startY: hl.o
        PathLine { x: hl.width - hl.o; y: hl.o }
        PathLine { x: hl.width - hl.o; y: hl.height - hl.chamfer }
        PathLine { x: hl.width - hl.chamfer; y: hl.height - hl.o }
        PathLine { x: hl.o; y: hl.height - hl.o }
        PathLine { x: hl.o; y: hl.chamfer }
        PathLine { x: hl.chamfer; y: hl.o }
    }
}
