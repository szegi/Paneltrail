Paneltrail is a fast comic reader for Windows, Linux and macOS with guided reading, translation and a library. It is based on [Komaz](https://github.com/foxdie987/komaz) by foxdie987 and is an independent project.

### Download
- **Windows 10 and 11 (64-bit)**: download `windows-x64.zip`, extract all of it to a folder where you may write, and run `paneltrail.exe`. It is not signed, so Windows may warn at the first start.
- **Linux (64-bit, about as new as Ubuntu 24.04)**: extract `linux-x64.tar.gz` and run `./paneltrail`.
- **Macs with Apple silicon (macOS 14 or newer)**: move `Paneltrail.app` from `macos-arm64.zip` to your Applications. At the first start macOS blocks it, because it is not signed by Apple: choose "Open Anyway" in System Settings under Privacy & Security.

To update, extract the new files over the old ones. Your settings, library and reading stay.

### New in 0.4.1
- **Fixed**: after a click in Extract mode, opening another comic before the cutout was ready could leave an orange dot on the page and keep the window redrawing, or give the old comic's cutout the new comic's name.
- Behind the scenes, the reader's largest source file is split into small parts, one per feature, so later changes are safer and easier to review. Nothing changes in how Paneltrail works.

### Good to know
- Models are downloaded only when you choose them, and checked with SHA-256. Settings lists them and can delete them. Some have their own terms, and two (including NLLB-200) are for non-commercial use only. See [Models](https://github.com/szegi/Paneltrail#models).
- Online translators receive the text or the picture of the page.
- Many online sources lead to sites that publish comics without the permission of those who made them, so choose with care.
