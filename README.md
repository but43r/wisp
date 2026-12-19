# Wisp

Remove metadata from Word and Excel files on Windows. Wisp runs in the system tray and works offline without Microsoft Office.

[Download Wisp for Windows x64](https://github.com/but43r/wisp/releases/latest)

Choose the installer for a Start menu shortcut and removal through Windows Settings. For a portable copy, download `Wisp.exe`. Quit Wisp from the tray before installing or updating.

## Use

1. Press **Ctrl+Alt+M** or click the tray icon.
2. Drop a file onto the capsule or click it to browse.
3. Open **Report** to review the results, then choose **Save a copy**.

**Replace original** asks for confirmation and keeps no backup. Enter and Esc cancel the replacement.

Drag the capsule to move it. Wisp remembers its position. Right-click the tray icon to change the shortcut, turn on **Start with Windows** or quit. Startup is off by default.

## What gets removed

| Format | Properties |
| --- | --- |
| DOCX, XLSX | Core, extended and custom properties in `docProps` |
| DOC, XLS | Summary and document summary streams, including custom properties, in Office 97-2003 files |

Wisp checks that the other unpacked parts or streams match the original byte for byte. It verifies the saved file before replacing the original.

**Check the contents before sharing.** Comments, tracked changes, hidden sheets and embedded files can still identify people. Checks are limited in DOC and XLS. Excel's binary workbook stream can retain a user name. Saving again in Office can restore metadata.

The file limit is 64 MiB. Wisp rejects detected encryption, macros and digital signatures.

## Build

Use stable Rust on Windows x64 with the Visual Studio C++ Build Tools and Windows SDK. The GNU toolchain also works with MinGW-w64 binutils on `PATH`.

```powershell
cargo build --release --locked
cargo test --locked
```

The app is built at `target\release\Wisp.exe`. To build both downloads in `dist`, install Inno Setup 7 and run the following command with `ISCC.exe` on `PATH`.

```powershell
.\installer\build.ps1
```
