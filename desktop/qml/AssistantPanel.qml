import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Dialog {
    id: panel
    required property var assistant
    required property var bridge
    signal chooseOutput()
    title: qsTr("Optional AI chat")
    width: Math.min(620, parent ? parent.width - 48 : 620)
    height: Math.min(660, parent ? parent.height - 42 : 660)
    modal: true
    anchors.centerIn: Overlay.overlay
    padding: 18
    footer: DialogButtonBox {
        Button { text: qsTr("Close"); onClicked: panel.close() }
    }
    onClosed: { includeSummary.checked = false; confirmation.close(); localReview.close(); localInput.clear(); bridge.stop(); key.clear() }

    Dialog {
        id: localReview
        objectName: "localReviewDialog"
        anchors.centerIn: Overlay.overlay
        width: Math.min(520, panel.width - 26)
        title: qsTr("Run this action locally?")
        modal: true
        footer: DialogButtonBox {
            Button { text: qsTr("Cancel"); onClicked: localReview.close() }
            Button {
                objectName: "runLocalAction"; text: qsTr("Run approved action")
                enabled: bridge.ready && !bridge.waiting && !!bridge.proposedAction
                onClicked: { bridge.executeReviewed(); localReview.close() }
            }
        }
        contentItem: ScrollView {
            implicitHeight: 160
            TextArea {
                readOnly: true; textFormat: TextEdit.PlainText; wrapMode: TextEdit.Wrap
                text: bridge.proposedAction
                Accessible.name: qsTr("Exact action to approve")
            }
        }
        onClosed: bridge.clearReview()
    }

    Dialog {
        id: confirmation
        property string targetUrl
        property string chosenModel
        property string chosenMessage
        property string chosenContext
        property bool chosenKey: false
        anchors.centerIn: Overlay.overlay
        width: Math.min(500, panel.width - 24)
        title: qsTr("Send to this endpoint?")
        modal: true
        footer: DialogButtonBox {
            Button { text: qsTr("Cancel"); onClicked: confirmation.close() }
            Button {
                text: qsTr("Send")
                onClicked: {
                    assistant.send(confirmation.targetUrl, confirmation.chosenModel, confirmation.chosenMessage,
                                   confirmation.chosenContext, confirmation.chosenKey)
                    includeSummary.checked = false
                    confirmation.close()
                }
            }
        }
        contentItem: ColumnLayout {
            Label { text: confirmation.targetUrl; Layout.fillWidth: true; wrapMode: Text.WrapAnywhere; textFormat: Text.PlainText }
            Label {
                Layout.fillWidth: true; wrapMode: Text.WordWrap
                text: confirmation.chosenContext ? qsTr("This sends your message and the timeline summary shown below.") : qsTr("This sends your message only. No timeline data is included.")
            }
            Label { visible: !!confirmation.chosenContext; text: confirmation.chosenContext; Layout.fillWidth: true; wrapMode: Text.WordWrap; textFormat: Text.PlainText }
        }
        onClosed: { chosenMessage = ""; chosenContext = "" }
    }

    contentItem: ScrollView {
        id: availableWidthHost
        clip: true
        contentWidth: availableWidth
        ColumnLayout {
            width: availableWidthHost.availableWidth
            spacing: 10
            TabBar {
                id: sections
                objectName: "chatSections"
                Layout.fillWidth: true
                TabButton { text: qsTr("Provider chat") }
                TabButton { text: qsTr("Local actions") }
            }
            ColumnLayout {
                visible: sections.currentIndex === 1
                Layout.fillWidth: true
                spacing: 9
                Label {
                    Layout.fillWidth: true; wrapMode: Text.WordWrap
                    text: qsTr("Edits stay in a private working copy. The original is not changed, files are not replaced, and nothing goes to the AI provider.")
                }
                RowLayout {
                    Button { objectName: "localAllowButton"; text: qsTr("Choose folder and allow…"); visible: !bridge.active; enabled: bridge.projectAvailable && !bridge.active; onClicked: panel.chooseOutput() }
                    Button { text: qsTr("Stop local session"); visible: bridge.active; enabled: bridge.active; onClicked: bridge.stop() }
                }
                Label { visible: !bridge.projectAvailable && !bridge.active; text: qsTr("Open a timeline to allow local actions."); Layout.fillWidth: true; wrapMode: Text.WordWrap }
                Label { visible: !!bridge.status; text: bridge.status; Layout.fillWidth: true; wrapMode: Text.WordWrap; textFormat: Text.PlainText; Accessible.role: Accessible.StaticText }
                Label {
                    visible: bridge.ready; Layout.fillWidth: true; wrapMode: Text.WordWrap
                    text: qsTr("Pick a shortcut or enter one JSON action. To use a proposal from the provider, paste it here yourself. Every action needs your approval.")
                }
                RowLayout {
                    visible: bridge.ready
                    Button { text: qsTr("Inspect project"); enabled: !bridge.waiting; onClicked: localInput.text = JSON.stringify({name:"project_inspect", arguments:{}}) }
                    Button { text: qsTr("Start render"); visible: bridge.mp4Available; enabled: !bridge.waiting; onClicked: localInput.text = JSON.stringify({name:"render_start", arguments:{}}) }
                    Button { text: qsTr("Check render"); visible: bridge.mp4Available; enabled: bridge.lastJob > 0 && !bridge.waiting; onClicked: localInput.text = JSON.stringify({name:"render_status", arguments:{job:bridge.lastJob}}) }
                }
                RowLayout {
                    visible: bridge.ready && bridge.mp4Available && bridge.lastJob > 0
                    Button { text: qsTr("Cancel render"); enabled: !bridge.waiting; onClicked: localInput.text = JSON.stringify({name:"render_cancel", arguments:{job:bridge.lastJob}}) }
                    Button { text: qsTr("Export verified MP4"); enabled: !bridge.waiting; onClicked: localInput.text = JSON.stringify({name:"export_mp4", arguments:{job:bridge.lastJob, name:"review.mp4"}}) }
                }
                TextArea {
                    id: localInput
                    objectName: "localActionInput"
                    visible: bridge.ready; Layout.fillWidth: true; Layout.preferredHeight: 84
                    placeholderText: qsTr("Local action (JSON)")
                    Accessible.name: placeholderText
                    textFormat: TextEdit.PlainText; wrapMode: TextEdit.Wrap
                    background: Rectangle { color: "#111c2a"; border.color: localInput.activeFocus ? "#82dcc8" : "#40536b"; radius: 3 }
                }
                Button {
                    objectName: "reviewLocalAction"; text: qsTr("Review local action…"); visible: bridge.ready
                    enabled: !bridge.waiting && localInput.length > 0 && localInput.length <= 8192
                    onClicked: { if (bridge.review(localInput.text)) localReview.open() }
                }
                ScrollView {
                    visible: !!bridge.response; Layout.fillWidth: true; Layout.preferredHeight: 140
                    TextArea {
                        readOnly: true; textFormat: TextEdit.PlainText; wrapMode: TextEdit.Wrap
                        text: bridge.response; Accessible.name: qsTr("Local action result")
                    }
                }
            }
            ColumnLayout {
                visible: sections.currentIndex === 0
                Layout.fillWidth: true
                spacing: 10
            Label {
                Layout.fillWidth: true; wrapMode: Text.WordWrap
                text: qsTr("Editing and export do not use AI. Chat only contacts the endpoint you choose when you confirm Send.")
            }
            Label { text: qsTr("OpenAI-compatible chat completions URL") }
            TextField {
                id: endpoint; Layout.fillWidth: true; maximumLength: 1024
                placeholderText: "http://127.0.0.1:11434/v1/chat/completions"
                Accessible.name: qsTr("Chat endpoint URL")
                enabled: !assistant.busy
            }
            TextField {
                id: model; Layout.fillWidth: true; maximumLength: 128
                placeholderText: qsTr("Model name")
                Accessible.name: placeholderText
                enabled: !assistant.busy
            }
            RowLayout {
                Layout.fillWidth: true
                TextField {
                    id: key; Layout.fillWidth: true; maximumLength: 4096; echoMode: TextInput.Password
                    placeholderText: qsTr("API key (HTTPS only)")
                    Accessible.name: placeholderText
                    enabled: assistant.keychainAvailable && !assistant.busy
                    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                }
                Button { text: qsTr("Save key"); enabled: key.enabled && key.length > 0; onClicked: { assistant.storeKey(endpoint.text, key.text); key.clear() } }
                Button { text: qsTr("Remove key"); enabled: key.enabled && !!assistant.recipient(endpoint.text); onClicked: assistant.deleteKey(endpoint.text) }
            }
            CheckBox { id: useKey; text: qsTr("Use the stored key for this endpoint"); enabled: assistant.keychainAvailable && !assistant.busy; onCheckedChanged: key.clear() }
            Label { visible: !assistant.keychainAvailable; Layout.fillWidth: true; wrapMode: Text.WordWrap; text: qsTr("This build cannot save keys. A keyless endpoint can still be used.") }
            TextArea {
                id: message; Layout.fillWidth: true; Layout.preferredHeight: 96; wrapMode: TextEdit.Wrap
                placeholderText: qsTr("Your message")
                Accessible.name: placeholderText
                readOnly: assistant.busy
            }
            CheckBox { id: includeSummary; text: qsTr("Include this timeline summary for this message"); enabled: !!assistant.context && !assistant.busy }
            Label { visible: includeSummary.checked; text: assistant.context; Layout.fillWidth: true; wrapMode: Text.WordWrap; textFormat: Text.PlainText }
            RowLayout {
                Button {
                    text: qsTr("Review and send…")
                    enabled: !assistant.busy && !!assistant.recipient(endpoint.text) && model.text.trim().length > 0 && message.text.trim().length > 0 && message.length <= 8000
                    onClicked: {
                        confirmation.targetUrl = assistant.recipient(endpoint.text)
                        confirmation.chosenModel = model.text
                        confirmation.chosenMessage = message.text
                        confirmation.chosenContext = includeSummary.checked ? assistant.context : ""
                        confirmation.chosenKey = useKey.checked
                        confirmation.open()
                    }
                }
                Button { text: qsTr("Cancel request"); visible: assistant.requestActive; onClicked: assistant.cancel() }
            }
            Label { visible: !!assistant.status; text: assistant.status; Layout.fillWidth: true; wrapMode: Text.WordWrap; Accessible.role: Accessible.StaticText }
            TextArea {
                visible: !!assistant.answer
                Layout.fillWidth: true; Layout.preferredHeight: 120
                readOnly: true; textFormat: TextEdit.PlainText; wrapMode: TextEdit.Wrap
                text: assistant.answer; Accessible.name: qsTr("Provider response")
            }
            }
        }
    }
}
