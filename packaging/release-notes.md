Paneltrail is a fast comic reader for Windows, Linux and macOS with guided reading, translation and a library. It is based on [Komaz](https://github.com/foxdie987/komaz) by foxdie987 and is an independent project.

### Download
- **Windows 10 and 11 (64-bit)**: download `windows-x64.zip`, extract all of it to a folder where you may write, and run `paneltrail.exe`. It is not signed, so Windows may warn at the first start.
- **Linux (64-bit, about as new as Ubuntu 24.04)**: extract `linux-x64.tar.gz` and run `./paneltrail`.
- **Macs with Apple silicon (macOS 14 or newer)**: move `Paneltrail.app` from `macos-arm64.zip` to your Applications. At the first start macOS blocks it, because it is not signed by Apple: choose "Open Anyway" in System Settings under Privacy & Security.

To update, extract the new files over the old ones. Your settings, library and reading stay.

### New in 0.4.3
- **Faster page loading** from CBZ/ZIP comics whose pages are compressed: several pages are now unpacked at the same time instead of one after the other.
- **CB7/7z comics packed page by page** (not solid) open at once and load any page directly, also very large ones. Solid 7z comics are read as before.
- Both follow Komaz 0.2.4.

### New in 0.4.2
- **Your files are safer**: a settings, keys, library or reading log file that cannot be read is now kept aside as a `.damaged` copy instead of being replaced by an empty one, and Paneltrail does not write over a file it could not read.
- **Fixed**: the right-to-left button now keeps your choice, as the key does, so the next comic does not switch it back.
- **Fixed**: opening another comic no longer carries over the scroll position within the page or the last Extract error.
- The toolbar buttons for Settings, About, Stats and the pinboard now do exactly what their keys do, and opening one window closes the others.
- Reading online names the real cause of a failed download, such as a broken picture or archive, instead of calling everything a network error.
- Behind the scenes, the largest source files are split into small parts and the reader's state is grouped by feature. Nothing else changes in how Paneltrail works.

### Good to know
- Models are downloaded only when you choose them, and checked with SHA-256. Settings lists them and can delete them. Some have their own terms, and two (including NLLB-200) are for non-commercial use only. See [Models](https://github.com/szegi/Paneltrail#models).
- Online translators receive the text or the picture of the page.
- Many online sources lead to sites that publish comics without the permission of those who made them, so choose with care.
