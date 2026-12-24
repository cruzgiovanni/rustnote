<p align="center">
  <img src="assets/icon.png" width="128" height="128" alt="Rustnote icon">
</p>

<h1 align="center">Rustnote</h1>

A quick notepad for macOS, written in Rust. Open it with ⌥S from anywhere, write, and hide it again. Notes are plain Markdown files on your Mac: no account, no sync, no cloud.

Rustnote is built to stay out of the way. It idles at about 30 MB of memory and 0% CPU, and the app is a single 7 MB binary.

## Privacy

**Rustnote collects no data, and your notes never leave your Mac.**

* It works entirely offline: the app never connects to the internet, not even to check for updates.
* No account, no analytics, no tracking and no crash reports.
* Your notes are plain files in [a folder you can open](#your-notes), and the code is open for anyone to check.

Links you ⌘-click, and the **View Releases** button in Settings, open in your browser.

## Install

Rustnote needs a Mac with Apple silicon (M1 or newer) and macOS 11 or newer.

**With curl**

```sh
curl -fsSL https://raw.githubusercontent.com/cruzgiovanni/rustnote/main/scripts/install.sh | sh
```

This puts `Rustnote.app` in `/Applications`, or in `~/Applications` when `/Applications` is not writable. Run the same command again to update.

**With Homebrew**

```sh
brew tap cruzgiovanni/rustnote https://github.com/cruzgiovanni/rustnote
brew trust cruzgiovanni/rustnote
brew install --cask rustnote
```

Homebrew asks you to trust a third-party tap once before it installs from it.

Update with `brew update && brew upgrade --cask rustnote`.

**From a release**

Download `Rustnote.zip` from the [latest release](https://github.com/cruzgiovanni/rustnote/releases/latest), unzip it and drag `Rustnote.app` to Applications. Rustnote is not notarized by Apple, so macOS blocks a downloaded copy the first time: open **System Settings › Privacy & Security** and click **Open Anyway**. The curl and Homebrew installs do not need this step.

## Features

* **Always one keystroke away.** ⌥S shows or hides Rustnote from any app. Closing the window hides it; ⌘Q quits.
* **Markdown, shown with color.** `#`, `##` and `###` headings, `**bold**`, `_italic_` and links are colored as you type, and the file stays plain Markdown.
* **Lists and checklists.** Type `- ` or `* ` for a bullet and `[] ` for a checkbox. Enter continues the list, Tab and ⇧Tab change the level, and a click checks a box.
* **Commands.** Type `/` at the start of a line to list them, then press the number of the one you want, or use the arrows and Enter. The command goes to the first line and works on the whole note:
  * `/math` calculates the lines that end with `=`. Name values with `price = 12` or `price: 12` and use them below.
  * `/sum` adds up the numbers in the note, one per line: `Jaime 43` and `5 bananas` make 48. When a line has more than one number, the last one counts. Dates, times, percentages and headings are left out.
  * `/list` turns every line into a checkbox, including the ones you add later.
* **Notes as cards.** ⌘O shows every note as a card, with search. Pin the notes you use most to keep them first.
* **Find in the note.** ⌘F, then Enter or ⌘G for the next match and ⇧Enter or ⇧⌘G for the previous one.
* **Trash with undo.** ⌘D moves a note to the trash, and a short notice lets you undo it. Trashed notes are erased after a day, or after the time you choose.
* **Picks up where you left off.** Rustnote reopens the last note with the cursor where it was.
* **Native macOS.** Right-click for spelling suggestions and Look Up, a real Settings window, light and dark themes that follow the system, with the theme you choose for each mode.
* **Your own themes.** Import a [theme file](#themes) with your colors.
* **Export.** ⌘E saves the note as Markdown (`.md`) or plain text (`.txt`).

## Shortcuts

| Action | Shortcut | Name in `settings.json` |
| --- | --- | --- |
| Show or hide Rustnote, from anywhere | ⌥S | `toggle_window` |
| New note | ⌘N | `new_note` |
| Move the note to the trash | ⌘D | `delete_note` |
| Previous note | ⌘[ | `previous_note` |
| Next note | ⌘] | `next_note` |
| All notes | ⌘O | `show_notes` |
| Trash | ⇧⌘T | `show_trash` |
| Export the note | ⌘E | `export_note` |
| Settings | ⌘, | `open_settings` |
| Find | ⌘F | |
| Bold, italic | ⌘B, ⌘I | |
| Bigger, smaller text | ⌘+, ⌘- | |
| Open a link | ⌘-click | |

The shortcuts with a name can be changed in Settings or in `settings.json`.

## Settings

⌘, opens Settings. They are saved in `settings.json`, which only needs the values you change:

```json
{
  "theme": "system",
  "light_theme": "papel",
  "dark_theme": "grafite",
  "window_shadow": true,
  "font_size": 14,
  "trash_retention": "1d",
  "delete_immediately": false,
  "keymap": {
    "new_note": "cmd-shift-n"
  }
}
```

* `theme`: `system` follows the macOS appearance, and a theme name keeps that theme in both modes. The built-in themes are `papel`, `areia` and `aquarela` (light) and `grafite`, `noite` and `brasa` (dark).
* `light_theme` and `dark_theme`: the themes `system` uses in Light Mode and in Dark Mode.
* `window_shadow`: `false` removes the shadow around the window.
* `font_size`: 9 to 36. The editor font is Menlo.
* `trash_retention`: how long trashed notes are kept, such as `"12h"`, `"7d"` or `"never"`.
* `delete_immediately`: skip the trash and erase notes right away.
* `keymap`: shortcuts written as `cmd-shift-n`, using `cmd`, `ctrl`, `alt` (or `option`) and `shift`.

A typo, an out-of-range value or an invalid shortcut shows a message that says what is wrong. If you then change something in the Settings window, the file with the mistake is kept as `settings.broken.json`.

## Themes

A theme is a JSON file with a name and nine colors, all of them required:

```json
{
  "name": "oceano",
  "background": "#0B1E2D",
  "text": "#D7E3EA",
  "h1": "#7CC4E8",
  "h2": "#8FD6B5",
  "h3": "#C5B3F0",
  "muted": "#6F8796",
  "cursor": "#FFFFFF",
  "selection": "#1D3B52",
  "result": "#8FD6B5"
}
```

Choose **Import Theme…** in Settings › Appearance to add it. Rustnote copies the file to its `themes` folder, starts using the theme and lists it under Light or Dark, depending on the background. Import a file with the same name to update the theme. **Show Themes Folder** opens the folder, where you can edit or delete your themes; the changes appear the next time you open Settings.

## Your notes

```
~/Library/Application Support/rustnote/
  settings.json
  state.json   pinned notes and the last open note
  notes/       one Markdown file per note
  trash/       trashed notes, until they expire
  themes/      the themes you imported
```

Back up or sync this folder however you like. Uninstalling Rustnote leaves it in place.

## Build from source

You need [rustup](https://rustup.rs) and the Xcode Command Line Tools (`xcode-select --install`). The first build downloads the Rust version set in `rust-toolchain.toml`.

```sh
git clone https://github.com/cruzgiovanni/rustnote
cd rustnote
cargo run --release -p rustnote
cargo test --workspace
```

`scripts/bundle.sh` builds `Rustnote.app`. It uses the compiled icon in `assets/compiled`, so it does not need Xcode.

## Releasing

Raise the version in `app/Cargo.toml` and push it to `main`. The release workflow notices the new version, runs the tests, builds the app, publishes `Rustnote.zip` on GitHub Releases as `v<version>` and updates the Homebrew cask in `Casks/rustnote.rb`. Pushes that keep the version do not release anything.

## Dependency updates

Dependabot checks for updates every morning. A new GPUI release opens one pull request that moves all of its crates together; minor and patch releases of every other crate in `Cargo.lock` arrive grouped in another, and each major release gets its own. A new Rust release opens a pull request that moves `rust-toolchain.toml`, the version that CI, releases and local builds use. The GitHub Actions are checked every Monday. Every pull request runs the CI workflow on a Mac: formatting, clippy, the tests and a full `scripts/bundle.sh` build. Nothing merges on its own, so each update waits for a review.

## Changing the icon

The icon is designed in Icon Composer (`assets/AppIcon.icon`). After changing it, run `scripts/compile-icon.sh` on a Mac with Xcode 26 or newer and commit `assets/compiled`. `assets/icon.png` is the picture at the top of this page; export it again from Icon Composer. Releases fail with a clear message if the icon changed and was not compiled again.

## License

[MIT](LICENSE)
