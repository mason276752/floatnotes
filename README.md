# FloatNotes

**English** | [繁體中文](README.zh-TW.md)

A SideNotes-inspired floating notes panel for macOS: it sits at the edge of the screen, comes out when you need it, and slides back when you're done.

- **Native window layer in Rust** (tao + objc2 calling AppKit directly), with no Objective‑C or Swift source
- **UI in the system's built-in WKWebView** (wry), with the HTML/CSS/JS compiled into the executable
- About 1.5 MB, and needs no system permissions (no Accessibility, no Screen Recording)

## Features

| | |
|---|---|
| Floating panel | Always on top, on every Space (including over other apps in full screen); no Dock icon, not in ⌘Tab |
| Show | With the pointer against the screen edge (at any height), **swipe inward with two fingers** (left when the panel is on the right); click the small tab on the edge (it brightens when the pointer is over it or against the edge); a global hotkey (default **⌃⌥N**); the menu bar icon |
| Hide | **Swipe outward with two fingers** on the panel (right when the panel is on the right); clicking another app also hides it |
| Width | Drag the handle beside the panel; a single click on the handle hides it |
| Opacity | The "Opacity" slider in Settings sets the whole panel from 30% to 100%, previewed live as you drag |
| Folders | Create, rename, color, reorder by dragging, delete (notes go to the trash and can be restored) |
| Look | Like SideNotes: the top-level folder list is one solid panel with the toolbar as a pill inside it; inside a folder, each note is a card floating on the desktop (transparent between cards) |
| Notes | Eight colors, with the title (the heading line or first line) tinted to match the card; reorder by dragging, move to another folder, duplicate, pin |
| Themes | SideNotes-compatible `.sntheme` themes. Ships with Apptorium's 29 official themes (MIT licensed). Settings → "Color theme" opens a gallery with a live preview of each theme; click one to apply it. "Download" fetches the themes on Apptorium's website that aren't bundled. Drop your own theme onto the panel to install it, or put it in the `themes/` folder; edits to a theme file apply within about 2 seconds. SideNotes' six colors map to red, orange, yellow, green, blue and purple in that order; pink and gray have no match and use the theme's plain card colors |
| Editor modes | **WYSIWYG** (default) or **Markdown source**, switched in Settings, with ⇧⌘M while editing, or with the `Aa｜MD` toolbar button; both modes save the same Markdown |
| WYSIWYG | Typing `- `, `1. `, `[] `, `# `–`###### ` or `> ` at the start of a line turns it into a list, to-do, heading or quote; ```` ```js ```` then Enter makes a code block, `---` then Enter a horizontal rule; typing the closing mark of `` `code` ``, `**bold**`, `*italic*`, `~~strikethrough~~` or `==highlight==` applies it; Tab moves to the next table cell (and adds a row from the last one); pasting from web pages and editors keeps as much formatting as it can |
| Markdown | Full CommonMark + GFM (parsed by [markdown-it](https://github.com/markdown-it/markdown-it)): h1–h6, bold / italic / strikethrough / `code` / ==highlight==, nested lists, **clickable checkboxes**, nested quotes, tables (with alignment), footnotes, horizontal rules, images, links (open in your browser) |
| Code blocks | Line numbers on the left (a wrapped line's number sits on its first row); **one-click copy** at the top right on hover; syntax highlighting for about 37 languages (highlight.js) |
| Images | Paste them (⌘V) or drag them onto the panel |
| Drag and drop | Drop text, images or .txt/.md files on the panel to make a new note |
| Search | Across all folders, multiple keywords, with the folder and matches shown in the results |
| Trash | Restore, delete permanently, empty; the toast after deleting has "Undo" |
| Languages | **Traditional Chinese (default)**, Simplified Chinese, English, Japanese; the menu bar menu, error messages and welcome note follow the language |
| Sync | One of: any **S3-compatible storage** (AWS S3, Cloudflare R2, Backblaze B2, MinIO, Wasabi…) or a **Git repository** (using your existing git credentials), images included; when two devices edit the same note, the older version is kept as a "conflicted copy" instead of being silently overwritten |
| Settings | Language, dark / light / system, color theme, font size, editor mode, side, width, opacity, two-finger swipe at the edge, tab position, hotkey recording, launch at login, sync |
| Data | Autosave, daily backups (14 kept), export as a folder of Markdown files |

### Keyboard

| Keys | Action |
|---|---|
| ⌃⌥N (configurable) | Show / hide the panel |
| ⌘N / ⇧⌘N | New note / new folder |
| ⌘F | Search |
| ⌘, | Settings |
| ↑ ↓ ↩ | Move in a list, open |
| Esc | Stop editing → go up a level → hide the panel |
| ⌘↩ | Stop editing |
| ⇧⌘M | Switch between WYSIWYG and Markdown |
| ⌘B / ⌘I / ⇧⌘X / ⌘E | Bold / italic / strikethrough / inline code |
| ⌘L | Toggle this line's checkbox |
| Tab / ⇧Tab | Indent / outdent list items |
| ⌘⌫ | Delete the note selected with the keyboard |
| ⌘W / ⌘Q | Hide the panel / quit |

In a list, Enter continues with `- `, `1. ` or `- [ ] `; Enter on an empty item ends the list.

### Command line (for Raycast, Alfred, Shortcuts)

```sh
/Applications/FloatNotes.app/Contents/MacOS/floatnotes --toggle   # also --show / --hide / --sync / --quit
```

## Sync

Settings → "Sync" → "Sync with": choose **S3** or **Git** (only one at a time), or Off. Both store the same set of readable files (see below) and merge the same way.

### S3-compatible storage

Choose "S3", fill in the fields, and press "Test connection".

| Service | Endpoint | Region | Path-style |
|---|---|---|---|
| AWS S3 | `https://s3.<region>.amazonaws.com` | e.g. `ap-northeast-1` | Either |
| Cloudflare R2 | `https://<account-id>.r2.cloudflarestorage.com` | `auto` | On |
| Backblaze B2 | `https://s3.<region>.backblazeb2.com` | e.g. `us-west-004` | On |
| MinIO (self-hosted) | `http://<host>:9000` | `us-east-1` | On |

