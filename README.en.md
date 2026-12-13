<div align="center">
  <img src="design/app-icon/yothertray-mark.svg" width="96" alt="yOtherTray">
  <h1>yOtherTray</h1>
  <p><strong>A Windows 11 other system tray icon manager built with GPUI</strong></p>
  <p><a href="./README.md">简体中文</a> · English</p>
  <p>
    <img alt="Version" src="https://img.shields.io/badge/version-0.1.0-blue?style=flat-square">
    <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2011%20x64-0078D4?style=flat-square">
    <img alt="License" src="https://img.shields.io/badge/license-MIT-green?style=flat-square">
  </p>
</div>

<p align="center">
  <img src="docs/screenshot.png" alt="yOtherTray">
</p>

## Highlights

- Full list of tray records with executable paths and stale markers.
- One switch per row: show the icon on the taskbar or keep it in the overflow menu.
- Bulk actions: show all, hide all, and clean up records whose executable no longer exists.
- Supports searching by name or path.
- Row menu: open the file location, or delete the record.

## Download

Download `yOtherTray.exe` from [Releases](../../releases/latest) and double-click to run.

## Command line

```sh
yOtherTray.exe --dump    # list all entries with name, visibility, state, and path
yOtherTray.exe --names   # show candidate name sources for each entry
yOtherTray.exe --help
```

## Supported Platforms

| OS | Support |
| :--- | :--- |
| **Windows** | Windows 11, x64 |

## Build from source

Requires Rust stable with the MSVC toolchain and the Windows SDK.

```sh
cargo build --release
cargo test
```

## Project structure

```text
src/main.rs    entry point, window setup, command line
src/view.rs    tray list UI
src/data.rs    registry reads/writes and display-name resolution
src/i18n.rs    Simplified Chinese and English strings
src/theme.rs   Windows accent color theme
assets/        executable icon
design/        icon sources
docs/          README screenshot
```

## License

[MIT](LICENSE)
