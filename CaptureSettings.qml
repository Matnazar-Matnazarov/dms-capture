import QtQuick
import qs.Common
import qs.Modules.Plugins
import qs.Widgets

PluginSettings {
    id: root
    pluginId: "dmsCapture"

    StringSetting { settingKey: "saveDir"; label: "Save folder"; description: "Empty uses ~/Pictures/Screenshots"; placeholder: "~/Pictures/Screenshots"; defaultValue: "" }
    SelectionSetting {
        settingKey: "format"
        label: "Format"
        options: [
            { label: "PNG", value: "png" },
            { label: "JPEG", value: "jpg" }
        ]
        defaultValue: "png"
    }
    SliderSetting { settingKey: "quality"; label: "JPEG quality"; minimum: 40; maximum: 100; defaultValue: 90 }
    ToggleSetting { settingKey: "clipboard"; label: "Copy to clipboard"; defaultValue: true }
    StringSetting { settingKey: "helperPath"; label: "dms-capture path"; description: "Empty uses ~/.local/bin/dms-capture"; placeholder: "~/.local/bin/dms-capture"; defaultValue: "" }
}
