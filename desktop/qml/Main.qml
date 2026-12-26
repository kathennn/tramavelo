import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Native

ApplicationWindow {
    id: app
    required property var studio
    required property var assistant
    required property var pathChooser
    required property var localBridge
    width: 1360; height: 870
    minimumWidth: 1060; minimumHeight: 710
    visible: true
    title: qsTr("Tramavelo") + (studio.hasProject ? " · " + studio.projectName : "")
    color: "#101a28"
    readonly property color canvas: "#0b131f"
    readonly property color panel: "#152131"
    readonly property color inset: "#192739"
    readonly property color rule: "#304158"
    readonly property color ink: "#f2f5fa"
    readonly property color soft: "#b1c0d3"
    readonly property color muted: "#91a4bc"
    readonly property color gold: "#ffc66e"
    readonly property color teal: "#82dcc8"
    property int selected: 0
    property int seekFrame: 0
    property int selectedAtFrame: -1
    readonly property var clip: studio.clips[selected] || ({})
    readonly property bool working: studio.busy || studio.playing
    readonly property var uiLocale: Qt.locale(studio.language)
    function lengthText(frames) {
        return studio.fps ? qsTr("%1 s").arg((frames / studio.fps).toLocaleString(uiLocale, "f", 2)) : ""
    }
    function statusText() {
        if (studio.playing) return qsTr("Playing a silent preview · CPU")
        if (studio.preparingPlayback) return qsTr("Preparing a short preview…")
        switch (studio.state) {
        case 1: return qsTr("Checking the project…")
        case 2: return qsTr("Loading preview…")
        case 3: return qsTr("Validating the edit…")
        case 4: return studio.progress === studio.progressTotal && studio.progressTotal > 0
            ? qsTr("Checking video and audio…")
            : qsTr("Rendering: %1 of %2 frames").arg(studio.progress).arg(studio.progressTotal)
        case 5: return qsTr("Verified MP4 saved.")
        case 6: return qsTr("Operation cancelled. No output was published.")
        case 7: return qsTr("The engine could not finish. Open the details, then check the file and try again.")
        case 8: return qsTr("Choose a valid local Tramavelo timeline (.json).")
        case 9: return qsTr("Use a new .mp4 file in a writable local folder that supports hard links.")
        case 10: return qsTr("The project was changed in another editor. Reopen it before saving again.")
        case 11: return qsTr("Could not copy the example. Choose an empty writable folder.")
        case 12: return qsTr("Install FFmpeg to export MP4.")
        default: return studio.hasProject ? qsTr("Preview · CPU") : qsTr("Local mode · No account needed")
        }
    }
    Connections {
        target: studio
        function onChanged() {
            if (studio.clips.length > 0 && app.selected >= studio.clips.length) app.selected = studio.clips.length - 1
            if (!studio.busy) {
                app.seekFrame = studio.frame
                if (studio.state === 0 && studio.frame !== selectedAtFrame) {
                    selectedAtFrame = studio.frame
                    for (let i = studio.clips.length - 1; i >= 0; --i) {
                        if (studio.clips[i].timeline_start <= studio.frame) { app.selected = i; break }
                    }
                }
            }
        }
    }
    palette.window: app.panel
    palette.base: app.canvas
    palette.alternateBase: app.inset
    palette.windowText: app.ink
    palette.text: app.ink
    palette.button: app.inset
    palette.buttonText: app.ink
    palette.highlight: app.gold
    palette.highlightedText: app.canvas
    palette.mid: app.rule
    palette.placeholderText: app.muted
    Component.onCompleted: launchFocus.forceActiveFocus()
    onClosing: function(event) {
        if (working) { event.accepted = false; closeConfirm.open() }
    }

    component Card: Rectangle {
        color: app.panel; radius: 10; border.color: app.rule
    }
    component Copy: Label {
        color: app.ink; font.pixelSize: 14
        wrapMode: Text.WordWrap
    }
    component Kicker: Copy {
        color: app.gold; font.pixelSize: 12; font.bold: true; font.letterSpacing: 1.1
    }
    component Heading: Copy { font.pixelSize: 24; font.bold: true }
    component Action: Button {
        id: control
        property bool accent: false
        implicitHeight: 39
        horizontalPadding: 14
        Accessible.name: text
        font.pixelSize: 14; font.bold: true
        background: Rectangle {
            radius: 6
            color: !control.enabled ? app.panel : control.accent ? app.gold : control.down ? app.rule : app.inset
            border.color: control.visualFocus ? app.teal : control.accent ? app.gold : app.rule
            border.width: control.visualFocus ? 2 : 1
        }
        contentItem: Label {
            text: control.text; font: control.font
            horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
            color: !control.enabled ? app.muted : control.accent ? app.canvas : app.ink
        }
    }

    AssistantPanel { id: chat; objectName: "aiChatDialog"; assistant: app.assistant; bridge: app.localBridge; onChooseOutput: app.pathChooser.open(3, app) }
    Native.FileDialog {
        id: openGlb
        title: qsTr("Choose a local 3D scene")
        nameFilters: [qsTr("GLB scenes (*.glb)")]
        onAccepted: { sourceDialog.setScene(selectedFile, "", ""); studio.clearGlb() }
    }
    Dialog {
        id: sourceDialog
        objectName: "sourcePreviewDialog"
        anchors.centerIn: Overlay.overlay
        width: 654; height: Math.min(718, app.height - 80)
        modal: true
        closePolicy: Popup.NoAutoClose
        title: qsTr("3D source preview")
        property url sceneFile: studio.sampleGlb
        function setScene(file, camera, clip) {
            sceneFile = file
            sourceFrame.value = 0
            cameraName.text = camera
            clipName.text = clip
        }
        onOpened: { vulkanOption.checked = false; setScene(studio.sampleGlb, "close", "Signal"); studio.clearGlb(); cpuPreview.forceActiveFocus() }
        contentItem: ColumnLayout {
            spacing: 9
            Copy { text: qsTr("Render a GLB frame without changing the timeline. CPU is the default."); Layout.fillWidth: true; color: app.soft }
            Copy { text: sourceDialog.sceneFile.toString() === studio.sampleGlb.toString() ? qsTr("Scene: the blue signal example") : sourceDialog.sceneFile.toString().split("/").pop(); Layout.fillWidth: true; wrapMode: Text.WrapAnywhere }
            RowLayout {
                Action { text: qsTr("Choose GLB…"); enabled: !working; onClicked: openGlb.open() }
                Action { text: qsTr("Use example"); enabled: !working; onClicked: { sourceDialog.setScene(studio.sampleGlb, "close", "Signal"); studio.clearGlb() } }
                Item { Layout.fillWidth: true }
                Copy { text: qsTr("Frame (starts at 0)") }
                SpinBox { id: sourceFrame; from: 0; to: 719; editable: true; enabled: !working; Accessible.name: qsTr("Source frame") }
            }
            RowLayout {
                ColumnLayout {
                    Layout.fillWidth: true; spacing: 3
                    Copy { id: cameraLabel; text: qsTr("Camera name or index"); color: app.soft }
                    TextField { id: cameraName; Layout.fillWidth: true; enabled: !working; maximumLength: 160; Accessible.name: cameraLabel.text }
                }
                ColumnLayout {
                    Layout.fillWidth: true; spacing: 3
                    Copy { id: clipLabel; text: qsTr("Animation name or index"); color: app.soft }
                    TextField { id: clipName; Layout.fillWidth: true; enabled: !working; maximumLength: 160; Accessible.name: clipLabel.text }
                }
            }
            RowLayout {
                Action { text: qsTr("Check Vulkan…"); enabled: !working; onClicked: { vulkanOption.checked = false; studio.probeVulkan() } }
                CheckBox {
                    id: vulkanOption; text: qsTr("Vulkan visibility (experimental)")
                    enabled: !working && studio.vulkanAvailable
                    Accessible.name: text
                }
            }
            Image {
                Layout.fillWidth: true; Layout.fillHeight: true
                fillMode: Image.PreserveAspectFit
                cache: false; source: studio.sourceImage
                Accessible.role: Accessible.Graphic
                Accessible.name: qsTr("Rendered 3D source")
            }
            Copy {
                Layout.fillWidth: true; color: app.soft
                Accessible.role: Accessible.StaticText
                text: {
                    switch (studio.sourceState) {
                    case 1: return qsTr("Checking for a compatible Vulkan device…")
                    case 2: return qsTr("Rendering a source frame…")
                    case 3: return qsTr("Actual visibility / shading / Vulkan tiles: %1").arg(studio.sourceBackend)
                    case 4: return qsTr("Could not finish. Use CPU or check the local GLB, camera and driver.")
                    case 5: return qsTr("Source preview cancelled.")
                    default: return studio.vulkanAvailable ? qsTr("Vulkan is available. Turn it on to try it.")
                        : studio.sourceDetails.length ? qsTr("No compatible Vulkan device was found. You can still use CPU.")
                        : qsTr("This control does not change the CPU timeline compositor or Qt drawing mode.")
                    }
                }
            }
            ScrollView {
                visible: studio.sourceDetails.length > 0
                Layout.fillWidth: true; Layout.preferredHeight: 70
                TextArea { text: studio.sourceDetails; readOnly: true; wrapMode: Text.WrapAnywhere; Accessible.name: qsTr("Engine details") }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Action {
                    id: cpuPreview; objectName: "renderSourceButton"; text: qsTr("Render frame"); accent: true; enabled: !working
                    onClicked: studio.previewGlb(sourceDialog.sceneFile, sourceFrame.value, cameraName.text, clipName.text, vulkanOption.enabled && vulkanOption.checked)
                }
                Action { text: qsTr("Cancel render"); visible: working; onClicked: studio.cancel() }
                Action { text: qsTr("Close"); enabled: !working; onClicked: sourceDialog.close() }
            }
        }
    }
    Connections {
        target: app.pathChooser
        function onPathConfirmed(mode, file) {
            if (mode === 0) { app.selected = 0; studio.openProject(file) }
            else if (mode === 1) { app.selected = 0; studio.createProject(file) }
            else if (mode === 3) { if (chat.visible) app.localBridge.start(file) }
            else {
                studio.exportMp4(file)
                if (studio.state === 4) renderDialog.open()
                else if (studio.state === 12) ffmpegDialog.open()
            }
        }
    }
    Dialog {
        id: ffmpegDialog
        objectName: "ffmpegDialog"
        anchors.centerIn: Overlay.overlay
        width: Math.min(500, app.width - 48)
        modal: true
        title: qsTr("FFmpeg is needed to export MP4")
        contentItem: ColumnLayout {
            spacing: 14
            Copy {
                Layout.fillWidth: true
                text: qsTr("Install FFmpeg for your system, including ffprobe and H.264/AAC encoding support. Make sure ffmpeg and ffprobe are on PATH, then restart Tramavelo and try exporting again. Tramavelo will not install anything for you.")
                wrapMode: Text.WordWrap
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Action { text: qsTr("FFmpeg downloads"); onClicked: Qt.openUrlExternally("https://ffmpeg.org/download.html") }
                Action { text: qsTr("Close"); onClicked: ffmpegDialog.close() }
            }
        }
    }
    Dialog {
        id: closeConfirm
        width: 420
        anchors.centerIn: Overlay.overlay
        title: qsTr("A local job is still running")
        modal: true
        standardButtons: Dialog.Ok | Dialog.Cancel
        onAccepted: studio.cancel()
        contentItem: Copy { text: qsTr("Cancel the job? You can close Tramavelo when it stops.") }
    }
    Dialog {
        id: renderDialog
        objectName: "renderDialog"
        anchors.centerIn: Overlay.overlay
        width: 540
        modal: true
        closePolicy: Popup.NoAutoClose
        title: qsTr("Export MP4")
        contentItem: ColumnLayout {
            spacing: 15
            Copy { text: qsTr("Local video · H.264 with optional AAC audio · CPU"); Layout.fillWidth: true; color: app.soft }
            Copy { text: app.statusText(); Layout.fillWidth: true; font.bold: true; Accessible.role: Accessible.StaticText }
            ProgressBar {
                Layout.fillWidth: true
                from: 0; to: Math.max(1, studio.progressTotal); value: studio.progress
                indeterminate: working && (studio.progress === 0 || studio.progress === studio.progressTotal)
                Accessible.name: qsTr("Render progress")
            }
            Copy {
                text: studio.exportedFile.toString().replace(/^file:\/\//, "")
                visible: studio.state === 5; Layout.fillWidth: true; color: app.teal
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Action { text: qsTr("Cancel render"); visible: working; onClicked: studio.cancel() }
                Action { text: qsTr("Close"); visible: !working; onClicked: renderDialog.close() }
            }
        }
    }
    Dialog {
        id: errorDialog
        anchors.centerIn: Overlay.overlay
        width: 610; height: 330
        modal: true
        title: qsTr("Engine details")
        standardButtons: Dialog.Close
        contentItem: ScrollView {
            TextArea {
                text: studio.details; readOnly: true; wrapMode: TextEdit.WrapAnywhere
                Accessible.name: qsTr("Engine details")
            }
        }
    }

    header: ToolBar {
        background: Rectangle { color: app.color; border.color: app.rule }
        contentItem: RowLayout {
            spacing: 14
            Image { source: "qrc:/qt/qml/Tramavelo/Desktop/logo.png"; Layout.preferredWidth: 34; Layout.preferredHeight: 34; Layout.leftMargin: 17; fillMode: Image.PreserveAspectFit }
            Heading { text: qsTr("Tramavelo"); font.pixelSize: 19 }
            Copy { text: studio.hasProject ? studio.projectName : qsTr("Home"); color: app.soft; Layout.fillWidth: true; elide: Text.ElideRight; wrapMode: Text.NoWrap }
            Label { text: qsTr("Language"); color: app.soft }
            ComboBox {
                objectName: "interfaceLanguage"
                Layout.preferredWidth: 123
                model: ["English", "Español"]
                currentIndex: studio.language === "es" ? 1 : 0
                Accessible.name: qsTr("Interface language")
                onActivated: index => studio.setLanguage(index === 1 ? "es" : "en")
            }
            Action { objectName: "sourcePreviewButton"; text: qsTr("3D source…"); enabled: !working; onClicked: sourceDialog.open() }
            Action { objectName: "aiChatButton"; text: qsTr("AI chat…"); onClicked: chat.open() }
            Action { text: qsTr("Projects"); enabled: studio.hasProject && !working; visible: studio.hasProject; onClicked: studio.closeProject() }
            Action { objectName: "exportTimelineButton"; text: qsTr("Export MP4…"); accent: true; visible: studio.hasProject; enabled: !working; onClicked: app.pathChooser.open(2, app); Layout.rightMargin: 14 }
            Item { visible: !studio.hasProject; Layout.preferredWidth: 5 }
        }
    }
    footer: ToolBar {
        background: Rectangle { color: app.color; border.color: app.rule }
        contentItem: RowLayout {
            spacing: 11
            Rectangle { width: 8; height: 8; radius: 4; color: studio.state >= 7 ? "#ffa58a" : app.teal; Layout.leftMargin: 17 }
            Copy { text: app.statusText(); color: app.soft; Layout.fillWidth: true }
            Action { visible: studio.details.length > 0; text: qsTr("Details…"); onClicked: errorDialog.open() }
            Copy { text: studio.safeMode ? qsTr("Interface: software mode") : qsTr("Interface: standard mode"); color: app.muted; Layout.rightMargin: 17 }
        }
    }

    ColumnLayout {
        anchors.fill: parent; anchors.margins: 18; spacing: 15
        visible: !studio.hasProject
        Card {
            Layout.fillWidth: true; Layout.fillHeight: true
            color: app.canvas
            RowLayout {
                anchors.fill: parent; anchors.margins: 32; spacing: 40
                ColumnLayout {
                    Layout.fillWidth: true; spacing: 15
                    Image { source: "qrc:/qt/qml/Tramavelo/Desktop/logo.png"; Layout.preferredWidth: 65; Layout.preferredHeight: 65; fillMode: Image.PreserveAspectFit }
                    Kicker { text: qsTr("TRAMAVELO DESKTOP") }
                    Heading { text: qsTr("Create, edit and render locally."); font.pixelSize: 39; Layout.fillWidth: true }
                    Copy { text: qsTr("2D and 3D projects without an account or an internet connection."); color: app.soft; font.pixelSize: 17; Layout.fillWidth: true }
                    RowLayout {
                        spacing: 10
                        Action { id: launchFocus; objectName: "newTimelineButton"; text: qsTr("New from example…"); accent: true; enabled: !working; onClicked: app.pathChooser.open(1, app) }
                        Action { text: qsTr("Open a project…"); enabled: !working; onClicked: app.pathChooser.open(0, app) }
                    }
                }
                Card {
                    Layout.preferredWidth: 283; Layout.fillHeight: true; Layout.maximumHeight: 415
                    color: app.panel
                    ColumnLayout {
                        anchors.fill: parent; anchors.margins: 21; spacing: 13
                        Kicker { text: qsTr("OPEN AND TRY") }
                        Heading { text: qsTr("The blue signal"); Layout.fillWidth: true }
                        RowLayout {
                            Layout.fillWidth: true; Layout.fillHeight: true; spacing: 8
                            Image { source: studio.sample2d; Layout.fillWidth: true; Layout.fillHeight: true; fillMode: Image.PreserveAspectFit }
                            Image { source: studio.sample3d; Layout.fillWidth: true; Layout.fillHeight: true; fillMode: Image.PreserveAspectFit }
                        }
                        Copy { text: qsTr("A local example with a 2D title, a generated 3D shot, audio and on-screen text."); Layout.fillWidth: true; color: app.soft }
                        Item { Layout.fillHeight: true }
                        Action { objectName: "openExample"; text: qsTr("Open example"); enabled: !working; onClicked: studio.openExample() }
                    }
                }
            }
        }
        Card {
            Layout.fillWidth: true; Layout.preferredHeight: 90
            RowLayout {
                anchors.fill: parent; anchors.margins: 18
                ColumnLayout {
                    Layout.fillWidth: true; spacing: 5
                    Copy { text: qsTr("Your projects stay on this computer."); font.bold: true }
                    Copy { text: qsTr("The editor and export do not require an AI provider."); color: app.soft }
                }
                Action { text: qsTr("Open a project…"); enabled: !working; onClicked: app.pathChooser.open(0, app) }
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent; anchors.margins: 14; spacing: 12
        visible: studio.hasProject
        RowLayout {
            Layout.fillWidth: true; Layout.fillHeight: true; spacing: 12
            Card {
                Layout.fillHeight: true; Layout.preferredWidth: 217
                ColumnLayout {
                    anchors.fill: parent; anchors.margins: 15; spacing: 11
                    Heading { text: qsTr("Project") }
                    Kicker { text: qsTr("SHOTS") }
                    ListView {
                        Layout.fillWidth: true; Layout.fillHeight: true
                        model: studio.clips
                        clip: true; spacing: 6
                        currentIndex: app.selected
                        delegate: Action {
                            required property int index
                            required property var modelData
                            width: ListView.view.width
                            accent: index === app.selected
                            text: qsTr("%1 · %2").arg(index + 1).arg(modelData.source)
                            onClicked: { app.selected = index; studio.seek(modelData.timeline_start) }
                        }
                    }
                    Copy { text: studio.hasAudio ? qsTr("Audio: attached WAV") : qsTr("No attached audio"); color: app.soft }
                    Copy { text: studio.hasCaptions ? qsTr("Captions: attached track") : qsTr("No caption track"); color: app.soft }
                }
            }
            Card {
                Layout.fillHeight: true; Layout.fillWidth: true
                color: app.canvas
                ColumnLayout {
                    anchors.fill: parent; anchors.margins: 14; spacing: 8
                    RowLayout {
                        Layout.fillWidth: true
                        Kicker { text: qsTr("PREVIEW"); Layout.fillWidth: true }
                        Copy { color: app.soft; text: qsTr("%1 × %2").arg(studio.width).arg(studio.height) }
                    }
                    Image {
                        Layout.fillHeight: true; Layout.fillWidth: true
                        fillMode: Image.PreserveAspectFit
                        cache: false; asynchronous: false
                        source: studio.previewImage
                        Accessible.role: Accessible.Graphic
                        Accessible.name: qsTr("Rendered preview at frame %1").arg(studio.frame + 1)
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 8
                        Action {
                            objectName: "playTimelinePreview"
                            text: studio.playing || studio.preparingPlayback ? qsTr("Stop") : qsTr("Play preview")
                            enabled: studio.playing || studio.preparingPlayback || (!working && studio.frames > 1)
                            Accessible.description: qsTr("Play up to four seconds from this frame without sound")
                            onClicked: studio.playing || studio.preparingPlayback ? studio.stopPreview() : studio.playPreview()
                        }
                        Action { text: qsTr("Previous frame"); enabled: !working && studio.frame > 0; onClicked: studio.seek(studio.frame - 1) }
                        Slider {
                            id: scrub
                            Layout.fillWidth: true
                            from: 0; to: Math.max(0, studio.frames - 1); stepSize: 1
                            value: app.seekFrame
                            enabled: !working && studio.frames > 1
                            Accessible.name: qsTr("Preview frame")
                            onMoved: { app.seekFrame = Math.round(value); if (!pressed) studio.seek(app.seekFrame) }
                            onPressedChanged: if (!pressed && app.seekFrame !== studio.frame) studio.seek(app.seekFrame)
                        }
                        Action { text: qsTr("Next frame"); enabled: !working && studio.frame + 1 < studio.frames; onClicked: studio.seek(studio.frame + 1) }
                    }
                }
            }
            Card {
                Layout.fillHeight: true; Layout.preferredWidth: 267
                ColumnLayout {
                    anchors.fill: parent; anchors.margins: 15; spacing: 9
                    Heading { text: qsTr("Inspector") }
                    Kicker { text: qsTr("SHOT %1").arg(selected + 1) }
                    Copy { text: qsTr("Source: %1").arg(app.clip.source || ""); Layout.fillWidth: true }
                    Copy { text: qsTr("Starts at frame %1").arg((app.clip.timeline_start || 0) + 1); color: app.soft }
                    Copy { text: qsTr("Length: %1 frames").arg(app.clip.count || 0); color: app.soft }
                    RowLayout {
                        Action { text: qsTr("Earlier"); enabled: !working && selected > 0; onClicked: { studio.moveClip(selected, selected - 1); selected-- } }
                        Action { text: qsTr("Later"); enabled: !working && selected + 1 < studio.clips.length; onClicked: { studio.moveClip(selected, selected + 1); selected++ } }
                    }
                    Copy { text: qsTr("Split at a frame inside this shot:"); color: app.soft; Layout.fillWidth: true }
                    RowLayout {
                        SpinBox {
                            id: splitAt
                            objectName: "splitFrameInput"
                            from: 1; to: Math.max(1, (app.clip.count || 1) - 1)
                            editable: true; Layout.preferredWidth: 107
                            enabled: !working && (app.clip.count || 0) > 1
                            Accessible.name: qsTr("Split frame within the shot")
                        }
                        Action { objectName: "splitTimelineButton"; text: qsTr("Split"); enabled: splitAt.enabled; onClicked: studio.splitClip(selected, splitAt.value) }
                    }
                    Item { Layout.fillHeight: true }
                    Copy { text: qsTr("Changes are checked by Tramavelo before saving."); color: app.muted; Layout.fillWidth: true }
                }
            }
        }
        Card {
            Layout.fillWidth: true; Layout.preferredHeight: 149
            ColumnLayout {
                anchors.fill: parent; anchors.margins: 14; spacing: 8
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 14
                    Heading { text: qsTr("Timeline"); font.pixelSize: 21 }
                    Kicker { text: qsTr("Frame %1 / %2").arg(studio.frame + 1).arg(studio.frames); Layout.fillWidth: true }
                    Copy { text: qsTr("%1 fps · %2").arg(studio.fps).arg(app.lengthText(studio.frames)); color: app.soft }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Copy { text: qsTr("Video"); Layout.preferredWidth: 92 }
                    Rectangle {
                        id: track
                        Layout.fillWidth: true; Layout.preferredHeight: 30
                        color: app.canvas; radius: 4; clip: true
                        Repeater {
                            model: studio.clips
                            delegate: Rectangle {
                                required property var modelData
                                required property int index
                                x: track.width * modelData.timeline_start / Math.max(1, studio.frames)
                                y: 2; height: parent.height - 4
                                width: Math.max(1, track.width * modelData.count / Math.max(1, studio.frames) - 2)
                                color: index === selected ? "#60462e" : "#294560"
                                radius: 4
                                Copy { anchors.fill: parent; anchors.margins: 5; text: modelData.source; font.pixelSize: 12; elide: Text.ElideRight; wrapMode: Text.NoWrap }
                                TapHandler { onTapped: { selected = index; studio.seek(modelData.timeline_start) } }
                            }
                        }
                        Rectangle {
                            width: 2; height: parent.height; color: app.gold
                            x: track.width * studio.frame / Math.max(1, studio.frames)
                        }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Copy { text: qsTr("Audio"); Layout.preferredWidth: 92 }
                    Rectangle {
                        Layout.fillWidth: true; Layout.preferredHeight: 22
                        color: studio.hasAudio ? "#21484b" : app.canvas; radius: 4
                        Copy { anchors.centerIn: parent; text: studio.hasAudio ? qsTr("Project mix") : qsTr("No audio"); color: app.soft; font.pixelSize: 12 }
                    }
                }
                Item { Layout.fillHeight: true }
            }
        }
    }
}
