# dms-capture

Screenshots from the bar of [DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell), built on `dms screenshot`.

<p align="center"><img src="docs/popout.png" width="400" alt="Capture panel with region, window, screen, all screens, fixed size and scrolling, a delay timer and recent captures"></p>

## Features

- **Six ways to capture:** region, focused window, whole screen, all screens, **fixed size** and **scrolling** (a stitched tall image).
- **Fixed size:** pick 1280×720, 1920×1080, 2560×1440 or 800×600, then click once. The rectangle is centred on your click and kept on the screen.
- **Delay timer:** none, 3, 5 or 10 seconds, for menus and hover states.
- **Pointer** on or off, PNG or JPEG with a quality setting, a folder of your choice, and copy to clipboard.
- **Recent captures** as thumbnails. Click opens, right click moves to trash.
- **A notification** with Open and Open Folder actions after every capture.
- **Bindable from a key.** The helper works on its own: `dms-capture shot region`, `dms-capture shot size --size 1920x1080 --delay 3`.

## Install

```sh
git clone https://github.com/Matnazar-Matnazarov/dms-capture ~/.config/dms/plugins/dmsCapture
~/.config/dms/plugins/dmsCapture/install.sh      # builds the Rust helper into ~/.local/bin
dms ipc call plugin-scan scan && dms ipc call plugins enable dmsCapture
```

Add **Capture** to a bar in **Settings → Widgets**. Needs `cargo` to build, and `slurp`, `grim` and `wl-clipboard` for fixed-size captures.

## Helper

```
dms-capture shot [region|full|window|all|output|last|scroll|size] [--size WxH] [--output NAME]
                 [--delay S] [--cursor] [--format png|jpg] [--quality N] [--dir D]
                 [--no-clipboard] [--no-file] [--no-notify]
dms-capture list [--dir D] [--limit N]
```

Every command prints one line of JSON. The helper has no dependencies and no daemon (390 KB).

```sh
cd helper && cargo test    # 8 tests
```

MIT © Matnazar Matnazarov