- Permissions needed: `GetObject`, `PutObject` and `DeleteObject` under the prefix, and `ListBucket` on the bucket (limited to the prefix is enough).
- The Secret Access Key is stored in `sync-secret.json` in the data folder (mode 600, readable only by your account). It is never written to the settings file or passed to the UI. The macOS Keychain is no longer used; a secret an older version saved there is moved over on first launch and deleted from the Keychain.
- Notes in the bucket **are plain Markdown files you can read and edit directly**:

  ```text
  <bucket>/<prefix>/
    README.md                       explains this folder
    notes/<folder>/<title>.md       one file per note (images linked relatively to images/)
    trash/<title>.md                notes in the trash
    images/<file name>              images
    manifest.json                   structure only: folder order and colors, note ids, times, content hashes, deletions
  ```

  - **Edit a `.md`** in the S3 console (or any tool) and the next sync brings it into the app; **add a new `.md`** to `notes/<folder>/` and it becomes a new note.
  - **Deleting** a `.md` in the bucket doesn't delete the note (it is uploaded again); delete notes in the app.
  - Changing a note's first line (its title) or moving it to another folder renames its file in the bucket.
  - Only files whose content changed are uploaded, and unchanged notes aren't downloaded again (there's a local cache).
  - The old single-`notes.json` format is converted automatically on the first sync.
- When it syncs: at launch, 8 seconds after you stop editing, on the "Auto sync" interval, and on "Sync now" in Settings or the menu bar.
- Merging: each note follows its latest change (edits, moves, deletions and restores all count); permanent deletions leave a tombstone so other devices delete it too; when both sides changed the same note, the older one is saved as a "(conflicted copy)".
- Write order: changed `.md` files first (`If-Match` the version last seen), then `manifest.json` (`If-Match`); if another device writes at the same moment, it fetches and merges again. Files FloatNotes writes carry `x-amz-meta-floatnotes-sha256`, which tells "another device was halfway through writing" apart from "someone edited this by hand".
- A new device (with only the welcome note) takes the cloud's data on its first sync, without mixing in the welcome note.
- **Content is not separately encrypted** (it travels over HTTPS); use a private bucket.

### Git

Choose "Git" and set:

| Field | Description |
|---|---|
| Notes folder | The folder (a Git repository) that holds the notes; "Choose…" opens a folder picker. It's created and `git init`ed if it doesn't exist |
| Remote URL | e.g. `git@github.com:you/notes.git`; leave it empty to only commit locally (as version history) |
| Branch | `main` by default |

- It uses this Mac's `git` (Homebrew's if present, otherwise the Xcode Command Line Tools') and **your existing credentials** (SSH keys, a credential helper); FloatNotes stores no password. It never stops to ask for a password; an authentication failure is shown as an error.
- The notes folder uses the same layout as S3 (`notes/<folder>/<title>.md`, `images/`, `manifest.json`, `README.md`). **It only reads, writes and commits those files**; nothing else in the repository is touched.
- Each sync fetches the remote branch and brings FloatNotes' files in line with it; **`.md` files you edited by hand in the notes folder but haven't committed** are kept and brought into the app; after merging it writes, runs `git commit` and `git push`. If another device pushed first (the push is rejected), it fetches, merges and pushes again.
- Commits skip git hooks and aren't signed; without a configured `user.email` they use `FloatNotes <floatnotes@localhost>`.
- The notes folder can't overlap FloatNotes' own data folder (so settings and the secret are never committed).

## Building and installing

Needs Rust (stable) and the Xcode Command Line Tools.

```sh
scripts/bundle.sh             # builds dist/FloatNotes.app
scripts/bundle.sh --install   # builds and copies it to /Applications
scripts/bundle.sh --dmg       # also builds dist/FloatNotes-<version>.dmg (drag to Applications to install)
open -a FloatNotes
```

