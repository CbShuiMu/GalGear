<div align="center">

<img src="assets/readme/logo.svg" width="80" height="80" alt="GalGear's pink flower logo, shown at the top of the sidebar" />

# 🌸 GalGear

**A Galgame manager with locale emulation, upscaling, patch search and management, metadata from multiple sources, and AI-assisted save discovery.**

Windows x64 / Linux x86_64 · Interface languages: 简体中文 / 日本語 / English

[简体中文](README.md) · [日本語](README.ja.md) · [English](README.en.md)

QQ community and feedback group: 607755362

[Download](https://github.com/CbShuiMu/GalGear/releases/latest) · [Quick start](#-quick-start) · [Features](#-features) · [Report an issue](https://github.com/CbShuiMu/GalGear/issues)

</div>

GalGear is a local Galgame manager for Windows and Linux. Add your game folders to browse covers, find games, organize favorites, and launch games, with saves and patches managed in the same place.

## 🚀 Quick start

Choose a download for your platform from [Releases](https://github.com/CbShuiMu/GalGear/releases/latest).

- **Installer**: download the file ending in `_x64-setup.exe` and follow the installation prompts.
- **Portable**: download the file ending in `-win64-portable.zip`, extract it, and run `GalGear.exe`.
- **Linux x86_64**. Download the archive ending in `-linux-x86_64.tar.gz`, extract it, and run `./galgear`. The build uses system libraries including WebKitGTK 4.1 and has been tested on Ubuntu 24.04.

Linux supports scanning and manually importing games, fetching metadata without an account, displaying covers, and launching Windows games through umu-run and Proton. Install umu-launcher before launching a game. Each game has its own Wine prefix, and you can set the Proton installation path in game details. Locale emulation, upscaling, font hooks, global screenshots, the AI host, and the built-in updater are currently Windows features. [Linux setup and launch guide (Chinese)](docs/linux.md).

For your first launch:

Choose an interface language on the first run. GalGear sets the default metadata source based on that language, and you can change it in Settings.

1. Select **Add library** and choose one or more folders containing your games.
2. After scanning, choose a metadata source and matching title for each game. You can pick its executable on first launch. Use **Batch change** to set a source for the list, then **Auto scrape** to find candidates. The notification shows progress and the number of unmatched or failed games. Select **Stop scraping** to end the run. Scroll through the review table to check matches before saving. Later runs skip confirmed games.
3. Open the game details, check the launch configuration, and launch the game. To enable automatic backups, first launch the game and create a save.

Scanning identifies games from executables that pass the tool filter, without requiring specific resource file extensions. Chinese release notes such as “补丁”, “破解”, or “解压码” in a game folder name do not by themselves exclude the folder. Existing filters for English tool folder names, `crack`/`patch` keywords, and dot-prefixed folders still apply.

## ✨ Features

The table includes Windows features. See [Linux platform coverage (Chinese)](docs/linux.md#当前边界).

| Feature | Description |
| --- | --- |
| Library | Manage multiple folders, search titles and aliases, sort, organize nested favorites, and drag and drop. At startup, GalGear shows the cached library while it checks paths in the background. Unavailable games stay in the library, and changes in drive or library folder availability trigger a background rescan. The home page follows library sorting and shows last played dates. In custom order, drag one or more games to move them, or use Alt with the left or right arrow key. In the library or a collection, hold Alt and scroll or press Up or Down to change card size. Under **Settings → Display & interaction**, choose Poster wall or Cover and title, and set the card size to Small, Medium, or Large. Cover and title shows up to two centered lines of text below each cover. Sorting by title orders Chinese names by pinyin on the home page, in the library, and in collections. |
| Scan exclusions | Click the red prohibition icon in the import review table and confirm the path to skip a folder and its subfolders. Confirmed and manually added games stay in the library. No files are deleted. Restoring a folder under **Settings → Library → Blocked folders** triggers a rescan. |
| Home sound | Switching games on Home plays a short sound. Adjust the volume or turn it off under **Settings → Sound effects**. |
| Scan scope | **Settings → Library → Search subfolders recursively** is on by default for all libraries. GalGear searches subfolders first and uses an EXE at the library root only if it finds no games below it. Turn it off to scan only immediate subfolders and skip root EXEs. Saving triggers a rescan and keeps confirmed and manually added games. Library roots and their parent folders cannot be blocked. |
| KunGal walkthroughs | Open a game with linked metadata to check for a walkthrough. When available, click the route map button to see branches, steps and endings without enabling AI. Online guides may contain spoilers. They do not read local saves or track your progress. |
| Pending imports | When a library is accessible, scans remove automatically detected pending entries whose folders were deleted. Restored folders can be rediscovered. An offline library or a missing executable alone does not remove pending entries. Confirmed and manually added games are retained. |
| Missing games | Automatic scans and manual refreshes record skipped folders, executable selection and cache use in the [runtime logs](docs/runtime-logs.md). Check game titles and paths before sharing. |
| Restore covers | If a manually added or imported game has no cover, check that the custom image or `cover.jpg` in the game folder is readable, then click **Refresh** in the library. This also works outside the scan area. If both the original and the cached image are gone, select a new cover. |
| Tags and metadata | Filter by staff tags such as voice actors, illustrators, and scenario writers, and combine tag filters. Metadata sources include 未萌 NextMoe, KunGal, VNDB, Bangumi, 月幕Gal, and 2DFan. Search covers independently or use local images. Thanks to these platforms. [ErogameScape metadata](docs/erogamescape.md) is also available. Tags can also filter by brand, developer, publisher, and staff. Use Studio search to find a brand directly. Press and hold a local tag in game details to drag it into order. Use **Rematch** while editing game details to select an entry and update the cover, tags, and metadata. Renaming a game can also sync those fields when a source finds a single new match. |
| Bundled locale emulation and upscaling | Disabled by default. Enable LocaleEmulatorPlus or Magpie real-time scaling as needed in the game configuration. Hover over or focus the settings gear in game details to reveal quick controls for locale emulation, upscaling, automatic backups, and AI analysis. Click the gear to open all settings. |
| Covers and themes | Waifu2x denoises covers in the background and upscales home backgrounds to 4K. Customize themes, light/dark mode, language, and font size. [Cover enhancement](docs/cover-enhancement.md). |
| Home title logos | Automatically match Steam title logos, preferring the current interface language and high-resolution images. Click the logo or text title to choose and save a language and resolution; the text title stays visible if no match is found or loading fails. |
| Font Hook and floating panel | Press **Shift+T** while a library game is in the foreground to adjust fonts, size, width, spacing, and weight. Apply through a SimpleFontHook compatibility build, with optional charset emulation and text mapping. Results depend on the game engine. [Font panel](docs/font-tools.md). |
| Screenshots | **Shift+S to capture → automatically copied to the clipboard → Ctrl+V to paste and share**. Also saves lossless PNGs at captured resolution, supports capture in Magpie mode, and shows the latest screenshot below the game details. |
| Backups | Organize backups by game and save time in a configurable shared folder. Back up multiple save folders, add notes, lock backups, preview restores, and back up after a game exits. Existing backups migrate after validation. Start WebDAV transfers manually. [Backups and cloud storage](docs/cloud-storage.md). Start a WebDAV upload from the save card in game details. GalGear checks the saved connection before creating and uploading a local snapshot. Back up dedicated save folders or selected save files. Use AI search or choose the save location manually in game details. [Save discovery and file backups](docs/save-discovery.md). |
| Patches | **Linked to your library**: select a library game to search and save patches directly in its patch folder. NextMoe hosted downloads require an application key with `moyu:files` permission. Search KunGal and 2DFan, import local patches, automatically extract ZIP / RAR / 7z archives, preview conflicts, and restore backups. 2DFan downloads follow the site's account requirements, and some download servers may require a proxy. NextMoe is recommended for patch downloads: no points required, with direct download links. |
| AI (experimental) | **AI-assisted save path discovery**, story recaps, walkthrough route maps, and CG and audio extraction. Requires your own API token, sends necessary game text, and incurs API costs. Route maps may contain spoilers. [AI settings](docs/ai-settings.md). Recaps and route maps are still being tested; before using AI save discovery for the first time, launch the game and create a save. |
| Browser authorization | Built-in OAuth login for Bangumi and NextMoe; user tokens stay in Windows Credential Manager. [Authorization details](docs/oauth-callback.md). |
| Update notices | Checks GalGear and Skill versions in the background at startup. A new GalGear version prompts you to update now or later. Skill updates appear in Settings. |
| Data import | Supports PotatoVN, ReinaManager, LunaBox, and more. |
| Runtime logs | GalGear records startup, commands, and errors in `logs/` beside the executable. For a blank or unresponsive window, use the logging guide to find the session and any WebView2 failure records. [Logging and troubleshooting](docs/runtime-logs.md). |

<details>
<summary>Detailed feature descriptions and limitations</summary>

### 🎮 Galgame management

Games can stay in different folders; there is no need to move them to use GalGear. Search by name, combine tag filters, sort your library, and use nested favorites folders to organize games you are playing, plan to play, or have finished. A game can belong to multiple favorites folders, with drag-and-drop and batch organization supported.

GalGear records playtime and when you last played. Tracking relies on detecting the game process, so keep GalGear running while you play.

Waifu2x denoises covers in the background and generates denoised 4K home backgrounds, preserving the aspect ratio with a 3840-pixel long edge. The feature is designed with a **laptop RTX 2060** as its minimum hardware target and processes one task at a time in small tiles. Images are replaced only after successful generation, and results are reused for identical covers. See [Cover enhancement](docs/cover-enhancement.md) for deployment and cache details (in Chinese).

The home page looks up Steam title logos in the background, preferring high-resolution images in the current interface language while preserving transparency and aspect ratio. Click a logo or text title to inspect candidates and their actual dimensions, save a selection, or search again. Successfully cached images remain available offline; unmatched games, first-time offline lookups, and loading failures keep the text title. Logos are saved separately from covers and do not change linked game metadata.

### 🏷️ Tag filtering

Filter by tags covering everything from game attributes to voice actors listed in the game's metadata.

### 🔎 Automatic metadata from multiple sources

Choose metadata from **2DFan, VNDB, Bangumi, 月幕Gal, 未萌 NextMoe, and KunGal**, with a different source available for each game. Synopses, developers, staff, and tags are stored locally and can also be edited manually. **Thanks to all these platforms.**

Search for covers separately by name, choose a different cover source, or use a local image without changing the linked game metadata. Click a tag, developer, or staff member in the details to find related games in your library. Cached metadata and your local library remain available offline.

The interface offers pink, white-pink, and white themes, each with Light, Dark, or System mode. System mode automatically follows changes to your operating system’s appearance. You can also adjust the language and font size in Settings.

### 🔤 In-game font Hook and floating panel

Press the default shortcut **Shift+T** with a library game in the foreground to toggle the native Rust floating panel. Choose a system font and adjust height, width, character spacing, line spacing, and weight, with optional vertical metrics, charset emulation, and Japanese glyph or Traditional/Simplified Chinese mapping. The matching x86/x64 Hook is loaded only when you click **Apply to game**, not when you open the panel. Successful settings are saved per game; actual redraw and font results depend on the engine. To change the shortcut, open Settings → Paths & backups → Save backups and bundled tools, then save the card.

Font replacement is based on [SimpleFontHook by SuQiandYing](https://github.com/SuQiandYing/SimpleFontHook). GalGear supplies its own floating panel, IPC, loader, and compatibility patches. The original MIT copyright and permission notices for the upstream Hook and Detours remain intact; these components retain their own licenses. See [Font panel details and limitations](docs/font-tools.md).

### 📸 Game screenshots

Press the default shortcut **Shift+S** in a game and the screenshot is **automatically copied to the clipboard**. Switch to a chat window, document, or image editor that supports pasting images and press **Ctrl+V** to paste and share it directly.

Screenshots are enabled by default. Under **Settings → Paths and backups → Save backups and bundled tools**, you can enable or disable screenshots and change the shortcut, then save using the button at the top right of the card. The shortcut works only while a library game is in the foreground and GalGear is running. Choose another combination if it conflicts with the game's own shortcuts.

Screenshots are also saved as **lossless PNGs at the captured resolution**. For ordinary windows, the capture excludes the standard title bar and borders. With Magpie, it can capture the upscaled image at its actual output resolution. Images are named using UTC time and saved in `screenshots/` inside the game folder.

The **Recent screenshot** card on the game details page shows the latest image, with a button at the top right to open its folder. The preview may be smaller; the PNG on disk retains its original dimensions. If copying to the clipboard fails, the saved image remains available in the screenshot folder.

Windowed or borderless mode is recommended, with the entire game image visible on screen. Exclusive fullscreen, protected content, or third-party overlays may affect capture. Games running as administrator may require a Windows authorization prompt so GalGear can receive the screenshot shortcut.

### ☁️ Cloud backups and save management

GalGear searches for saves in the game folder, AppData, Documents, and other locations. You can also specify locations manually.

After confirming the locations, you can back up multiple save folders, add notes to backups, or lock a backup to protect it from automatic cleanup. Automatic backups after a game exits can be enabled for each game.

A preview is shown before restoring, and the current saves are backed up first. Exit a running game before restoring saves or applying patches.

Save a **WebDAV** connection under **Settings → Cloud storage**, exit the game, and use the cloud upload button on its save card. GalGear checks the connection before backing up and uploading the saves. Download cloud backups from Cloud storage and restore them from the local backup history. When moving between computers, use the same game title on both. If there are multiple save locations, make sure their order matches as well. See [Cloud storage](docs/cloud-storage.md) for connection examples and instructions (in Chinese).

Uploads and downloads must be started manually; background automatic synchronization is not currently available.

### 🧩 Patch search and management

Search for patch resources on **2DFan, KunGal, and NextMoe**, read the original site's instructions, and download available direct links provided by the site. You can also import local patches. Resources requiring login or payment remain subject to the original site's account and access requirements. GalGear uses `fan2d.top` by default for 2DFan. The site supplies the actual file server, and some download servers may require a proxy. When choosing a cover from 2DFan, you can preview the current entry’s main cover.

Select a game directly from your library to search for patches. The patch screenshot under Interface preview uses **ATRI -My Dear Moments-** from the library and shows patch and save results from both sources.

Local ZIP archives can be previewed directly; RAR and 7z archives use the bundled 7-Zip. File conflicts are listed before overwriting, and backups are kept for later restoration. EXE patches use their own installation process.

For extracted patches, place each patch in its own subfolder under `patch/` in the game folder. GalGear lists them on the details page so you can install or switch patches without copying files manually each time.

### 📁 AI-assisted save discovery

GalGear first scans a preset list of possible paths. AI-assisted save discovery supplements this scan. For a new game, launch it and create a save first, then exit and click the AI search button at the top right of the save card.

### 🤖 AI story features (experimental)

An optional **AI story recap** is available. Configure an API token and model for DeepSeek, OpenAI, Qwen, or Kimi under **Settings → AI**, then enable AI analysis in the game's configuration editor. Initial preparation may take some time. Once it finishes, you can view the recap and your current progress on the details page.

An **AI route map** opens a generated map of branches and endings in a separate GalGear window. The interactive map works offline and lets you expand branches, zoom, and pan. Select a route to highlight the choices that lead into it. Open an arrow’s details to read the scenes it connects. When a route requires a prior ending, the guide shows that prerequisite. In the GalGear window, use the locate button to find where your latest save fits on the map when a match is available. Route maps always use DeepSeek, which must be configured separately. The feature analyzes the full dialogue and may reveal later story events and endings.

**CG, audio, and dialogue extraction** requires a configured AI provider and the resource extraction Skill. Hover over or focus the **Extract resources** icon to the right of **Edit** in game details, then choose **Extract CGs** **Extract audio**, or **Extract dialogue**. AI tests a few samples before handing off to a local batch process. Story analysis is optional. Results go under CGs, audios, or dialogues in the game folder, and coverage depends on the resource format. GalGear removes temporary files after it saves the results. [Extraction guide (Chinese)](docs/ai-summary.md#cg音频与台词提取).

During analysis, the notification in the bottom-right corner shows the current stage and remains visible as you switch pages. On Windows, the analysis host and its parsers run in a system sandbox and can read only the game and save files authorized for the current task.

These features are experimental. Save and script support varies by game, and generated summaries and routes may be inaccurate. When enabled, the dialogue, save information, and game metadata needed for analysis are sent to the corresponding AI service. API usage is billed to your own account. See [AI settings](docs/ai-settings.md) and [Story recaps](docs/ai-summary.md) for details (in Chinese).

</details>

## 🖼️ Interface preview

Screenshots are from v0.3.1 (November 5, 2026). Click an image to view the original.

[![GalGear home: recent games, game artwork, and quick launch](assets/readme/home-native.gif)](assets/readme/home-native.gif)

[![GalGear library: game covers, search, tag filters, and sorting](assets/readme/library-native.gif)](assets/readme/library-native.gif)

<details>
<summary>More screenshots: game details and patch management</summary>

[![GalGear ATRI details: launch button, metadata, tags, save management, and patches](assets/readme/detail-native.gif)](assets/readme/detail-native.gif)

[![GalGear patches: ATRI selected from the library, with results from 2DFan and KunGal](assets/readme/patch-native.gif)](assets/readme/patch-native.gif)

</details>

## 🗂️ Data locations

| Data | Location |
| --- | --- |
| Configuration and game list for installed / normal runs | `%APPDATA%/com.galgear.desktop` |
| Configuration and game list in portable mode | `data/` beside the executable, enabled by `portable.flag` in the same folder |
| Save backups | `save-backups/<game title>/<YYYY-MM-DD-HH-mm>/` under the application data folder; change the global folder in Settings → Paths and backups. Multiple backups in one minute receive `-2`, `-3`, etc. |
| Game screenshots | `screenshots/` inside the game folder (original-resolution PNGs) |
| AI preparation files and cache | `.galgear-ai-summary/` inside the game folder |

Keep the application folder, `data/`, `tools/`, the configured global backup folder, and installed `Galgear-GalgameReverse-Skill/` when moving a portable installation. GalGear checks application and Skill versions in the background at startup and shows update notices without installing automatically. Skills are not bundled; install them with Update under Settings → Updates → Skill.

Account tokens, cookies, and cloud storage passwords are stored in the local Windows Credential Manager and must be configured again on another computer. Permanently deleting a library entry removes its details, settings, collection membership, and play history; using it again requires reimporting. Game files, saves, and backups remain on disk. Unavailable games stay in the library, and drive changes trigger a background rescan. For 2DFan, you need to obtain the token and cookies yourself.

## 📌 Usage notes

On Windows, a normal game launch requests administrator permission. For locale-emulated launches, permissions follow the selected LocaleEmulatorPlus profile. On first use of the bundled LocaleEmulatorPlus, GalGear migrates any legacy locale profiles in the same folder. You can also select an external Locale Emulator in Settings.

Permanently deleting a game entry deletes `cover.jpg` in its game folder. Confirming removal of a library also deletes that file for games removed with the library, including existing covers. Games in another library and manually added games keep their covers.

- GalGear manages local EXE games that are already installed. It does not provide games or mount or install disc images.
- Save detection does not support every engine; check the location before making your first backup. LocaleEmulatorPlus and Magpie configuration paths can be changed under **Settings → Paths & backups**. Their behavior also depends on the game and your local environment.
- Resource downloads currently run one at a time, with no support for resuming interrupted downloads.

To report a problem, include the application version, reproduction steps, and error message in [Issues](https://github.com/CbShuiMu/GalGear/issues). Remove personal information when sharing anything related to saves or accounts.

Developer documentation (in Chinese): [Module structure](docs/architecture.md) · [Data source integration](docs/interface-and-data-sources-2026-10-14.md) · [Requirements](docs/requirements.md)

## 🙏 Acknowledgments

GalGear uses the following open-source tools for several of its features. Thanks to their developers and maintainers:

- [SimpleFontHook — SuQiandYing](https://github.com/SuQiandYing/SimpleFontHook): the upstream font Hook implementation, licensed under MIT. The compatibility build preserves its [original notice](docs/licenses/SuQiandYing-MIT.txt).
- [Microsoft Detours](https://github.com/microsoft/Detours): the API interception library used by the Hook, with its [Microsoft MIT license](docs/licenses/Detours-MIT.txt) retained.
- [LocaleEmulatorPlus (LEP) — julixian](https://github.com/julixian/LocaleEmulatorPlus): the bundled locale tool, supporting x86/x64 emulation and propagation across architectures.
- [Locale Emulator (LE)](https://github.com/xupefei/Locale-Emulator): launching games with an emulated locale.
- [Magpie](https://github.com/Blinue/Magpie): real-time game image scaling and upscaling.
- [waifu2x-ncnn-vulkan (waifu2x)](https://github.com/nihui/waifu2x-ncnn-vulkan): cover denoising and home background enhancement.
- [7-Zip](https://github.com/ip7z/7zip): extracting RAR, 7z, and other patch archives.
- [SteamCMD API](https://www.steamcmd.net/) and Steam CDN: Steam metadata lookup and images for home title logos. Game artwork belongs to its respective rights holders.

The MIT licenses for SimpleFontHook and Detours require their copyright and permission notices to accompany copies or substantial portions of the software. Both the installer and portable package include the complete original notices in `tools/font-hook/`. Each tool retains its original license and copyright notices. See [Bundled tools](docs/bundled-tools.txt) for usage notes and upstream source links (in Chinese).

GalGear is available under the [GPL-3.0-only License](LICENSE). Third-party tools, icons, and metadata are subject to their respective licenses and terms of use.
