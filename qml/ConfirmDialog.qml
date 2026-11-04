import QtQuick
import QtQuick.Layouts
import ThreeLA.FileExplorer

// Generic confirmation / notice. ask({ header, tag, title, subject, message, detail,
// acceptText, cancelText ("" hides it), danger, defaultAccept, onAccept }).
MilDialog {
    id: d

    property string titleText: ""
    property string subject: ""
    property string message: ""
    property string detail: ""
    property string acceptText: "OK"
    property string cancelText: "Cancel"
    property var acceptFn: null

    function ask(opts) {
        header = (opts.header || opts.title || "").toUpperCase()
        tag = opts.tag || ""
        titleText = opts.title || ""
        subject = opts.subject || ""
        message = opts.message || ""
        detail = opts.detail || ""
        acceptText = opts.acceptText || "OK"
        cancelText = opts.cancelText !== undefined ? opts.cancelText : "Cancel"
        danger = !!opts.danger
        acceptFn = opts.onAccept || null
        defaultIndex = opts.defaultAccept === false && cancelText ? 0 : -1
        open()
    }

    cardWidth: 460
    buttonRow: footer

    MilTitle { text: d.titleText; visible: text.length > 0 }
    MilSubject { text: d.subject }
    MilText { text: d.message; visible: text.length > 0 }
    MilText {
        text: d.detail
        visible: text.length > 0
        color: Theme.textFaint
        font.pixelSize: 11
        maximumLineCount: 14
        elide: Text.ElideRight
    }

    MilFooter {
        id: footer
        MilButton {
            text: d.cancelText
            visible: d.cancelText.length > 0
            onClicked: d.close()
        }
        MilButton {
            text: d.acceptText
            destructive: d.danger
            onClicked: {
                d.close()
                if (d.acceptFn) d.acceptFn()
            }
        }
    }
}