For development:

```sh
cargo run                                   # run it directly
FLOATNOTES_UI_DIR=$PWD/ui cargo run         # read the UI from disk; after changing ui/, press ⌘R in the panel
FLOATNOTES_DATA_DIR=/tmp/fn-test cargo run  # use another data folder and leave your real notes alone
cargo test
```

## Data

`~/Library/Application Support/FloatNotes/`

```
notes.json      all folders, notes and the trash
settings.json   settings (without the secret)
sync-state.json / sync-base.json   sync state and the last synced version (for detecting conflicts)
sync-cache.json                     local cache of the cloud's note files (so they aren't downloaded every time)
images/         pasted or dropped images (referenced in notes as img/<file name>)
backups/        one notes.json per day, 14 kept
themes/         your own SideNotes themes (*.sntheme, JSON; one with a bundled theme's name replaces it)
sync-secret.json  the S3 Secret Access Key (mode 600)
Exports/        exported Markdown
```

"Launch at login" writes a LaunchAgent to `~/Library/LaunchAgents/app.floatnotes.launcher.plist` and deletes it when turned off.

## Architecture

```
src/main.rs     event loop, panel state machine (show/hide/pointer tracking), JS bridge, single instance
src/native.rs   AppKit calls: window level and Spaces behavior, slide animation, screens and pointer, focus handoff
src/storage.rs  saving (atomic writes), settings, images, backups, export, LaunchAgent
src/sync/       mod (sync flow, secret file), s3 (S3 client: its own AWS SigV4, listing, conditional writes), git (Git repository: follow the remote, commit, push), layout (cloud file layout: one .md per note)
src/themes.rs   bundled themes (ui/themes), user themes, downloading themes from Apptorium's website
src/tray.rs     menu bar icon (localized) and the app menu (so ⌘C/⌘V/⌘Z work in the WebView)
build.rs        embeds all of ui/ in the executable (served by path at floatnotes://)
scripts/        bundle.sh (builds the .app; --dmg also builds a .dmg), make-icon.swift (draws the app icon)

ui/                       no framework, no bundler, native ES modules
  index.html
  css/                    base (theme variables), layout, components, notes, markdown, code (code blocks and highlight colors), editor, settings
  js/main.js              entry point: wires up events, handles messages from Rust
  js/bridge.js            JS ⇄ Rust messages
  js/state.js             data, settings, saving, data normalization
  js/i18n.js, locales/    languages (zh-TW default, zh-CN, en, ja)
  js/markdown/            render (Markdown→HTML), serialize (HTML→Markdown), text (plain text / search)
  js/editor/              editor (mounting, toolbar, mode switching), rich (WYSIWYG), source (Markdown source), caret
  js/views/               folders, notes, search, trash, settings, theme gallery
  js/interactions/        clicks / context menus, keyboard, drag and drop, handle, two-finger swipe to hide
  js/actions.js           note and folder operations
  js/sync.js              sync merging (conflicted copies, tombstones)
  js/theme.js             SideNotes theme → CSS
  js/ui/                  context menu, toast
  themes/                 bundled SideNotes themes (Apptorium, MIT)
  vendor/                 markdown-it, markdown-it-mark, markdown-it-footnote (MIT), highlight.js (BSD-3); licenses in vendor/licenses
```

There are two borderless transparent windows: the panel itself, and the small tab on the screen edge while it's hidden. Sliding in and out animates the window's position and alpha together with `NSAnimationContext`. The two-finger swipe at the edge uses an `NSEvent` global scroll monitor (`addGlobalMonitorForEventsMatchingMask`), which only observes and never intercepts, so it needs no Accessibility permission: an inward horizontal scroll while the pointer is against the edge opens the panel. Whether the tab is lit is decided by reading `NSEvent.mouseLocation` every 60 ms while the panel is hidden.

## Known limitations

- macOS only (it relies on AppKit-specific behavior)
- Ad-hoc signed, not notarized: fine if you build it yourself; someone you give the .app to has to right-click → "Open" the first time
- Sync supports only S3-compatible storage or Git (no iCloud); cloud content isn't end-to-end encrypted
- Git sync needs git from the Xcode Command Line Tools or Homebrew, with git credentials already set up
- Exporting to Markdown doesn't copy images
- WYSIWYG covers only what Markdown can express (no underline or text color); other formatting pasted from web pages is dropped
- In WYSIWYG, tables can only have their cells edited and rows added with Tab; to add or remove columns, switch to Markdown mode
- A note edited in WYSIWYG has its Markdown normalized (e.g. blank lines added between paragraphs); it displays the same
- A code block's language can't be changed in WYSIWYG; type ```` ```language ```` when creating it, or switch to Markdown mode

## Credits

The bundled color themes come from Apptorium's [SideNotes-Themes](https://github.com/Apptorium/SideNotes-Themes), used under the MIT license (full text in `ui/themes/LICENSE.txt`). FloatNotes is not affiliated with Apptorium or SideNotes.
