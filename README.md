# Wisp

Wisp is a Windows tray app that removes metadata from Word documents. It processes DOCX files locally and works without Microsoft Word.

## Clean a document

Run `Wisp.exe` and press **Ctrl+Alt+M**. Drop a DOCX onto the capsule or click it to browse. Open **Report** to see what Wisp removed and what still needs review.

Choose **Save a copy** to keep the original. Wisp suggests a name such as `Project brief - Wisp.docx` and asks for a different name if the file already exists.

To overwrite the file, close it in Word, choose **Replace original**, then click **Replace**. Wisp keeps no backup. Pressing Enter or Esc at the confirmation cancels the replacement.

Press **Esc** to hide the capsule. Right-click the tray icon to change the shortcut or quit.

## What Wisp removes

Wisp clears three sets of document properties.

| Part | Examples |
| --- | --- |
| `docProps/core.xml` | Author, last editor, title, creation and modification dates |
| `docProps/app.xml` | Company, manager, template, editing time |
| `docProps/custom.xml` | Custom names and values |

Wisp rebuilds the archive, resets ZIP timestamps and discards ZIP comments and extra fields. It verifies that every other unpacked part matches the original byte for byte. Before replacing a file, Wisp checks the temporary copy on disk and makes sure the original has not changed since it was opened.

**Comments and tracked changes can still identify people.** Wisp flags them in the report and leaves them intact. Check the text, headers, images and attachments before sharing. Saving the file in Word again can add author information back.

## Supported files

Use an unencrypted DOCX with UTF-8 XML. For an older `.doc` file, choose **Save As** in Word and select **Word Document (*.docx)**. Wisp rejects detected macros and digital signatures.

Files are limited to 64 MiB on disk, 192 MiB unpacked and 4,096 archive entries. Each XML part can contain up to 32 MiB and 800,000 nodes.

## Build on Windows

Use stable Rust on Windows 10 or 11 x64. The MSVC toolchain needs the Visual Studio C++ Build Tools and Windows SDK. For GNU, put MinGW-w64 binutils (`as`, `dlltool` and `windres`) on `PATH`.

```powershell
cargo build --release --locked
cargo test --locked
```

The executable is `target\release\Wisp.exe`. Tests create their own documents. To run the two additional tests that write sample files and render the interface, use an empty directory.

```powershell
$env:WISP_TEST_DIR = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked -- --include-ignored
```
