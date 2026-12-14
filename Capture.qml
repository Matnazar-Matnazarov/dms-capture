import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services
import qs.Widgets
import qs.Modules.Plugins
import qs.DCommon.Widgets

// Screenshot widget. `dms-capture` (a small Rust helper) wraps `dms screenshot`
// and adds fixed-size captures and a delay timer; this file is only the UI.
PluginComponent {
    id: root

    readonly property string helper: pluginData.helperPath || (Quickshell.env("HOME") + "/.local/bin/dms-capture")
    readonly property string saveDir: pluginData.saveDir || ""
    readonly property string format: pluginData.format || "png"
    readonly property int quality: pluginData.quality ?? 90
    readonly property bool copyToClipboard: pluginData.clipboard ?? true

    // Choices made in the popout, remembered across restarts.
    property int delay: 0
    property bool cursor: false
    property int sizeIndex: 1
    readonly property var delays: [0, 3, 5, 10]
    readonly property var sizes: ["1280x720", "1920x1080", "2560x1440", "800x600"]

    property bool busy: false
    property string lastError: ""
    property var recent: []
    property bool popoutOpen: false

    readonly property var actions: [
        { mode: "region", icon: "screenshot_region", label: "Region" },
        { mode: "window", icon: "web_asset", label: "Window" },
        { mode: "full", icon: "desktop_windows", label: "Screen" },
        { mode: "all", icon: "background_grid_small", label: "All screens" },
        { mode: "size", icon: "crop_free", label: "Fixed size" },
        { mode: "scroll", icon: "swap_vert", label: "Scrolling" }
    ]

    // Popout choices survive a shell restart.
    function choose(key, value) {
        root[key] = value;
        if (pluginService) pluginService.savePluginState(pluginId, key, value);
    }
    function restoreChoices() {
        if (!pluginService) return;
        for (const key of ["delay", "sizeIndex", "cursor"]) {
            const v = pluginService.loadPluginState(pluginId, key, null);
            if (v !== null) root[key] = v;
        }
    }
    onPluginServiceChanged: restoreChoices()

    function capture(mode) {
        if (busy) return;
        const args = [helper, "shot", mode, "--format", format, "--quality", String(quality)];
        if (mode === "size") args.push("--size", sizes[sizeIndex]);
        if (delay > 0) args.push("--delay", String(delay));
        if (cursor) args.push("--cursor");
        if (saveDir) args.push("--dir", saveDir);
        if (!copyToClipboard) args.push("--no-clipboard");
        closePopout();                      // the region selector needs the screen to itself
        lastError = "";
        busy = true;
        shotProc.command = args;
        shotProc.running = true;
    }

    function refreshRecent() {
        const args = [helper, "list", "--limit", "8"];
        if (saveDir) args.push("--dir", saveDir);
        listProc.command = args;
        listProc.running = true;
    }

    function trash(path) {
        Quickshell.execDetached(["dms", "trash", "put", path]);
        recent = recent.filter(r => r.path !== path);
    }

    Process {
        id: shotProc
        stdout: StdioCollector {
            onStreamFinished: {
                let j = null;
                try { j = JSON.parse(text.trim().split("\n").pop()); } catch (e) {}
                if (j && j.status === "error") root.lastError = j.error;
            }
        }
        onExited: code => {
            root.busy = false;
            if (code !== 0 && !root.lastError) root.lastError = "Capture cancelled";
            root.refreshRecent();
        }
        // A missing program reports no exit, only that it is not running.
        property bool launched: false
        onStarted: launched = true
        onRunningChanged: {
            if (running) return;
            if (!launched) {
                root.busy = false;
                root.lastError = "dms-capture is not installed: run install.sh";
            }
            launched = false;
        }
    }

    Process {
        id: listProc
        stdout: StdioCollector {
            onStreamFinished: {
                try { root.recent = JSON.parse(text); } catch (e) { root.recent = []; }
            }
        }
    }

    Component.onCompleted: { restoreChoices(); refreshRecent(); }

    // ── Bar ──
    component PillContent: DIcon {
        name: root.busy ? "hourglass_top" : "screenshot_region"
        size: Theme.barIconSize(root.barThickness, -4)
        color: root.lastError ? Theme.warning : Theme.primary
    }
    horizontalBarPill: Component { PillContent {} }
    verticalBarPill: Component { PillContent {} }

    // ── Popout ──
    popoutWidth: 400
    popoutContent: Component {
        PopoutComponent {
            headerText: "Capture"
            detailsText: root.lastError || (root.delay > 0 ? "Starts after " + root.delay + " s" : "Saved and copied")
            showCloseButton: false
            onVisibleChanged: { root.popoutOpen = visible; if (visible) root.refreshRecent(); }

            Column {
                width: parent.width
                spacing: Theme.spacingM

                Grid {
                    width: parent.width
                    columns: 3
                    spacing: Theme.spacingS
                    Repeater {
                        model: root.actions
                        delegate: StyledRect {
                            id: tile
                            required property var modelData
                            width: (parent.width - Theme.spacingS * 2) / 3
                            height: 76
                            radius: Theme.cornerRadius
                            color: tileMouse.containsMouse ? Theme.primaryContainer : Theme.surfaceContainerHigh
                            Column {
                                anchors.centerIn: parent
                                spacing: 4
                                DIcon { anchors.horizontalCenter: parent.horizontalCenter; name: tile.modelData.icon; size: 26; color: Theme.primary }
                                StyledText {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    text: tile.modelData.mode === "size" ? root.sizes[root.sizeIndex].replace("x", "×") : tile.modelData.label
                                    font.pixelSize: Theme.fontSizeSmall
                                    color: Theme.surfaceText
                                }
                            }
                            MouseArea {
                                id: tileMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.capture(tile.modelData.mode)
                            }
                        }
                    }
                }

                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    StyledText { text: "Delay"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    DButtonGroup {
                        width: parent.width
                        checkEnabled: false
                        arrowKeysSelect: false
                        model: root.delays.map(d => d === 0 ? "None" : d + " s")
                        currentIndex: root.delays.indexOf(root.delay)
                        onSelectionChanged: (index, selected) => { if (selected) root.choose("delay", root.delays[index]); }
                    }
                }

                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    StyledText { text: "Fixed size"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    DButtonGroup {
                        width: parent.width
                        checkEnabled: false
                        arrowKeysSelect: false
                        model: root.sizes.map(s => s.replace("x", "×"))
                        currentIndex: root.sizeIndex
                        onSelectionChanged: (index, selected) => { if (selected) root.choose("sizeIndex", index); }
                    }
                }

                DToggle {
                    width: parent.width
                    text: "Include the mouse pointer"
                    checked: root.cursor
                    onToggled: checked => root.choose("cursor", checked)
                }

                Column {
                    width: parent.width
                    spacing: Theme.spacingXS
                    visible: root.recent.length > 0
                    StyledText { text: "Recent"; font.pixelSize: Theme.fontSizeSmall; font.weight: Font.Medium; color: Theme.surfaceVariantText }
                    Flow {
                        width: parent.width
                        spacing: Theme.spacingS
                        Repeater {
                            model: root.recent.slice(0, 8)
                            delegate: Item {
                                id: thumb
                                required property var modelData
                                width: (parent.width - Theme.spacingS * 3) / 4
                                height: width * 0.62
                                Rectangle {
                                    anchors.fill: parent
                                    radius: Theme.cornerRadiusS
                                    color: Theme.surfaceContainerHigh
                                    clip: true
                                    Image {
                                        anchors.fill: parent
                                        // A "#" or "?" in a folder name would otherwise cut the URL short.
                                        source: "file://" + thumb.modelData.path.split("/").map(encodeURIComponent).join("/")
                                        sourceSize.width: 240
                                        fillMode: Image.PreserveAspectCrop
                                        asynchronous: true
                                        cache: false
                                    }
                                    Rectangle { anchors.fill: parent; color: Theme.surfaceText; opacity: hover.containsMouse ? 0.12 : 0 }
                                }
                                MouseArea {
                                    id: hover
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: mouse => {
                                        if (mouse.button === Qt.RightButton) root.trash(thumb.modelData.path);
                                        else { Quickshell.execDetached(["xdg-open", thumb.modelData.path]); root.closePopout(); }
                                    }
                                }
                            }
                        }
                    }
                    StyledText { text: "Click opens, right click moves to trash"; font.pixelSize: Theme.fontSizeSmall; color: Theme.surfaceVariantText }
                }
            }
        }
    }
}
