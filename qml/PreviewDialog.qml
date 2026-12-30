import QtQuick
import QtQuick.Controls
import QtMultimedia
import ThreeLA.FileExplorer

// Space-bar quick look for pictures, videos, audio and PDFs, framed like the dialogs.
// Left/Right step through the folder's other previewable files; PDF pages
// scroll vertically (Page Up/Down) and render through Qt's PDF image plugin.
Popup {
    id: d

    property var items: []          // [{ path, name, video, audio, pdf }]
    property int index: -1
    readonly property var current: index >= 0 && index < items.length ? items[index] : null
    readonly property bool isVideo: !!current && current.video
    readonly property bool isAudio: !!current && current.audio
    readonly property bool isPdf: !!current && current.pdf
    readonly property bool isMedia: isVideo || isAudio
    readonly property bool isPicture: !!current && !isMedia && !isPdf

    function show(pane, path) {
        // One call for the whole list instead of three per row.
        const list = JSON.parse(pane.model.mediaItems())
        items = list
        index = list.findIndex(i => i.path === path)
        if (index >= 0) open()
    }

    function step(delta) {
        if (!items.length) return
        player.stop()
        index = (index + delta + items.length) % items.length
    }

    function fmt(ms) {
        const s = Math.floor(ms / 1000)
        return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0")
    }

    onOpened: {
        scope.forceActiveFocus()
        if (isMedia) player.play()
    }
    // Release the decoded picture (and every cached GIF frame) and the
    // player's media while hidden.
    onClosed: {
        player.stop()
        index = -1
        items = []
    }

    parent: Overlay.overlay
    x: 24
    y: 24
    width: parent ? parent.width - 48 : 800
    height: parent ? parent.height - 48 : 600
    modal: true
    focus: true
    padding: 0
    closePolicy: Popup.CloseOnEscape

    Overlay.modal: Rectangle { color: "#d0000000" }

    background: MilCard {
        id: card
        header: "PREVIEW"
        tag: d.isVideo ? "VIDEO" : d.isAudio ? "AUDIO" : d.isPdf ? "PDF" : "IMAGE"
    }

    contentItem: FocusScope {
        id: scope
        focus: true

        Keys.onPressed: event => {
            switch (event.key) {
            case Qt.Key_Space:
                if (d.isMedia)
                    player.playbackState === MediaPlayer.PlayingState ? player.pause() : player.play()
                else
                    d.close()
                break
            case Qt.Key_Left:
            case Qt.Key_Up:
                d.step(-1)
                break
            case Qt.Key_Right:
            case Qt.Key_Down:
                d.step(1)
                break
            case Qt.Key_PageUp:
            case Qt.Key_PageDown:
                if (!d.isPdf) return
                pages.positionViewAtIndex(Math.max(0, Math.min(pages.count - 1,
                    pages.page + (event.key === Qt.Key_PageDown ? 1 : -1))), ListView.Beginning)
                break
            case Qt.Key_Home:
                d.index = 0
                break
            case Qt.Key_End:
                d.index = d.items.length - 1
                break
            default:
                return
            }
            event.accepted = true
        }

        // File name, position and actions under the title bar.
        Row {
            id: info
            x: 18
            y: card.headerHeight + 6
            spacing: 14
            TText {
                text: d.current ? d.current.name : ""
                font.bold: true
                elide: Text.ElideMiddle
                width: Math.min(implicitWidth, scope.width - 360)
            }
            TText {
                text: (d.index + 1) + " / " + d.items.length
                color: Theme.textFaint
            }
            TText {
                visible: d.isPdf && pages.count > 0
                text: "page " + (pages.page + 1) + " of " + pages.count
                color: Theme.textFaint
            }
        }
        Row {
            anchors.right: parent.right
            anchors.rightMargin: 14
            y: card.headerHeight + 2
            spacing: 4
            GlyphButton { glyph: G.back; tip: "Previous (Left)"; enabled: d.items.length > 1; onClicked: d.step(-1) }
            GlyphButton { glyph: G.forward; tip: "Next (Right)"; enabled: d.items.length > 1; onClicked: d.step(1) }
            GlyphButton {
                glyph: G.openNew
                tip: "Open with default application"
                onClicked: {
                    Sys.openPaths([d.current.path])
                    d.close()
                }
            }
            GlyphButton { glyph: G.close; tip: "Close (Esc)"; onClicked: d.close() }
        }

        Item {
            id: stage
            anchors.fill: parent
            anchors.topMargin: card.headerHeight + 40
            anchors.leftMargin: 18
            anchors.rightMargin: 18
            anchors.bottomMargin: d.isMedia ? 64 : 18
            clip: true

            AnimatedImage {
                id: picture
                anchors.fill: parent
                visible: d.isPicture
                source: d.isPicture ? Sys.toUri(d.current.path) : ""
                // Never upscale small pictures past their own size.
                fillMode: implicitWidth <= stage.width && implicitHeight <= stage.height ? Image.Pad : Image.PreserveAspectFit
                asynchronous: true
                autoTransform: true
                smooth: true
                mipmap: true
                cache: false
                sourceSize.width: Math.max(1, stage.width * 2)
            }
            TText {
                anchors.centerIn: parent
                visible: (d.isPicture && picture.status === Image.Error) || (d.isPdf && pdfProbe.status === Image.Error)
                text: d.isPdf ? "Cannot display this PDF" : "Cannot display this image"
                color: Theme.danger
            }

            // Loads page 1 at a token size just to learn the page count
            // (frameCount) and the first page's aspect ratio.
            Image {
                id: pdfProbe
                visible: false
                source: d.isPdf ? Sys.toUri(d.current.path) : ""
                asynchronous: true
                cache: false
                sourceSize.width: 64
            }

            ListView {
                id: pages
                // Page under the top of the viewport.
                readonly property int page: Math.max(0, indexAt(width / 2, contentY + 1))
                readonly property real aspect: pdfProbe.implicitWidth > 0 ? pdfProbe.implicitHeight / pdfProbe.implicitWidth : 1.414
                anchors.fill: parent
                visible: d.isPdf
                model: d.isPdf && pdfProbe.status === Image.Ready ? Math.max(1, pdfProbe.frameCount) : 0
                spacing: 12
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                cacheBuffer: height
                ScrollBar.vertical: TScrollBar {}
                onModelChanged: positionViewAtBeginning()

                delegate: Item {
                    id: pageItem
                    required property int index
                    readonly property real pageW: Math.min(pages.width - 16, 1100)
                    width: pages.width
                    height: pageImg.status === Image.Ready && pageImg.implicitWidth > 0
                        ? pageW * pageImg.implicitHeight / pageImg.implicitWidth
                        : pageW * pages.aspect

                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: pageItem.pageW
                        height: parent.height
                        color: "white"

                        Image {
                            id: pageImg
                            anchors.fill: parent
                            source: Sys.toUri(d.current.path)
                            currentFrame: pageItem.index
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            cache: false
                            smooth: true
                            sourceSize.width: Math.max(1, pageItem.pageW * Screen.devicePixelRatio)
                        }
                    }
                }
            }

            VideoOutput {
                id: video
                anchors.fill: parent
                visible: d.isVideo
            }

            // Audio has no picture: a note glyph and the track's tags.
            Column {
                anchors.centerIn: parent
                width: parent.width
                visible: d.isAudio
                spacing: 8

                // Ogg/Opus keep their tags on the stream, not the container.
                readonly property var meta: player.metaData
                readonly property var trackMeta: player.audioTracks[Math.max(0, player.activeAudioTrack)]
                function tag(key) {
                    return meta.stringValue(key) || (trackMeta ? trackMeta.stringValue(key) : "")
                }
                readonly property string title: tag(MediaMetaData.Title)
                readonly property string artist: tag(MediaMetaData.ContributingArtist) || tag(MediaMetaData.AlbumArtist)
                readonly property string album: tag(MediaMetaData.AlbumTitle)

                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: "\u{F001}"
                    color: Theme.primary
                    font.family: Theme.glyphFamily
                    font.pixelSize: Math.min(160, stage.height / 3)
                }
                TText {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideMiddle
                    text: parent.title || (d.current ? d.current.name : "")
                    font.bold: true
                }
                TText {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideRight
                    visible: text.length > 0
                    text: [parent.artist, parent.album].filter(s => s).join(" — ")
                    color: Theme.textDim
                }
                TText {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    visible: player.error !== MediaPlayer.NoError
                    text: "Cannot play this file"
                    color: Theme.danger
                }
            }
        }

        MediaPlayer {
            id: player
            source: d.isMedia ? Sys.toUri(d.current.path) : ""
            videoOutput: video
            audioOutput: AudioOutput { id: audio }
            // Start each video or track once its source is in place (stepping to it
            // with Left/Right changes the source after `current`).
            onSourceChanged: if (source.toString() !== "" && d.opened) play()
        }

        // Media transport: play/pause, seek bar, time, mute.
        Row {
            visible: d.isMedia
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 18
            height: 32
            spacing: 10

            GlyphButton {
                glyph: player.playbackState === MediaPlayer.PlayingState ? "\u{F03E4}" : "\u{F040A}"
                tip: "Play/Pause (Space)"
                onClicked: player.playbackState === MediaPlayer.PlayingState ? player.pause() : player.play()
            }
            Item {
                id: seek
                width: parent.width - 32 - 130 - 32 - 30
                height: parent.height
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    height: 4
                    color: Theme.border
                    Rectangle {
                        width: player.duration > 0 ? parent.width * player.position / player.duration : 0
                        height: parent.height
                        color: Theme.primary
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    onPressed: mouse => player.setPosition(player.duration * mouse.x / width)
                    onPositionChanged: mouse => { if (pressed) player.setPosition(player.duration * Math.max(0, Math.min(1, mouse.x / width))) }
                }
            }
            TText {
                anchors.verticalCenter: parent.verticalCenter
                width: 130
                horizontalAlignment: Text.AlignRight
                text: d.fmt(player.position) + " / " + d.fmt(player.duration)
                color: Theme.textDim
            }
            GlyphButton {
                glyph: audio.muted ? "\u{F0581}" : "\u{F057E}"
                tip: "Mute"
                onClicked: audio.muted = !audio.muted
            }
        }
    }
}
