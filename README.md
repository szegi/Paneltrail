<h1><img src="assets/paneltrail.png" alt="" width="40" height="40"> Paneltrail</h1>

A fast, native reader for comics and manga on Windows, Linux and macOS, built with Rust and [`egui`](https://github.com/emilk/egui). It opens `CBZ`, `CBR`, `CB7`, `ZIP` and `RAR` archives, `PDF` files and comic `EPUB` files, reads them page by page or panel by panel, translates them inside their own balloons, and turns panels into pictures and clips.

![Reading a page panel by panel](docs/media/guided.gif)

**[Download](#download)** · **[What it can do](#what-it-can-do)** · **[Shortcuts](#controls--shortcuts)** · **[Build it yourself](#building-from-source)** · **[Licence and models](#license)**

- **The page comes first.** The toolbar hides with `H`, every tool has a one-letter shortcut, and nothing lies over the page unless you ask for it.
- **It runs on your computer.** Nothing goes to the internet unless you download a model, read online, use an online translator, or ask the X-ray view about a picture.
- **Your files stay as they are.** Turned, cleaned, colored or translated pages are only shown that way.

> Paneltrail is based on [Komaz by foxdie987](https://github.com/foxdie987/komaz), version 0.2.0, with ideas from 0.2.2 to 0.3.5. The panel tools, translation, library, reading stats and most other features below were added here and are not part of the original. It is an independent project, so please report problems with it [here](https://github.com/szegi/Paneltrail/issues) and not to the author of Komaz.

## Download

Get the file for your system from the [latest release](https://github.com/szegi/Paneltrail/releases/latest):

- **Windows 10 and 11 (64-bit)**, `windows-x64.zip`: extract all of it to a folder where you may write, because Paneltrail keeps its settings there, and run `paneltrail.exe`. It is not signed, so Windows may ask once whether you trust it.
- **Linux (64-bit, about as new as Ubuntu 24.04)**, `linux-x64.tar.gz`: extract it and run `./paneltrail`. A very small system, such as Ubuntu in WSL, may first need `sudo apt install libgomp1 libxkbcommon-x11-0 zenity`. Settings stay in that folder, or go to `~/.local/share/paneltrail` if you may not write there.
- **Macs with Apple silicon (macOS 14 or newer)**, `macos-arm64.zip`: move `Paneltrail.app` to your Applications. It is not signed by Apple, so macOS blocks it at first: choose "Open Anyway" in System Settings under Privacy & Security. Settings are kept in `~/Library/Application Support/Paneltrail`. Use `Cmd` where this page says `Ctrl`.

Linux and macOS are new and have hardly been tried on real computers. Tilting a tablet for the depth effect works on Windows only, and on a Mac a comic cannot be opened with "Open With" yet. For Intel Macs, [build it from source](#building-from-source) without ONNX Runtime.

**Coming from Komaz?** Put `paneltrail.exe` in the same folder as `komaz.exe`. At its first start it copies your settings, reading history and stats, and it goes on using the `models` folder and the pins, covers and translations in `config`. The old program keeps working.

## What it can do

Each feature below has a short description, and nearly all have a recording. A line with ▸ opens to show more.

| Chapter | Features |
| :--- | :--- |
| **[Read](#read)** | [Pages and spreads](#pages-and-spreads) · [Guided view](#guided-view) · [Panel map](#panel-map) · [Spoiler cover](#spoiler-cover) · [Bubble pop](#bubble-pop) · [Scroll view for webtoons](#scroll-view-for-webtoons) |
| **[Change the look](#change-the-look)** | [The Look sheet](#the-look-sheet) · [Night mode](#night-mode) · [Color vision filters](#color-vision-filters) · [Page cleanup and coloring](#page-cleanup-and-coloring) · [Depth effect](#depth-effect) |
| **[Find your way](#find-your-way)** | [Library](#library) · [Opening files and history](#opening-files-and-history) · [Bird's-eye view](#birds-eye-view) · [Accordion page slider](#accordion-page-slider) · [Reading on other devices](#reading-on-other-devices) · [Reading online](#reading-online-aidoku-sources) |
| **[Translate and listen](#translate-and-listen)** | [Page translation](#page-translation) · [Reading aloud](#reading-aloud) |
| **[Work with the art](#work-with-the-art)** | [X-ray view](#x-ray-view) · [Object extraction](#object-extraction) · [Social-media cards](#social-media-cards) · [Collected panels and clips](#collected-panels-and-clips) · [Panel reel](#panel-reel) |
| **[Keep track](#keep-track)** | [Reading stats](#reading-stats) · [Pinboard](#pinboard) |
| **[Settings](#settings)** | [Search, interface, language, shortcuts, child lock](#settings) |

## Read

### Pages and spreads

One page or a two-page spread (`D`), from left to right or, for manga, from right to left (`M`). Click a side of the window, turn the wheel or press `Space` to go on.

![Two-page spread, turning pages with a click, and switching to right-to-left](docs/media/pages.gif)

- **Turn**: click the left or right side of the window. Settings can show arrow buttons at the edges instead.
- **Zoom**: `Ctrl + Mouse Wheel`, or `+` and `-`; `0` goes back. Drag a page that is larger than the window to move it. `Q` fits pages to the width.
- **Go to a page**: click the page counter, or press `Ctrl + G`, and type its number.
- **Back after a jump**: `Alt + Left`, as in a web browser.
- **Menu of the page**: a right click.
- **Find** (`/`) takes what you need in your own words.

<details>
<summary><b>The first start and the toolbar</b></summary>

The first comic you open shows a short introduction: where to click, and which keys matter most. Any click or key closes it for good.

![The introduction for new readers, closed with a click before the first pages are turned](docs/media/first-steps.gif)

The toolbar is one row that stays the same: Library, Open, Panel by panel, Translate, **Look**, Find, Pin and **Tools** (the picture tools, each with a drawing of what comes out of it, then stats, settings and shortcuts). The number on **Look** says how many effects are on. Nothing about them lies over the page.

**Find** (`/`) takes what you need in your own words, in English or Polish: "too small", "eyes hurt", "wrong way", "send to a friend". Enter does it at once, or opens the option in Settings.

`Enter` goes to full screen and `Esc` leaves it. If something is open over the page, such as a tool or a large balloon, `Esc` puts that away first. With nothing left to put away, `Esc` goes back to the library (**Settings → Reading** turns this off).

</details>

<details>
<summary><b>Pairs of pages</b></summary>

One page or a two-page spread (`D`), left to right or right to left for manga (`M`). In a spread the cover stands alone, and so does a page that is a spread by itself. `Y` moves the pairs by one page if the wrong pages meet; Settings can put the cover beside page 2.

![Two pages side by side after a cover that stands alone, and the pairs moved by one page with Y](docs/media/pairs.gif)

</details>

<details>
<summary><b>Zoom and fit to width</b></summary>

Zoom with `Ctrl + Mouse Wheel`, or `+` and `-`; `0` goes back. Drag a page that is larger than the window to move it; `Ctrl` + drag moves any page, and `Up` and `Down` scroll. `Space` goes down a page that is higher than the window before it turns it. The next page is zoomed in as much as this one, unless you turn that off in Settings. `Q` (or **Fit to width** under **Look**) fits pages to the width of the window, in the **Scroll** view too. The wheel turns pages; a zoomed-in page scrolls to its edge first. Moving and zooming slow down softly instead of stopping dead.

![Fitting a page to the width of the window with Q and reading on with Space](docs/media/fit-width.gif)

A middle click zooms in on that spot (200%), another one goes back to the whole page.

Scrolling stops at the edge of a zoomed-in page, however fast you scroll. Rest the wheel for a moment and scroll on to turn the page. Settings turns this off.

![Zooming in on a spot and back with the middle mouse button, then scrolling to the edge, where the page waits before it turns](docs/media/zoom.gif)

</details>

<details>
<summary><b>Going to a page and back</b></summary>

Click the page counter by the slider, or press `Ctrl + G`, and type the number of a page.

After a jump (slider, bird's-eye view, pinboard, chapters, `Home` or `End`), `Alt + Left` goes back to the page you came from and `Alt + Right` forth again, as in a web browser.

![Going to page 25 by typing its number, then back with Alt + Left](docs/media/go-to-page.gif)

</details>

<details>
<summary><b>Riffling: pages that run by under your thumb</b></summary>

**Riffling**: hold `PageDown` or `PageUp`, `Shift` and an arrow, or the mouse button on a side of the page, and the pages run by faster and faster, as under a thumb along the edge of a thick book. They slow down before a chapter, a bookmark, a pin or a spread and stay on it for a moment, with its name shown, so you find a place by eye instead of by its number. A short press turns one page. `Alt + Left` goes back to where you started. Settings can turn it off.

![Holding PageDown: the pages run by, wait at two pinned pages, and Alt + Left goes back to the start](docs/media/riffle.gif)

</details>

<details>
<summary><b>Page curl</b></summary>

**Page curl**: turn it on in Settings (*Reading*), and a page curls over like paper when you turn it, with the next page appearing under it. In a spread the back of the leaf carries the next page. You can also take a page with the mouse and drag it over: the curl follows the pointer, from the upper or the lower corner, and a page let go too early falls back. Zoomed in, a drag moves the page as usual. It works both ways and for right-to-left comics.

![Turning pages with page curl, one at a time and as a two-page spread](docs/media/page-curl.gif)

A page taken at its corner follows the pointer, and one let go too early falls back:

![Dragging a curling page over with the mouse, and a page let go too early falling back](docs/media/curl-drag.gif)

The page before is taken from the left side of a spread:

![Dragging a page of a spread back to the pages before it](docs/media/curl-drag-back.gif)

In a comic read from right to left, a page is taken on the left, alone and in a spread:

![Dragging pages over from the left in a comic read from right to left](docs/media/curl-drag-manga.gif)

</details>

<details>
<summary><b>The menu of a page</b></summary>

Right-click a page to pin it or the panel under the pointer, make a card of that panel, copy the panel or the page or save the page as a picture, rotate it by 90°, switch to full screen, hide the toolbar, go to another page or comic, show the file in its folder or read about the comic. The pages in the bird's-eye view have a menu too. In the guided view the menu can also go back one panel; Settings can make a right click do that at once; `Shift` + right click then still opens the menu. Settings (*Reading*) can take `Ctrl` or `Alt` instead of `Shift`, or no key at all, and then every right click opens the menu.

![Right-clicking a page to fit it to the width and to rotate it](docs/media/page-menu.gif)

</details>

<details>
<summary><b>Turning a page that was scanned on its side</b></summary>

`R` turns a page that was scanned on its side by 90°. The file stays as it is, and Paneltrail remembers the turn until you close it. A page copied or saved as a picture comes out the way you turned it. Translation and the tools for pictures need the page unturned, and the guided view shows a turned page whole.

![Turning a page scanned on its side with R, and the turn kept after going away and back](docs/media/rotate.gif)

</details>

<details>
<summary><b>More room for the page</b></summary>

**More room for the page**: Settings can hide the toolbar and the pointer after 2 seconds of rest. The toolbar slides back in when the pointer nears the upper edge.

![The toolbar slides away at rest and comes back when the pointer nears the top edge](docs/media/autohide.gif)

</details>

<details>
<summary><b>Tablets: a menu around the thumb</b></summary>

**Tablets**: hold a finger on the page for a half circle of buttons around your thumb: guided view, translation, spoiler cover, pin, library and toolbar. Slide onto one and let go, or let go and tap.

![Holding a finger on the page and sliding onto the spoiler cover button](docs/media/thumb.gif)

</details>

<details>
<summary><b>PDF files</b></summary>

**PDF files** open like comic archives: each page is drawn at about the sharpness of a good scan (2400 pixels high), and again, sharper, when you zoom in or a panel fills the window. Pages that are only scans get no sharper than the scan. Encrypted PDFs are not supported.

![Zooming in on a PDF page, whose lettering becomes sharp after a moment](docs/media/pdf-zoom.gif)

</details>

<details>
<summary><b>Comic EPUB files</b></summary>

**Comic EPUB files** open like comic archives too: their pages come in the order the book gives, with its series, number and reading direction, and its table of contents under **Look → Contents**. EPUB books of text and copy-protected ones are not supported, and Paneltrail says so instead of showing only their pictures.

![Opening chapters of a comic EPUB from its table of contents](docs/media/epub.gif)

</details>

<details>
<summary><b>How pages are drawn and loaded</b></summary>

Pages are scaled to exactly the size they are drawn at (Lanczos), so lines and lettering stay clean and a page takes only a few megabytes of graphics memory. After you zoom or change the window, the page is made again for the new size; the guided view and Bubble Pop use the full picture. Pages larger than the graphics card takes are made smaller instead of failing.

Up to three background threads decode pictures, the page on screen always first. Likely jump targets are kept ready in graphics memory (at most 640 MB): the first and last page, the page under the pointer in the slider or the bird's-eye view, and the first page of the next comic.

</details>

### Guided view

Press `G` to read panel by panel; the recording at the top of this page shows it. Paneltrail finds the panels, puts them in reading order and moves from one to the next while the rest of the page is dimmed. `Space`, an arrow or a click goes on, `Backspace` goes back. `G` shows the whole page, and `G` again returns to the panel you were at.

![The next panel waits as a grey picture in the margin, and an arrow points to a panel that is not beside or below](docs/media/ghost.gif)

- **Next-panel ghost**: the next panel waits as a faint grey picture in the empty margin. Settings has its strength and turns it off.
- **Arrow**: where the next panel is not the one beside or the first below, as in columns, a small arrow at the edge of the panel points to it.
- **Pacing**: straight from panel to panel, or with the whole page shown before its first panel and after its last one. With the overviews, small neighbouring panels are read together and tall ones in two halves.

### Panel map

Press `P` to see the page with every detected panel outlined and numbered. Click a panel to jump to it, and switch detectors right there to compare them.

![Jumping between panels with the panel map](docs/media/panels.gif)

There is a built-in detector that needs no download, and seven ML models that are downloaded on demand from Hugging Face and run with ONNX Runtime. Panels a model misses are filled in by the built-in detector. The guided view offers such a model once; nothing is downloaded unless you agree.

<details>
<summary><b>Split panels by hand</b></summary>

**Split panels by hand**: when panels that touch were taken for one, choose **Split panels** in the panel map, in **Tools**, or beside the panel count of the guided view. Click where one panel ends and the next begins; a right click turns the line. **Undo** takes back the last cut, and **As found** forgets the cuts on the page. The cuts are kept in `config/paneltrail_cuts.json` and count everywhere: in the guided view, for cards, collected panels and the panel reel, and when you read on a phone.

![Cutting the panels of a page that were taken for one apart with clicks, then reading them in the guided view](docs/media/cut-panels.gif)

</details>

<details>
<summary><b>The panel detectors</b></summary>

| Model | Size | Trained on | Speed (CPU, per page) |
|---|---|---|---|
| YOLO26n manga | 10 MB | Manga109 | ~0.16 s |
| Inkwell YOLOv8n | 12 MB | Western comics and manga | ~0.09 s |
| YOLOv13n bande dessinée | 10 MB | European comics | ~0.3 s |
| RF-DETR Medium | 121 MB | manga | ~0.36 s |
| RT-DETRv2 panels | 82 MB | comics (licence not stated) | ~0.5 s |
| YOLOv8m Manga109 frames | 104 MB | Manga109 (licence not stated) | ~0.3 s |
| RF-DETR-Seg 2XL comic layout | 146 MB | 30k manga, webtoon and Western pages (non-commercial) | ~3.8 s |

You can also use your own YOLO model: any `.onnx`/`.ort` export with class 0 = panel. The output layout and input size are read from the model.

</details>

### Spoiler cover

Press `V` to keep the whole page in view, but with the panels you have not read yet blurred (or darkened). `Space`, a click, the wheel or an arrow uncovers the next one. It works with spreads, the guided view and the panel map. The panels you uncovered stay clear when you open the comic again. The bird's-eye view is not covered, and neither is Scroll.

![Uncovering a page panel by panel](docs/media/cover.gif)

<details>
<summary><b>Scratch to reveal</b></summary>

With "Scratch to reveal" in Settings you rub the blur away bit by bit instead, by dragging with the mouse, a pen or a finger. A panel opens fully once about half of it is clear. A click still uncovers the next panel, and `Ctrl` + drag moves the page. Scratching is not available in the guided view.

![Rubbing the blur off two panels](docs/media/scratch.gif)

</details>

### Bubble pop

Press `U`, then rest the pointer on a speech balloon: only the balloon comes forward enlarged, cut out along its outline, while the art stays as it is. Settings has the size, and can make it wait for a click. It needs a small balloon finder model (44 MB), which is downloaded once.

![Speech balloons come forward under the pointer](docs/media/bubble.gif)

<details>
<summary><b>From balloon to balloon with Tab</b></summary>

`Tab` and `Shift + Tab` go from balloon to balloon in reading order, panel by panel, and on to the next page after the last one. In the guided view they go through the balloons of a panel, then to the next panel.

![Going from balloon to balloon with Tab](docs/media/balloons.gif)

</details>

### Scroll view for webtoons

Webtoons come as many slices of one long strip. `D` (or **Look**) switches between one page, two pages side by side, and **Scroll**, where the pages are joined into one strip, at most 800 points wide (zoom to change it). The wheel and dragging scroll smoothly through the whole chapter, and the keys for the next and previous page move by most of a window. Scroll turns on by itself for a comic whose pages are tall slices of different heights, or that is marked `<Format>Webtoon</Format>` in its ComicInfo.xml, as chapters saved from webtoon sources are, and only for that series. Paneltrail remembers the place inside a long page too, not only its number.

![Switching from one page to two and to Scroll, then scrolling over a page boundary](docs/media/scroll.gif)

## Change the look

### The Look sheet

**Look** opens a sheet beside the page with a picture for every look. The left half of a picture is a piece of your page as it is, the right half shows it with the look on: night mode, warm light, high contrast, low saturation, vivid colors, black and white, the filters for color vision, clean-up of poor scans, translation and more. Rest the pointer on one and the page itself tries it (night mode, the color filters, the spoiler cover in each of its six looks and a translation that is ready); a click keeps it. What belongs to a look, such as scratching the cover off or the size of a balloon, appears under its row while it is on. The top of the sheet lists what is on, each with a × to turn it off. Below are the reading direction, the zoom, the color around the page, the panel map and all pages. `Esc` closes the sheet.

![Dragging across pictures to set low saturation and night mode, then moving the line that compares the page without and with them](docs/media/look-strength.gif)

- **Drag across a picture** in that sheet to set how strong its look is; the left edge turns it off. A picture that is on shows its strength as a bar and in percent, and the arrow keys change it by 5%.
- **Before and after**: while something is on and the sheet is open, a line lies over the page, with the page as printed on its left. Drag it to compare. It goes away with the sheet. Cropping and straightening move the page itself, so the line does not show those.
- **What is on**: the number on **Look** counts it, and the top of its sheet lists it. Click a × to turn one effect off.
- **Just the page** (`O`, or **Turn all off** at the top of **Look**) turns all effects and tools off at once. How each one is set up stays for the next time.

<details>
<summary><b>Turning everything on and off</b></summary>

Three effects are turned on with keys, and all of them off at once:

![Turning three effects on with keys, and all of them off at once](docs/media/effects.gif)

</details>

<details>
<summary><b>My styles: a whole set with one click</b></summary>

**My styles**, on the same sheet, puts on a whole set with one click, such as *Evening* (night mode and warm light) or *Old issue*. Change it and save it as your own style. A look can be kept for this comic, for its series, or used everywhere. A style holds light, colors, clean-up of scans, the spoiler cover, depth, foil and paper pages, but not the layout, the translation or the voice.

![Putting on the styles Evening and Old issue, and where a style is used](docs/media/styles.gif)

</details>

### Night mode

**Night mode**, under **Settings → Picture** and in **Look**, makes the page darker and warmer and the menus dark. How dark (up to 80%) and how warm can be set one by one. The bird's-eye view is dimmed too. Turned off, it gives the menus back the theme you had chosen.

![Turning on the night mode and reading on](docs/media/night.gif)

<details>
<summary><b>The color around the page</b></summary>

Under **Settings → Picture**, **Around the page**, choose the color beside the page: dark gray, black, gray, paper, white, or any other.

![Choosing the color around the page in Settings](docs/media/page-color.gif)

</details>

### Color vision filters

Press `C` to go through them: daltonization for protanopia, deuteranopia and tritanopia, which moves colors apart that a color-blind reader would confuse, plus high contrast, low saturation, vivid colors, and black and white. They run on the graphics card. Drag across a filter's picture under **Look** to set its strength; Settings has it too.

![Going through the color filters](docs/media/filters.gif)

### Page cleanup and coloring

These are off at first and are under **Settings → Picture**. The comic files are never changed.

![Cutting off white borders, straightening a crooked scan and removing noise](docs/media/cleanup.gif)

- **Cut off white borders** of scans. Page numbers and dark borders stay.
- **Straighten crooked scans**, up to 3 degrees.
- **Remove noise**: grain and JPEG compression, but not the lines.
- **Sharpen small pages** (shorter side below 1100 pixels) with Real-ESRGAN, a 2.4 MB download.
- **Color black-and-white pages** with Manga Colorization v2, a 62 MB download. It guesses, so the same coat can be blue on one page and red on the next.

The page is shown as it is first and replaced when it is ready. On Windows the models run on the graphics card: 0.5 to 2 seconds per page with an RTX 2070. Elsewhere they run on the processor, where coloring a page takes a few seconds and enlarging one about half a minute. Finished pages are kept in `config/retouched/`, at most 1 GB.

### Depth effect

Press `Z` and characters shift a little against the background as you move the mouse, or tilt a tablet that has an accelerometer. Depth Anything V2 Small (27 MB download) works out what is near in every panel, in one to two seconds per page on the CPU.

![Characters shift against the background](docs/media/depth.gif)

<details>
<summary><b>Holographic foil</b></summary>

Turn on **Holographic foil** under **Look** and the same depth becomes a relief: a soft light follows the mouse and glints over the shapes with a rainbow sheen, like the foil of a variant cover. The graphics card works out the surface from the depth map, so it costs next to nothing. The foil works with the depth effect or alone.

![The holographic foil: a rainbow shine follows the pointer over the shapes of a page](docs/media/foil.gif)

</details>

## Find your way

### Library

Press `L` and choose one or more folders: the covers of all comics in them, and in the folders inside them, appear on one sheet. **Add folder** after the last cover adds more, and **Settings → Library** also takes some out. A drive that is not connected does not hide the rest. Type to filter by name or folder, list only unread, started or finished comics, sort by name (A–Z or Z–A), newest or last read, and change the size of the covers. A line on a cover shows how far you read. A click opens the comic where you stopped. The row at the top has the comics you have begun, and the next issue of a series after one you finished.

![Scrolling through the covers of a library, filtering them, opening a series and going on with a begun comic](docs/media/library.gif)

**View** and **More** in the bar of the library are made of drawings, like **Tools** beside a comic: covers or a list, the order, folders and series, and the size of the covers in one, and folders, reading online, other devices and incognito in the other.

<details>
<summary><b>Begun comics</b></summary>

A row at the top holds up to five comics you began and did not finish, with the page you are on, wherever their files are. One click changes between them.

![Going on with two comics from the row at the top of the library](docs/media/recent.gif)

</details>

<details>
<summary><b>List of files</b></summary>

**View → List of files** shows rows instead of covers, as a file manager does: name, folder, how far you read, type, size and date, with a small cover at the front and a large one when the pointer rests on a row. A click on a heading sorts by it, another click turns the order around. A narrow window leaves out the columns that matter least. Every file has a row of its own, so series do not lie on stacks there.

![Changing from covers to a list of files, sorting it by size and by name, and looking at the large cover of a file](docs/media/library-list.gif)

</details>

<details>
<summary><b>Folder by folder</b></summary>

**View → Folder by folder** shows one folder at a time instead. `Backspace`, `Esc` or the path above the covers goes back up.

![Opening a folder and a comic in the library](docs/media/folders.gif)

</details>

<details>
<summary><b>Series on stacks</b></summary>

Comics whose names differ only from their number on, such as `BIONICLE_01` to `BIONICLE_24`, lie on one stack with the number of comics and how much of the series you read. The menu of a stack goes on with the issue after the last one you finished (**Continue**), and that issue is selected when the stack opens. A folder that holds nothing but one series shows its issues at once. A click opens the stack, `Esc` goes back. **View → Series on stacks** turns stacks off. Typing into the filter looks through single comics.

![Opening two stacks of comics in the library](docs/media/series.gif)

Names written in different ways are joined by simple rules, at once and without any model: "Black Hood" and "Black Hood Comics", "Topix v2" and "Topix v4", "CGR" and "Career Girl Romances". **Settings → Library** turns this off.

A small model can find the rest, such as "Asteriks" and "Asterix" or "The Smurfs" and "Les Schtroumpfs" (**Settings → Library**, off at first, 207 MB, downloaded once). It runs on your computer, compares only series with a single comic, and works each name out once. When in doubt it leaves a comic alone.

A large language model can sort the names too (**Settings → Library**, off at first). It gets only the names made from the file names, and only when you press the button. With [Ollama](https://ollama.com) they stay on your computer; Claude, Gemini and other services work with your own key. A model can be wrong, and "Forget its names" takes everything back.

</details>

<details>
<summary><b>Leafing through a cover</b></summary>

Move the pointer sideways over a cover to leaf through five pages from inside the comic before you open it (not while the spoiler cover is on). These pages wait until the covers on screen are there.

![Moving the pointer over covers to see pages from inside the comics](docs/media/leafing.gif)

</details>

<details>
<summary><b>The menu of a cover: read, unread and your own details</b></summary>

Right-click a cover (or hold a finger on it) for its menu. **Read from the first page** starts a begun comic again. **Mark as read** is for a comic you finished elsewhere: it gets a full progress line, but does not count in the reading stats. **Mark this and all before as read** does the same for the issues of a series up to this one, after a question. **Show in folder** opens the folder of the file, and **About this comic...** shows what the comic says about itself, with its pages, size and place on the disk. There you can also write your own title, number, publisher and year for the captions of cards, pins, clips and cut-outs; they are kept in `config/comic_details.json`, and the file stays as it is. **Mark as unread** forgets that you read a comic: it starts at its first page again and leaves the history and the row of begun comics. On a folder or a stack, both marks cover all comics in it, after one more click. An opened series names the issues that are missing between its first and last one. The reading stats keep what they counted.

![Opening the details of a comic from the menu of its cover, then marking it as read](docs/media/cover-menu.gif)

A comic marked as unread loses its line and its place in the row of begun comics:

![Marking a comic as unread with a right click on its cover](docs/media/unread.gif)

</details>

### Opening files and history

Paneltrail remembers the page you stopped at in every comic, even after its file is moved or renamed. `N` goes on to the next comic in the folder.

![Taking a comic off the history and undoing it, opening another one from the list, and going on to the next in the folder with N](docs/media/next.gif)

- Opens `.cbz`, `.cbr`, `.cb7`, `.7z`, `.zip` and `.rar` archives with `JPG`, `JPEG`, `PNG`, `WebP`, `GIF` or `BMP` pictures, in natural order.
- Open a file with the dialog, drag and drop, a path on the command line, or "Open with" (not on a Mac).
- **Recently read** in the Open menu lists comics with their covers and pages. Under the pointer a row shows **...**, to open the comic at its first page, show its file or tell about it, and **×**, to take it off the list, which can be undone. A folder dropped on the window is added to the library.

<details>
<summary><b>The next comic, and chapters</b></summary>

`N` goes on to the next comic in the folder, and `Shift + N` back to the previous one. In a series it follows the numbers of the issues, so 2 comes before 10 and a file named a little differently does not break the order. On the last page a note names the next comic, and one more press of a key for the next page opens it, in the guided view too; the wheel and clicks do not. After a finished comic, the start screen offers the next one; a comic that cannot be opened does not stop `N` either. Comics whose `ComicInfo.xml` marks chapters get a Contents menu, which opens at the chapter you are reading and marks it.

</details>

<details>
<summary><b>What is remembered</b></summary>

Paneltrail remembers the page you stopped at in every comic, even after its file is moved or renamed. It knows a comic again by a BLAKE3 fingerprint of the beginning and end of the file, and a CBZ also by its pages, so new tags do no harm. Pins, translations and stats stay with the comic as well. This works for comics that were opened in Paneltrail before they were renamed. Settings decides whether it asks to continue, continues by itself, or starts fresh.

Every series keeps the way you read it: one page, two or Scroll, and the direction. A new comic of a series opens like the one you read last, and one of a series that is new here opens the way it asks for in its `ComicInfo.xml`, or as you usually read.

The window opens as large as you left it. Settings, under **General**, can start it in full screen, and can show the page number in the corner of the page all the time.

</details>

<details>
<summary><b>Incognito</b></summary>

**Incognito** (`Ctrl + N`, or the switch in the **Open** menu) keeps what you read from showing: not in the history, not in the library's row of begun comics, no progress on its cover, not offered at the next start, and not counted in the stats. The page is still remembered, so the comic opens where you stopped. A comic that was in the history leaves it. Incognito ends when you turn it off or close Paneltrail, and a comic read with it shows up again once you open it without it.

![Reading in incognito: the comic does not show in the history or in the row of begun comics](docs/media/incognito.gif)

</details>

### Bird's-eye view

Press `B`, or keep zooming out, to see every page of the comic on one sheet that you can zoom and move. Click a page to read it. The strip below shows the color and the number of panels of each page. Pages with black edges among white ones, often flashbacks, are marked, and so are pages with pins. `I` pins the chosen page.

![Zooming through all pages of a comic](docs/media/overview.gif)

<details>
<summary><b>The menu of a page, and a window of its own</b></summary>

A right click on a page has a menu, and *Read this page* opens it.

![Right-clicking a page in the bird's-eye view and opening it](docs/media/birds-eye-menu.gif)

"Own window" moves the sheet to a window of its own, for example on a second monitor, while you read on in the main one. A click there turns the page in the main window. The pinboard and the answers of the X-ray view have the same button. Paneltrail remembers where these windows were.

</details>

### Accordion page slider

Point at the strip along the bottom edge and the pages fan out like a deck of cards. Drag along it and let go to open the page in the middle; `Esc` while dragging stays where you are.

![The page slider fans the pages out like cards](docs/media/accordion.gif)

<details>
<summary><b>More about the slider</b></summary>

The mouse wheel over the strip moves the cards by one page per notch, and a click opens the one in the middle. You can also move up to the cards in front and click one. Chapters from `ComicInfo.xml` are marked on it, and so are double-page spreads (two small blocks), pages with unusual edges, often flashbacks (a blue line), and pages with pins (an orange triangle). Spreads and edges are found while the small pictures of the pages are made, so they appear a moment after the slider or the bird's-eye view is first used. Under the spoiler cover only the pages you have read are marked. Settings can switch back to the plain slider.

</details>

### Reading on other devices

**Other devices...** in the **More** menu of the library (`Ctrl + D`) lets a TV, tablet, phone or e-reader at home read your comics in its browser. Sharing begins when you press **Share in the home network**. Nothing is installed on it: point its camera at the QR code, or open the address shown and type the six-digit code. A device let in once can come back to its bookmark without the code.

![The library in the browser of another device, then a comic read panel by panel and shown as a whole page](docs/media/devices.gif)

| | TV remote | Touch | Mouse |
|---|---|---|---|
| Go on, go back | arrows | tap on the right or left, or swipe | click on the right or left |
| Menu | OK | tap in the middle | click in the middle |
| Back to the library | Back | Library in the menu | Library in the menu |

<details>
<summary><b>How the pages get there, and how safe it is</b></summary>

The device shows the library with the comics you began at the top, and gets every page as a small WebP picture in the size of its screen, made on your computer. It can go **panel by panel** (what a TV starts with), or show a whole page, two pages side by side, or a large page that moves on step by step. Panels are found the way chosen in **Settings** for the guided view; if its model is missing, the simple way is used and the device says so. **E-ink look** is gray with more contrast and without animations. The page you reach is kept on your computer, so you can go on there, and the device goes to the page you read on to elsewhere. After a finished issue the next one waits at the top. Pages and issues read on a device count in the reading stats, but not the time.

It works until you press **Stop sharing** or close its window, ends by itself when nobody read for half an hour, and answers only in your home network. The connection is not encrypted, so do not use it in a public network. **New code** locks out every device, and folders you untick stay out of sight. If the page does not open, check that both are in the same network (not a guest network) and that the Windows firewall allows Paneltrail in private networks. Translations are not shown on other devices yet.

</details>

### Reading online (Aidoku sources)

**Online...** in the **More** menu of the library finds comics on websites through [Aidoku](https://aidoku.app) sources. A source is a small WebAssembly program that knows one site. Paneltrail runs it in a sandbox on your computer, with no Java and no server.

Paneltrail comes with no sources and no repositories. Under **Repositories**, add the address of an Aidoku source list you trust (its `index.min.json`, or the folder it is in). **Sources** then lists what it offers, to install, update or remove. Sources for adults stay hidden unless you ask for them. Many sources lead to sites that publish comics without the permission of those who made them, so choose with care.

<details>
<summary><b>Searching, reading and saving</b></summary>

**Search all** looks for a title in every installed source at once and shows what each found, with covers; a click opens the title in its source. Under **Browse**, pick a source, then one of its lists or a search, and a title. **Filters** shows what the source offers for its search, such as the order, genres to include or leave out, and the status. **Read** opens a chapter at once: its pages arrive while you read, the one you look at first, then those after it, and when all are in it is saved as a CBZ with a ComicInfo.xml. **Save** and **Save all** only save: the chapters join the queue under **Downloads**, which saves one after another and shows how far each has got, its size and the speed. **Pause** lets the chapter being saved finish and holds the others back; a chapter that failed has a **Retry** button, and a chapter that has not started can be taken out. Chapters go to `Online/<title>/` in the program's folder (the link at the top picks another), and that folder joins the library, so the reader, stats, pins and everything else work on them as on any comic.

Pictures are fetched two at a time with a short pause, the pace a source asks for is kept, a site that says it is busy is waited for, and cookies a site sets are kept until Paneltrail closes. Manga marked as read from right to left turn on right to left when opened. Saving goes on while you browse.

</details>

<details>
<summary><b>Following a series</b></summary>

**Follow** keeps an eye on a series: every 6 hours, or on **Check now** under **Following**, Paneltrail asks its source for the list of chapters (never the pictures) and shows how many are new, there and on the **Online...** button of the library. When a source stops working, **Find elsewhere** looks for the title in every source, and **Follow here instead of …** moves the series to the one you open, counting the chapters you had seen as seen.

</details>

<details>
<summary><b>Testing a source, and what is missing</b></summary>

**Test** next to an installed source in **Sources** tries it the way reading does: it finds titles (by a search, or the first list when the search finds nothing), opens one, lists the pages of a chapter and fetches the first picture, and says which step broke and how long each took. A source that stopped working is found out before you want to read.

Not yet there: the settings of a source other than its language, the home page of a source, logging in, and the few sources that draw their pages on a canvas or run scripts in a web view.

Builds without the `online` feature, such as the one for the Microsoft Store (`cargo build --release --no-default-features --features onnx,llama`, made by the `windows-store` job of the GitHub build), hold nothing of reading online. Installed from a package, Paneltrail keeps its files in `%LOCALAPPDATA%\Paneltrail`.

</details>

## Translate and listen

### Page translation

Press `T` and the translation is written into the comic's own speech balloons: the lettering is painted over in the color of the balloon and the new text follows its shape. Point at a balloon to see the original. The example above was made offline, with the OPUS-MT translator.

![A page translated from English to German, and the original text under the pointer](docs/media/translate.gif)

- **On this computer**, with no key: a balloon detector, a reader and a translator that are downloaded once.
- **Free on the internet**, with no key: Google Translate, Microsoft Translator and MyMemory.
- **With your own key or server**: Claude, Gemini, DeepL, Ollama, LM Studio and others.

<details>
<summary><b>All readers and translators</b></summary>

- **Offline, with no key**: a balloon detector plus PaddleOCR reads Polish, English and other Latin-script languages, Russian, Ukrainian, Korean, Chinese and Arabic (about 105 MB); an add-on reads Japanese (140 MB). The text is translated by OPUS-MT (110 MB per language pair), NLLB-200, M2M100, or a small LLM (EuroLLM 1.7B, Gemma 3 1B, Hy-MT2 1.8B, LFM2 350M/1.2B, SmolLM2 360M/1.7B, Phi-4-mini 3.8B).
- **Online or on your own server**: Claude, Gemini, or any OpenAI-compatible server (Ollama, LM Studio, llama.cpp, OpenRouter, OpenAI, Mistral, Groq, DeepSeek, xAI, Together) reads and translates; DeepL, Google Cloud Translation and LibreTranslate translate.
- **Free web translators**: Google Translate, Microsoft Translator and MyMemory need no key. The first two are unofficial endpoints that can stop working, so these translate only the page you read and the next one.
- **Translating ahead**: the page you are on always goes first, then the next 10 in the background (the menu beside **Translate** changes the number; 0 turns it off). That menu has drawings for this page, the whole comic, reading aloud and the ways to translate, and the languages. Translations are kept in `config/translations/`. With an online service, pages translated ahead count towards your usage too.

</details>

<details>
<summary><b>Choosing a translator, and which model does what</b></summary>

**Settings → Translation** asks one question, "How to translate?": on this computer, free on the internet, or with your own key. Below the answer is a list of the translators that belong to it, each with how good and how fast it is likely to be for the language you translate into. The offline ones that were tried are measured, the others are marked as estimates. The finders of panels are rated in the same way, for manga or for Western comics. Who reads the text of the balloons is set under **Settings → Balloons**, since translation and reading aloud share it. **Settings → Models** shows which model does what, and leads to where each is chosen. See [Translation setup](#translation-setup).

![The list of which model does what, then the translators on this computer, free on the internet and with an own key, and the tabs for balloons and voice](docs/media/translate-setup.gif)

</details>

<a id="translation-setup"></a>
<details>
<summary><b>Translation setup: keys and a free local server</b></summary>

Open **Settings → Translation** and choose how to translate. For another reader, open **Settings → Balloons**. Add the API key where one is needed (or set `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `OPENAI_API_KEY`, `DEEPL_API_KEY`, `GOOGLE_TRANSLATE_API_KEY`, `LIBRETRANSLATE_API_KEY`, `BRAVE_SEARCH_API_KEY`). For a free, local setup run [Ollama](https://ollama.com) with a vision model as the reader (`ollama pull gemma3:4b`) and, optionally, a translation model as the engine (`ollama pull hf.co/tencent/Hy-MT2-1.8B-GGUF:Q4_K_M`). Keys are stored in plain text in a file of their own in your user profile, not beside the program: `%APPDATA%\Paneltrail\keys.json` on Windows, `~/Library/Application Support/Paneltrail/keys.json` on macOS and `~/.config/paneltrail/keys.json` on Linux.

</details>

### Reading aloud

Press `W` (or click **Read aloud** under **Look**), then Ctrl+click a balloon to hear it. It reads the translation while the translation is shown, and the original otherwise; **Settings → Voice** can fix either. The text comes from reading the page for the translation, so a page not read yet takes a moment first. Ctrl+click beside the balloons, or `Esc`, stops the voice.

<details>
<summary><b>The voices</b></summary>

- **Voice of the system**: nothing to download. SAPI on Windows (a missing language can be added in Windows Settings → Time & language → Speech), `say` on a Mac, Speech Dispatcher (`spd-say`) on Linux.
- **Supertonic 3** (400 MB): natural voices in 31 languages, Polish among them, ten speakers, about a second for a balloon on a usual processor.
- **Coqui VITS** (71 MB per language): Bulgarian, Croatian, Czech, Danish, Dutch, Estonian, Finnish, French, German, Hungarian, Latvian, Lithuanian, Polish, Portuguese, Romanian, Slovak, Slovenian, Spanish, Swedish and Ukrainian.
- **MMS-TTS** (115 MB per language): Arabic, Dutch, English, French, German, Hindi, Indonesian, Polish, Portuguese, Romanian, Russian, Spanish, Thai, Turkish, Ukrainian and Vietnamese.

No voice comes with Paneltrail: each is downloaded when it is chosen (for Coqui and MMS, only the languages you pick), and deleted in **Settings → Models**.

</details>

## Work with the art

All of these are in **Tools**. Nothing made here is ever posted anywhere: you save or copy it.

### X-ray view

Press `X` and click anything in the picture, or drag over an area. A vision model names and describes it, and the card adds what a lookup finds, with links to the sources. The model can be local (Ollama, LM Studio) or Claude/Gemini. Lookups: Wikipedia (free, no key), Google Search through Gemini, Claude's web search, or the Brave Search API. The example uses the local `gemma3:4b` and Wikipedia. Small models are often wrong about drawings, so take the answer as a hint. A model that is still loading can take a while: the card says so after ten seconds, and **Cancel** stops the waiting.

![Asking a small model on this computer what is in a drawing: it knows Santa Claus, but gets details wrong](docs/media/xray.gif)

### Object extraction

Press `E` and click an object to cut it out with a transparent background. Rest the pointer on an object first to see its outline. The cut-outs collect in their own window and are still there after a restart.

![Cutting two figures out of a drawing and arranging them](docs/media/extract.gif)

<details>
<summary><b>Arranging, exporting and dragging out</b></summary>

Shift+click adds more to the selected object, a right click removes a part, and `Ctrl+Z` and `Ctrl+Y` undo and redo. In their window you can move, resize, turn, flip and stack the cut-outs, give them a white outline like a sticker, rub parts out and bring them back, remove one with `Delete`, and paste a picture with `Ctrl+V`. "Go to" opens the page an object is from. Export the whole canvas, only the part with objects on it, or a 512 × 512 sticker, save single objects as PNG, copy them, or open them in your image editor.

On Windows you can drag a cut-out from the list, or from the canvas over the edge of the window, onto the desktop or into a messenger or image editor. It arrives as a PNG file with a transparent background.

It uses the MobileSAM model (45 MB, downloaded once) on the CPU. **Settings → Models** lists it with the others under *Which model does what*.

</details>

### Social-media cards

Press `K` and click a speech balloon or a panel, or drag over an area, to get a finished picture in 16:9 (1920 × 1080), 1:1 (1080 × 1080), 4:5 or 9:16 (1080 × 1920) on a blurred background. You can write text of your own on it. An optional line says which comic and page it is from; its place, size and wording can be changed, and clips and reels use the same. Save it, copy it, or open it in your image editor. Cards are never posted anywhere.

![Making a card from a speech balloon](docs/media/card.gif)

<details>
<summary><b>A cut-out on a card</b></summary>

Cut-out objects can go on cards too. "Card" in the cut-outs window makes a card of one object, on a blurred picture of where it was. If a card is open already, the object goes in front of its panel or balloon, and "Add cut-out" in the card window does the same. Click an object on the card to move, resize, flip or remove it.

![Cutting out a figure, then moving and flipping it on a card](docs/media/card-cutout.gif)

</details>

### Collected panels and clips

Press `A` (or choose **Collect panels** in **Tools**) and click panels in their order, on as many pages as you like. Then save them as pictures, or make a GIF or a video of them.

![Collecting panels on two pages and saving them as one picture](docs/media/collect.gif)

<details>
<summary><b>Picking panels, also from several comics</b></summary>

A click on the page picks a panel now, so turn the page with **Next page** in the bar at the top, which stays there also when the toolbar is hidden, the keys or the mouse wheel. Click a panel again to take it out, or drag over an area that is not a panel.

The panels stay collected when you open another comic or close Paneltrail (those of comics read incognito are forgotten when it closes), so you can put panels of several comics together. The window then lists the comics: untick one to leave its panels out, or click its name to use only that one. The citation names every comic whose panels are used. "Go to" beside a panel opens the page it is from. Panels moved or removed in the window are moved and removed on the pages too. **Clear** takes all of them out, and **Put back** returns them.

![Collecting panels from a second comic, then both comics on one picture](docs/media/collect-comics.gif)

</details>

<details>
<summary><b>Pictures and pages with frames</b></summary>

**Save as pictures** puts up to 48 panels on one picture, as PNG or JPEG: in rows, one below the other or side by side. **Page with frames** offers ten pages with two to nine frames: drag the panels into the frames you want. A panel is never stretched; it is shown whole, or fills its frame and is cut at the edges. If there are more panels than frames, further pages follow, saved together in a new folder. **Separate pictures** saves each panel as a PNG file of its own. **Copy** puts the picture on the clipboard.

In the window that opens you can still change the order and take panels out.

![Choosing a page with frames and dragging a panel into another frame](docs/media/collect-page.gif)

</details>

<details>
<summary><b>Clips</b></summary>

**Make a clip** turns up to 24 panels into an animated GIF or an MP4 video.

Clips have no sound and come in 9:16, 1:1 or 16:9. A video can zoom slowly or move along wide panels, the next panel slides in, fades in or comes at once, and an optional line says where it is from. Windows writes the video itself; on Linux and macOS that needs `ffmpeg`. Clips are never posted anywhere.

![Clicking three panels and playing the clip made from them](docs/media/clip.gif)

</details>

### Panel reel

**Panel reel** in **Tools** films the pages from the current one on the way the guided view reads them: the camera rests on a panel and slowly comes closer, glides on to the next one, and fades over to the next page, for 15 to 60 seconds, in 9:16 for Shorts, Reels and TikTok or in 16:9. It shows as many panels as fit, or ends with the one you choose: pick it from the list, or click "End here" while the preview is on it. With the depth effect, near things can sway against far ones. It is saved as an MP4 or WebM video without sound and never posted anywhere.

![The panel reel window, whose preview shows the whole page first and then goes from panel to panel](docs/media/reel.gif)

## Keep track

### Reading stats

Press `S` for the time left in the open comic at your own pace, the pages of this week, a calendar of the past year and a weekly goal. The data in the example is made up.

![Time left, the numbers of the week, the reading calendar, the time of day and what was read on one day](docs/media/stats.gif)

<details>
<summary><b>Everything it counts</b></summary>

- The time left in the open comic at your own pace, and whether you can finish it before bedtime.
- The pages of this week, the issues you finished and the days in a row.
- A calendar of the past year with pages, finished issues or minutes. Click a day to see its diary: the hours, the comics and the pages read. "Time of day" shows at which hours you read.
- A weekly goal and, folded below, a rank, personal bests, months, milestones and the folders in which you finished every comic. The goal and the bedtime are set in **Settings**, under **Reading**.

Everything is counted in `config/paneltrail_reading.json` on your computer, and counting can be turned off.

</details>

### Pinboard

Press `I` to keep a picture of the current panel, or of the part of the page you see, with a note if you like. `Shift + I` pins the panel under the pointer. `J` shows everything pinned in the comic; click a picture to go there.

![Pinning two panels with a note and going back to one of them](docs/media/pins.gif)

<details>
<summary><b>Posters, all comics and finding a pin</b></summary>

Drag a picture to another place to sort the pins. A right click, or the **...** on the picture, copies or saves it, or makes a card or a clip of it. "Save…" puts all pins on one poster or saves each as a card or a picture, and `Ctrl+Z` brings a removed pin back. "All comics" shows the pins of every comic, except those read incognito, and a click opens the comic at that place. Its field finds pins by their notes and the names of the comics, and "Newest first" puts the latest at the top. `Alt + Left` goes back to where you were, also in another comic. Pins are stored in `config/pins` and follow the comic when its file is moved or renamed.

![Showing the pins of all comics and opening another comic at one of them](docs/media/pins-all.gif)

</details>

## Settings

The settings window (`Ctrl + ,`) has the options on tabs and a search field that understands English and Polish words, such as "cursor" or "dymek", also with a typo or without accents. Its window stands beside the page, which moves over where there is room, and can be dragged anywhere. The page stays in use meanwhile, so filters, the spoiler cover, depth and the guided view show every change at once.

![Trying color filters in the settings window and typing to find an option](docs/media/settings.gif)

<details>
<summary><b>Language</b></summary>

**Language**: the program is in English. Polish can be chosen under **General**, **Interface**.

![Typing into the search of the settings, then switching the program from English to Polish](docs/media/language.gif)

</details>

<details>
<summary><b>Interface size and contrast</b></summary>

Under **General**, **Interface**, the interface can be made 75% to 200% as large as usual, with the slider or with `Ctrl` and `+`, `-` and `0`, and the size is kept for the next start. **High contrast** turns it white on black with thick outlines, and yellow for what is under the pointer; every text in it reaches the 7:1 contrast that the Web Content Accessibility Guidelines call enhanced.

![Making the interface larger and back, then turning on the high-contrast interface](docs/media/interface.gif)

</details>

<details>
<summary><b>Changing shortcuts</b></summary>

**Shortcuts** (`F1`): all keys in one window, found by typing what they do. Click a key, or **Change** beside it, and press another one, alone or with `Ctrl`. An action that had it gets the old one, and the window says which. **Back to the usual shortcuts** undoes all changes.

![Finding a shortcut by typing what it does and giving it another key](docs/media/shortcuts.gif)

</details>

<details>
<summary><b>Keyboard only</b></summary>

With a picture tool on, such as cards, clips or pins, `Tab` goes from panel to panel and `Enter` takes the marked one. In Settings, `Ctrl + PageDown` and `Ctrl + PageUp` go to the next and the previous tab, `Ctrl + F` goes to the search field, and `Tab` moves between the options. In the library the arrows, `PageUp`, `PageDown`, `Home` and `End` choose a cover and `Enter` opens it; `F5` looks for new comics. On the start screen `Enter` goes on with the last comic.

</details>

<details>
<summary><b>Child lock, and undoing a slip</b></summary>

**Child lock**: under **General**, a code turns off online reading, the X-ray view and downloads until it is typed again. It keeps a child from the wrong button, not somebody who can delete the program's files.

**Nothing is lost by a slip**: Paneltrail asks before it closes over an unsaved card, clip or panel reel, and *Reset Defaults* and what is taken out of the history can be undone for some seconds.

</details>

## Controls & Shortcuts

`F1` shows all of these in the program, where they can also be changed.

**Pages**

| Action | Shortcut / Input |
| :--- | :--- |
| **Next Page** | `Space` (goes down a high page first), `Right Arrow` (LTR), or `Left Arrow` (RTL) |
| **Previous Page** | `Backspace`, `Left Arrow` (LTR), or `Right Arrow` (RTL) |
| **First / Last Page** | `Home` / `End` |
| **Next / Previous Page** | Click the right / left side of the window (swapped in RTL) |
| **Next / Previous Page or Panel** | `Mouse Wheel` (a zoomed-in page scrolls to its edge first) |
| **Go to Page** | `Ctrl + G`, or click the page counter |
| **Riffle through the Pages** | Hold `PageDown` / `PageUp`, `Shift + Right` / `Shift + Left`, or the mouse button on a side of the page |
| **Back / Forth after a Jump** | `Alt + Left` / `Alt + Right`, or the side buttons of the mouse |
| **1 page, 2 pages or Scroll** | `D` |
| **Move the Pairs by One Page** (2 pages) | `Y` |
| **Toggle LTR / RTL Direction** | `M` |
| **Turn the Page by 90°** (until you close Paneltrail) | `R` |
| **Menu of the Page** | Right click, or `Shift` + right click where a right click goes back |
| **Menu around the Thumb** | Hold a finger on the page |

**Zoom and window**

| Action | Shortcut / Input |
| :--- | :--- |
| **Zoom In / Out** | `+` / `-`, or `Ctrl + Mouse Wheel` |
| **Usual Size of the Page** | `0` |
| **Fit to Width / Whole Page** | `Q` |
| **Scroll a Large Page or the Strip** | `Up` / `Down` |
| **Pan** | Drag a page larger than the window, or `Ctrl` + drag |
| **Toggle Fullscreen** | `Enter`, `F` or `F11` (`Esc` leaves it) |
| **Show / Hide the Toolbar** | `H` |
| **Exit Fullscreen / Reset View** | `Esc` *(exits fullscreen first, then resets the zoom, then goes back to the library)* |
| **Close Paneltrail** | `Ctrl + Q` |

**Panels and balloons**

| Action | Shortcut / Input |
| :--- | :--- |
| **Toggle Guided View** | `G` |
| **Next / Previous Panel (guided)** | `Space` / `Backspace`, arrows, left click |
| **Show / Hide Panel Map** | `P` |
| **Spoiler Cover** (hide unread panels) | `V` |
| **Bubble Pop** | `U` |
| **Show / Hide Translation** | `T` |
| **Read Aloud** (then Ctrl+click a balloon) | `W` |

**Look**

| Action | Shortcut / Input |
| :--- | :--- |
| **Next Color Filter** | `C` |
| **Depth Effect** (3D layers) | `Z` |
| **Just the Page** (all effects and tools off) | `O` |

**Picture tools**

| Action | Shortcut / Input |
| :--- | :--- |
| **X-ray View** (click to identify) | `X` |
| **Extract Objects** (click to cut out) | `E` |
| **Make a Card** (click a balloon or panel, drag over an area) | `K` |
| **Collect Panels** (for pictures, a GIF or a video) | `A` |
| **Pin the Panel or View** (with `Shift`: the panel under the pointer) | `I` |
| **Pinboard** | `J` |

**Comics and windows**

| Action | Shortcut / Input |
| :--- | :--- |
| **Open File** | `Ctrl + O` or Drag & Drop onto window |
| **Library** | `L` |
| **Next / Previous Comic** in the folder | `N` / `Shift + N` |
| **Bird's-Eye View** | `B` |
| **Read on Other Devices** | `Ctrl + D` |
| **Reading Stats** | `S` |
| **Incognito** | `Ctrl + N` |
| **All Shortcuts** | `F1` |
| **Find Anything** the program can do | `/` |

## Building from Source

### Prerequisites

- [Rust](https://www.rust-lang.org/tools/install) (Edition 2024)
- For the built-in llama.cpp (`llama` feature, on by default): CMake, a C++ compiler (Visual Studio on Windows, Xcode's command line tools on a Mac) and libclang. On Ubuntu: `sudo apt install build-essential cmake pkg-config libclang-dev libssl-dev`. On Windows: point `LIBCLANG_PATH` at the folder with `libclang.dll` (LLVM, or the Android NDK's `toolchains/llvm/prebuilt/windows-x86_64/bin`). To build without it: `cargo build --release --no-default-features --features onnx,online`. Leave out `online` as well for a build without reading online.

### Build & Run

```bash
git clone https://github.com/szegi/Paneltrail.git
cd Paneltrail

# Build optimized release binary
cargo build --release

# Run directly
cargo run --release

# Or open a specific comic archive
cargo run --release -- /path/to/comic.cbz
```

Build without ONNX Runtime (heuristic detector only) with `cargo build --release --no-default-features`.

What each source file does is described in [docs/STRUCTURE.md](docs/STRUCTURE.md).

## License

Paneltrail is licensed under the [Apache License 2.0](LICENSE) and comes without any warranty.

- **Original project**: it is based on [Komaz](https://github.com/foxdie987/komaz) by foxdie987, also under the Apache License 2.0. Files of the original that were changed say so at the top. See [NOTICE](NOTICE).
- **Libraries**: all of them and their licence texts are in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
- **RAR archives** are opened with the UnRAR library by Alexander Roshal, which has its own licence: it may be used to handle RAR archives, but not to develop a RAR compatible archiver or to re-create the RAR compression algorithm.

### Models

No model is part of this repository. Paneltrail downloads one from Hugging Face only when you ask for it, and the licence of its author applies to it. **Some do not allow commercial use, and for two the author states no licence.**

Every download is compared with a SHA-256 checksum that comes with Paneltrail, and a file that differs is thrown away. **Settings → Models** lists what is on your disk and how much room it takes, checks the files again, and deletes the models you do not use. Files in the folder that Paneltrail did not download are never deleted.

<details>
<summary><b>All models and their licences</b></summary>

| Model | Used for | Licence |
|---|---|---|
| [YOLO26n manga](https://huggingface.co/mednasserallah/manga-panel-detector-yolo26n-onnx) | panels | Apache-2.0 |
| [Inkwell YOLOv8n](https://huggingface.co/cedarrapidsboy/inkwell-panel-models) | panels | AGPL-3.0 |
| [YOLOv13n bande dessinée](https://huggingface.co/Gunnm92/comic-panel-bubble-detection-yolo13n) | panels | Apache-2.0 |
| [RF-DETR Medium](https://huggingface.co/forkger/manga-panel-rfdetr) | panels | Apache-2.0 |
| [RT-DETRv2 panels](https://huggingface.co/binglehaepi/panel-rtdetr) | panels | not stated |
| [YOLOv8m Manga109](https://huggingface.co/jongkook90/yolov8_comicbook) | panels | not stated |
| [RF-DETR-Seg 2XL comic layout](https://huggingface.co/meangrinch/rfdetr-seg-2xlarge-comic-layout) | panels | academic and **non-commercial** use only |
| [Comic text and bubble detector](https://huggingface.co/ogkalu/comic-text-and-bubble-detector) | balloons | Apache-2.0 |
| [PP-OCRv5 mobile](https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_det_onnx) | reading text | Apache-2.0 |
| [Manga OCR 2025](https://huggingface.co/l0wgear/manga-ocr-2025-onnx) | reading Japanese | Apache-2.0 (stated for the [original](https://huggingface.co/jzhang533/manga-ocr-base-2025)) |
| [OPUS-MT](https://huggingface.co/Helsinki-NLP) | translation | Apache-2.0 or CC-BY-4.0, depending on the languages |
| [NLLB-200](https://huggingface.co/facebook/nllb-200-distilled-600M) | translation | CC-BY-NC-4.0, **non-commercial** |
| [M2M100](https://huggingface.co/facebook/m2m100_418M) | translation | MIT |
| [EuroLLM 1.7B](https://huggingface.co/utter-project/EuroLLM-1.7B-Instruct) | translation | Apache-2.0 |
| [Gemma 3 1B](https://huggingface.co/google/gemma-3-1b-it) | translation | [Gemma terms of use](https://ai.google.dev/gemma/terms) |
| [Hy-MT2 1.8B](https://huggingface.co/tencent/Hy-MT2-1.8B-GGUF) | translation | Apache-2.0 |
| [LFM2 350M and 1.2B](https://huggingface.co/LiquidAI/LFM2-1.2B-GGUF) | translation | [LFM Open License 1.0](https://huggingface.co/LiquidAI/LFM2-1.2B/blob/main/LICENSE) |
| [SmolLM2 360M and 1.7B](https://huggingface.co/HuggingFaceTB/SmolLM2-1.7B-Instruct-GGUF) | translation | Apache-2.0 |
| [Phi-4-mini 3.8B](https://huggingface.co/bartowski/microsoft_Phi-4-mini-instruct-GGUF) | translation | MIT |
| [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | reading aloud | [BigScience OpenRAIL-M](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE) |
| [Coqui VITS](https://huggingface.co/csukuangfj/vits-coqui-pl-mai_female) (Coqui TTS models, ONNX exports by sherpa-onnx) | reading aloud | BSD-3-Clause |
| [MMS-TTS](https://huggingface.co/facebook/mms-tts-pol) (ONNX exports by [Xenova](https://huggingface.co/Xenova/mms-tts-eng) and [payam1394](https://huggingface.co/payam1394/traxlate-mms-tts-pol)) | reading aloud | CC-BY-NC-4.0 |
| [MobileSAM](https://huggingface.co/Acly/MobileSAM) | cutting out objects | MIT |
| [Depth Anything V2 Small](https://huggingface.co/onnx-community/depth-anything-v2-small) | depth effect | Apache-2.0 |
| [EmbeddingGemma 2](https://huggingface.co/onnx-community/embeddinggemma-2-ONNX) | series in the library | Apache-2.0 |
| [Real-ESRGAN general v3](https://huggingface.co/thisismert/real-esrgan-onnx) | enlarging pages | BSD-3-Clause |
| [Manga Colorization v2](https://huggingface.co/Faridzar/manga-colorization-v2-onnx) | coloring pages | MIT according to the uploader; the [original](https://github.com/qweasdd/manga-colorization-v2) states no licence |

</details>

This is how the authors stated their licences in December 2026. Check the linked pages before you use a model for anything but private reading.

### Online services and your comics

- Online translators and lookups send the text or the picture of the page to the service you chose, and its terms and privacy rules apply. The key-free Google and Microsoft translators use unofficial addresses. Paneltrail is not connected with any of these companies. Their names are trademarks of their owners and only say what works with it.
- Online sources ask the sites they were written for, as any browser would. Paneltrail is not connected with Aidoku or with any of those sites.
- Paneltrail brings no comics along. Cards, clips, cut-outs, colored pages and translations can contain protected work, so check that you may share them before you do.

## Comics in the Pictures

The recordings show old comics believed to be in the public domain in the United States: *Eerie* 7 (Avon, 1952), *Secret Romances*, *Darling Love*, *Blue Ribbon Comics*, *U.S. Fighting Air Force*, *Heroes All*, *Topix*, and Thomas Nast's *Christmas Drawings for the Human Race* (1890). They are not part of this repository.

[![License](https://img.shields.io/github/license/szegi/Paneltrail)](LICENSE)
