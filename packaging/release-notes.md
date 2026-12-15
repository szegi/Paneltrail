Paneltrail is a fast comic reader for Windows, Linux and macOS with guided reading, translation and a library. It is based on [Komaz](https://github.com/foxdie987/komaz) by foxdie987 and is an independent project.

### Download
- **Windows 10 and 11 (64-bit)**: download `windows-x64.zip`, extract all of it to a folder where you may write, and run `paneltrail.exe`. It is not signed, so Windows may warn at the first start.
- **Linux (64-bit, about as new as Ubuntu 24.04)**: extract `linux-x64.tar.gz` and run `./paneltrail`.
- **Macs with Apple silicon (macOS 14 or newer)**: move `Paneltrail.app` from `macos-arm64.zip` to your Applications. At the first start macOS blocks it, because it is not signed by Apple: choose "Open Anyway" in System Settings under Privacy & Security.

To update, extract the new files over the old ones. Your settings, library and reading stay.

### New in 0.4.0
- **Reading online** through Aidoku sources: search all sources at once, filters, covers, **Read** at once while the pages arrive, saving as CBZ with a ComicInfo.xml, **Follow** a series to see new chapters, and moving a series to another source. Paneltrail comes with no sources and no repositories: you add a source list you trust. See [Reading online](https://github.com/szegi/Paneltrail#reading-online-aidoku-sources).
- **Scroll view** for long-strip comics and webtoons, turned on by itself when a comic looks like one (`D` switches between 1 page, 2 pages and Scroll)
- **Arabic** comics can be read and translated offline
- **Offline by default**: translation starts with the offline reader and NLLB-200, so it works without an API key. A message that names a setting has a button that opens it.
- **Spoiler cover**: printed looks, a dissolve, a glow on the next panel, covers that fit the panel's shape, and a flashlight
- Pages already in the language you translate into are left as they are

### Good to know
- Models are downloaded only when you choose them, and checked with SHA-256. Settings lists them and can delete them. Some have their own terms, and two (including NLLB-200) are for non-commercial use only. See [Models](https://github.com/szegi/Paneltrail#models).
- Online translators receive the text or the picture of the page.
- Many online sources lead to sites that publish comics without the permission of those who made them, so choose with care.
