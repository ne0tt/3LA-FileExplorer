import QtQuick
import QtMultimedia

// Plays the follow-terminal cues ("link" / "unlink"), embedded from data/sounds/.
Item {
    function play(name) {
        player.stop()
        player.source = Qt.resolvedUrl("../data/sounds/" + name + ".mp3")
        player.play()
    }

    MediaPlayer {
        id: player
        audioOutput: AudioOutput {}
        onErrorOccurred: (error, message) => console.warn("FollowSound:", message)
    }
}
