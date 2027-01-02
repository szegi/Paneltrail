Paneltrail is a fast comic reader for Windows, Linux and macOS with guided reading, translation and a library. It is based on [Komaz](https://github.com/foxdie987/komaz) by foxdie987 and is an independent project.

### Download
- **Windows 10 and 11 (64-bit)**: download `windows-x64.zip`, extract all of it to a folder where you may write, and run `paneltrail.exe`. It is not signed, so Windows may warn at the first start.
- **Linux (64-bit, about as new as Ubuntu 24.04)**: extract `linux-x64.tar.gz` and run `./paneltrail`.
- **Macs with Apple silicon (macOS 14 or newer)**: move `Paneltrail.app` from `macos-arm64.zip` to your Applications. At the first start macOS blocks it, because it is not signed by Apple: choose "Open Anyway" in System Settings under Privacy & Security. If `macos-arm64.zip` is not in the list below, GitHub had no Mac free to build it, and the last version that has it is the newest one for Macs.

To update, extract the new files over the old ones. Your settings, library and reading stay.

### New in 0.18.2
- **Nothing is lost between two windows**: pins, cut-outs, collected panels, translations, the history and your own details of comics are brought together when Paneltrail is open twice. A damaged file is kept as a copy.
- **One thing at a time over the page**: the slider and the arrows no longer come up over settings, other windows, open menus or the introduction. `Esc` closes only the topmost window, and while Paneltrail asks about unsaved work no page is turned.
- **Guided view**: it goes on at the panel you left, also from two pages and from the scroll view.
- **Fixed**: letters typed into a field, as under *About this comic*, no longer start commands.
- **Fixed**: in a narrow window the buttons of the toolbar no longer overlap, the page number stands in the corner, and `Ctrl + G` shows its field.
- **Fixed**: a comic marked as unread by mistake gets its place back with *Undo*.
- **Fixed**: the stats count everything that was read, and collected panels stay in place when borders are cut off.
- **Reading online and on other devices**: sources and devices have limits, so that a faulty one cannot hold up the program. A chapter goes on in the file it is saved in, and a broken download is tried again.
- **In Polish**: texts that were still English, such as what is wrong with a comic that cannot be opened.

### New in 0.18.1
- **The scrollbar has its own place** in the settings and in every other list. It no longer lies over the fields.
- **Settings**: there is room above the search field.
- **Models**: the model for object extraction stands in the same list as the others, under *Which model does what*, and is downloaded there.
- **Fixed**: in dark mode the name of the window was hard to see right after the start on Windows, because the title bar stayed light.
- **Fixed**: the text above the panels in the panel reel window was cut off, and *Take all* was out of sight.
- **Fixed**: the last of the layout pictures under *Look* was cut off.
- The README has a new order, with the download at the top and more behind a click. All its recordings are new, in dark mode and from this version.

### New in 0.18.0
- **A tab for every feature with a model** in the settings: Panels, Balloons, Translation, Voice and X-ray, each with its model at the top. They replace *Translation and voice* and *Advanced*.
- **Balloons** are set apart: who reads their text counts for translation and for reading aloud. Enlarging balloons is there too.
- **Translation** asks one question, with one list of the translators that belong to the answer. Every reader and translator is still there.
- **Models**: which model does what and what is still to be downloaded, with a click to where each is chosen. The list of downloaded models below is easier to read.
- **Fixed**: the translate menu and the settings name the free service the text really goes to, not always Google.

### New in 0.17.0
- **The library as a list of files**, under *View*: name, folder, how far you read, type, size and date. A click on a heading sorts by it, and the large cover shows when the pointer rests on a file.
- **View, More and Translate** are menus with drawings, like *Tools*. The one beside *Translate* has the ways to translate, the languages and the downloads, so Settings are seldom needed.
- **`Esc`** goes back to the library once nothing is open over the page. Settings under Reading can turn that off.
- **Shorter settings**: short names, with the explanation behind a "?" at the end of the row.
- **Models** are chosen from one kind of list everywhere, which says how good, fast and large each one is.
- **Sorting from Z to A** in the library.
- **Fixed**: the page slider no longer opens over the *Look* sheet, and the comics read lately are legible on the start screen in light colors.

### New in 0.16.0
- **Look** replaces the *View* menu: a sheet beside the page with a picture for every look, made from your own page. Rest the pointer on one and the page tries it, click to keep it. All six looks of the spoiler cover are there too.
- **Strength on the picture**: drag across a picture to set how strong the effect is. A line on the page compares it without and with the effects while the sheet is open.
- **My styles**: a whole set with one click, such as *Evening* or *Old issue*. Change one, save it as your own, and use it in one comic, in a series or everywhere.
- **New looks**: warm light by itself, vivid colors, and black and white.
- **Find** (`/`): write what you need in your own words, such as "too small" or "eyes hurt".
- **Tools** replaces *More*, with a drawing of what each tool makes.
- **Nothing lies over the page while you read**: the badges are gone. The number on **Look** says how many effects are on.
- **`Enter`** goes to full screen and `Esc` leaves it.
- **Right click**: `Shift` + right click always opens the menu of the page, also when a right click goes back one panel. Settings can choose another key, or none.
- **Models** for translation show notes on their quality and speed.
- **Fixed**: *Fit to width* works in the Scroll view too.

### New in 0.15.0
- **Translation is one question**: *How to translate?* On this computer, free on the internet, or with your own key, with one button for all that has to be downloaded. The lists of readers and translators are under *Details*.
- **Recently read** in the Open menu shows covers, names and pages. A comic can be taken off the list, and that can be undone.
- **Reading on other devices** starts when you press *Share in the home network*, no longer when the window opens, and *Stop sharing* ends it.
- **Easier to see**: empty boxes in menus have an outline, keys stand at the edge, and the *Effects* menu is shorter.
- **Windows** stay below the toolbar and have a larger × to click.
- **Guided view**: the panel you are on is shown beside the page number in the toolbar.
- **Pinboard**: the buttons of a pin are on its picture. The view of all pages follows the light and dark theme.
- **Library**: *Stop showing this folder* says what it does. The files stay.

### New in 0.14.0
- **One message at a time**, in a corner of the page, with at most two buttons. *Undo* no longer hides behind messages that can wait.
- **Shortcuts have a window of their own** (`F1`): type what you look for, and change a key right there. It says which action had the key before.
- **Picture tools have a bar** in place of the toolbar, with a short instruction, *Help* and *Finish*. The buttons for collecting and cutting panels stay in sight when the toolbar is hidden.
- **Stats** start with this week's pages, finished issues and days in a row. The rest is folded below. Bedtime and the weekly goal are now in Settings under Reading.
- **Library**: covers fill the row, progress is written under the name, and a tile at the end adds a folder.
- **The menu of a page** is shorter and in groups, and *Make a card* takes the panel you clicked.
- **X-ray** can be cancelled, and says why an answer may take long.
- **In Polish**: the introduction, the right forms of words after numbers, and "s." for the page in captions of pictures.
- **Fixed**: the page slider no longer opens over Settings, and typing in the Shortcuts window no longer starts other commands after a key was changed.

### New in 0.13.0
- **One toolbar row** that stays the same: Library, Open, Panel by panel, Translate, Pin, **View** and **More**. The tools for pictures, stats and settings are under **More**.
- **What is on shows as badges** over the page, each turned off with its ×. They go away while you read.
- **The library is the first screen**, with *Continue reading* and filters for unread, started and finished comics. Names are shown without the notes of scanners, in captions too. Settings under General can still open the last comic or an empty window.
- **Settings in seven tabs**: General, Reading, Picture, Panels, Translation and voice, Library, Advanced.
- **Cut-outs, cards, clips, reels and pins** share one layout: options on the right, one main button at the bottom.
- **Easier to read**: better contrast in the light, dark and high-contrast themes, and larger buttons.
- **Changed**: a right click in the guided view opens the menu of the page. Settings can make it go back one panel at once, as before. The bedtime reminder and the weekly goal are off until you turn them on.

### New in 0.12.0
- **Polish interface**: choose Polish in Settings under Look. English is the usual language.
- **Night mode, high contrast** and *Just the page* (`O`), which turns all effects and tools off at once.
- **Your own shortcuts**: change the keys in Settings under Reading. The tools for pictures can be used from the keyboard with `Tab` and `Enter`.
- **Cut-outs** can be turned, layered, outlined like a sticker, and cleaned with a brush, with undo and redo. They are still there after a restart.
- **Cards** also come in 4:5 and can carry text of your own. Cards, clips and reels share the look of the line that names the comic.
- **Pins**: `Shift + I` pins the panel under the pointer. Pins can be put in another order and saved one by one or together as a poster.
- **Settings search** forgives typos and missing accents.
- **Child lock**: a code turns off online reading, the X-ray view and downloads.
- **Your own details of a comic** (title, issue, publisher, year) for the captions, under *About this comic*. The library shows which issues of a series are missing.
- **Nothing is lost by a slip**: unsaved cards, clips and reels are asked about before they close, and cleared history and reset settings can be undone.
- **Fixed**: letters at the edge of a balloon stay whole on cards, emoji on cards, comics moved to another folder keep their place in the history, and the buttons over the cut-outs fit the window.

### New in 0.11.0
- **Cut panels by hand**: when panels that touch were taken for one, *Cut panels...* in the **Tools** menu, the panel map or the guided view cuts them apart with a click. The cuts are kept and count everywhere, also when you read on a phone.
- **Collected panels are kept** when you close Paneltrail. Panels moved or removed in their window change on the pages too, and *Put back* undoes *Clear*.
- **Square cards** (1:1), and a **panel reel that ends where you choose**.
- **Goes on by itself**: one more press of a key on the last page opens the next comic, also in the guided view. Every series keeps its layout and reading direction.
- **The window** keeps its size and can start in full screen. The page can be dimmed in the Effects menu, and the page number can stay on screen.
- **Pinboard**: pin or copy a panel from the page menu, search the pins of all comics and sort them by the newest.
- **Library**: a stack offers the comic to go on with and shows how many are finished, *Mark this and all before as read*, the next issue after a finished one in the top row, and more details under *About this comic*.
- **Reading on other devices**: pages read there count in the stats, the next issue waits at the top, and turning the phone keeps the place.
- **Fixed**: zooming with `+` and `-` keeps what is in the middle of the window, `G` twice returns to the same panel, riffling with the mouse no longer stops after a moment, the cards of the page fan can be clicked, and a turned page is saved and copied as turned.

### New in 0.10.0
- **More in the menus**: right-click a page to copy it, fit it to the width, switch to full screen, go to the next or previous comic, show the file or read about the comic. The pages in the bird's-eye view, the folders and stacks in the library, and the comics in the history have menus too.
- **New keys**: `Shift + N` opens the previous comic in the folder, `+`, `-` and `0` zoom the page, `Space` goes down a high page before it turns it, `F5` looks for new comics in the library, and `Enter` on the start screen goes on with the last comic.
- **The color around the page** can be chosen in Settings, under Look.
- **Library**: a folder dropped on the window is added to it, a folder that is away has a *Try again* button, and *Read from the first page* starts a begun comic again. A finished comic opens at its first page.
- **Panel reel and Collect** are in the **Tools** menu.
- **Narrow windows**: the toolbar, the library, the reading stats and About now fit them.
- **Fixed**: *Reset Defaults* asks first and keeps the folders of the library and the API keys, a dropped file that cannot be opened is told about, zooming out no longer leaves the page off screen, `Esc` closes only the topmost window, and files saved without an ending get one.

### New in 0.9.0
- **Two pages side by side**: the cover and pages that are a spread by themselves stand alone, so the right pages meet. `Y` moves the pairs by one page.
- **Reading a large page**: `Q` fits it to the width of the window, the next page keeps the zoom, `Up` and `Down` scroll, and a plain drag moves it. A page that fits the window is moved with `Ctrl` + drag.
- **Go to a page** with `Ctrl + G` or a click on the page counter, and **right-click a page** to pin it, make a card, save it as a picture or turn it.
- **The menu of a cover** in the library can also mark a comic as read, show its file in the folder and tell what the comic says about itself.
- **The next comic** (`N`) follows the numbers of the issues, so 2 comes before 10, goes on past a comic that cannot be opened, and is offered on the start screen after a finished one.
- **Your place is kept** in the last 50,000 comics instead of 200, and inside the long pages of a webtoon too.
- **First steps**: a short introduction for new readers, one offer in the guided view of a model that finds panels better, a toolbar that fits in one row, with the tools for pictures in a **Tools** menu, and an explanation in the X-ray view when no vision model is set up.
- **Fixed**: keys pressed quickly one after another count in the order they were pressed.

### New in 0.8.1
- **Sharper PDF pages**: a page is drawn again, sharper, when you zoom in or a panel fills the window. Pages that are only scans get no sharper than the scan.
- **Contents** opens at the chapter you are reading and marks it.
- **Smoother and faster**: the library no longer stops for a moment after it opens, a page in the guided view is decoded once instead of two or three times, which takes about half the time, and most solid RAR comics (CBR) open much faster, because their pages are listed without unpacking them.
- **Fixed**: keys pressed with `Alt`, such as `Alt + Space`, no longer turn the page, the window title no longer names the comic open before when the next one cannot be opened, and no arrows show at the sides while the page slider is dragged.

### New in 0.8.0
- **Collecting panels from several comics**: the panels stay collected when you open another comic. The window lists the comics, so you can leave one out or use only one, and the citation names all of them. *Go to* beside a panel or a cut-out opens the page it is from.
- **The pinboard shows all comics**: *All comics* lists the pins of every comic, except those read incognito, and a click opens the comic at that place.
- **Mark as unread**: right-click a cover, a folder or a stack in the library to forget that its comics were read. They start at their first page again and leave the history; the reading stats stay.
- **Faster PDF files and slow drives**: PDF pages and covers are made about 40% faster on Windows, and comics on a slow or missing drive open without holding up the window.
- **Safer with USB drives**: pages of uncompressed CBZ files are no longer mapped into memory, so unplugging a drive while you read should not end the program any more.
- **Fixed**: a comic marked only as a webtoon opens in Scroll, a cut-out no longer shows up on the same page of another comic, and the pinboard works in a very narrow window.

### New in 0.7.1
- **Faster on large libraries**: after a scan the size of every comic is no longer asked for a second time, which kept a hard disk with tens of thousands of comics busy for minutes, and RAR comics whose pages are slow to find are read in one go.
- **Safer settings**: one setting that cannot be read, as after going back to an older version, no longer costs all the others and the reading history. Two windows keep each other's settings, the last comic is remembered while its drive is not connected, and settings that cannot be saved are told over an open comic too.
- **Sturdier**: the work in the background goes on after an error in it, covers and pictures of pins are written in one piece, and a damaged or hand-edited reading log, history or settings file no longer brings the program down or makes it count wrongly.
- **Reading on other devices**: a damaged or hand-edited access file can no longer let a device in without the code; devices it lists with keys that Paneltrail did not make have to pair again.

### New in 0.7.0
- **Reading on other devices** (`Ctrl + D`, or *Other devices...* in the library): a TV, tablet, phone or e-reader at home reads your comics in its browser, panel by panel or as whole pages, with nothing to install on it. It works in your home network only, while its window is open. It has been tried in browsers on a computer, but not yet on a real TV or e-reader, so please [report](https://github.com/szegi/Paneltrail/issues) what does not work on yours.
- **Collecting panels** (`A`, or *Collect* in the toolbar): click panels on as many pages as you like and save them as one picture, on a page with frames, as separate pictures, or as a clip as before.
- **Page curl with the mouse**: take a page at its corner and drag it over. Let go too early, and it falls back.
- **Faster**: covers in large libraries are made with less reading from the disk, CBZ/ZIP comics open with fewer reads, neighbouring pages of RAR and solid 7z comics are unpacked together, pages are made ready for the models several times faster, and reels with the depth effect are filmed about three times faster. After quick page turning, the page on screen is analysed first.
- The README shows the new features in recordings, and every recording that shares a section with others now has a line above it that says what it shows.

### New in 0.6.0
- **Comic EPUB files** open like comic archives: the pages come in the order the book gives, with its series, number and reading direction, and its table of contents in the Contents menu. EPUB books of text and copy-protected ones are not supported, and Paneltrail says so.
- **Page curl**: turn it on in Settings → Reading, and a page curls over like paper when you turn it, with the next page appearing under it. It works both ways, in spreads and for right-to-left comics.
- **Incognito** (`Ctrl + N`, or the switch in the History menu): what you read stays out of the history, the library's row of begun comics, the progress on covers, the next start and the stats. The page is still remembered, so the comic opens where you stopped.
- **Fixed**: the clip preview plays at its real speed (it ran at about half), and scans of a printed comic whose pages differ a little in height no longer open in Scroll as if they were a webtoon.
- The README shows page curl, comic EPUB files, incognito, Scroll, clips, page cleanup and the hiding toolbar in new recordings.

### New in 0.5.1
- **Its own icon**: Paneltrail now has its own icon, in the program file on Windows, the window and taskbar, the Mac app, the Linux package and the Microsoft Store package.
- **Holographic foil**: Settings → Effects → *Holographic foil* adds a soft light that follows the mouse and glints with a rainbow sheen over the shapes in the panels, like a foil variant cover. It uses the depth map of the depth effect and is off until you turn it on.
- **Fixed**: the page label shown while riffling stays on one line.
- The README shows riffling, the panel reel and the interface options in new recordings.

### New in 0.5.0
- **Read aloud**: press `W`, then Ctrl+click a balloon to hear it, in its translation while one is shown. The voice of the system needs nothing; natural voices (Supertonic 3, Coqui VITS, MMS-TTS) are downloaded when you choose them.
- **Panel reel**: Effects → Make a panel reel films the pages from the current one on, with the camera going from panel to panel, as a 15 to 60 second MP4 or WebM video in 9:16 or 16:9.
- **Riffling**: hold `PageDown`/`PageUp`, `Shift` and an arrow, or the mouse button on a side of the page, and the pages run by ever faster. They slow down and stay a moment at chapters, bookmarks, pins and spreads, so you find a place by eye.
- **PDF files** open like comic archives (as in Komaz 0.3.0).
- **Reading online**: a queue under Downloads saves chapters one after another, with pause and retry, and **Test** checks whether a source still works.
- **Series** in the library are found more reliably, also when names are written differently.
- **Interface size** from 75% to 200% (`Ctrl` and `+`, `-`, `0`) and a **high-contrast interface**.
- **Keys**: `Ctrl+PageDown`/`PageUp` and `Ctrl+F` in Settings, the arrows, `PageUp`, `PageDown`, `Home`, `End` and `Enter` in the library.
- More small translation models: LFM2, SmolLM2 and Phi-4-mini.
- **Fixed**, as in Komaz 0.3.3: the arrows, `Home` and `End` no longer turn the page while a slider or a field has the keyboard, and numbers in a damaged settings file go back within their range.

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
