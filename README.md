<p align="center"><img src="assets/icon.svg" width="104" alt=""></p>
<h1 align="center">Tapeshot</h1>
<p align="center">A small Windows app that names your screenshots the moment you take them.</p>
<p align="center">
  <a href="../../releases/latest"><b>Download for Windows</b></a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/names-dark.png">
  <img src="docs/names-light.png" alt="Three screenshots. Their old names, such as Screenshot 2027-01-01 143012.png, are crossed out. Strips of maroon label tape carry the new ones: YouTube - Rust Tutorial, Notion - Weekly plan, WhatsApp - Meeting moved to Sunday.">
</picture>

Windows saves every screenshot under a date and a number, so a month later you have to open twenty of them to find one. Tapeshot sees what you captured and renames the file right away.

## What it does

<img src="docs/demo.gif" width="400" align="right" alt="A card slides in, prints a name on label tape, and switches to a second name.">

1. You take a screenshot as usual, with `Win + Shift + S` or `Win + Print Screen`.
2. The file gets a proper name in your Screenshots folder.
3. A card slides into the corner and prints the name on a strip of label tape. After a few seconds it leaves.

While the card is there you can:

- **Click the name** to type your own.
- **Undo** to get the original name back.
- Press **Other name** for a second idea.
- **Drag the picture** into a chat or an email.

<br clear="right">

## How it picks a name

It looks at the part you selected and at the window underneath, even if you were working in another one.

| You capture | You get |
|---|---|
| An icon on the desktop | `Box app`, `Photos folder`, `Box and Canva` |
| Most of a window | Its title, tidied up: `Rust Tutorial - YouTube - Google Chrome` becomes `YouTube - Rust Tutorial` |
| A small part of a window | The text inside it: `YouTube - Subscribe` |
| A chat, or an app with no useful title | The line that looks most like a heading: `WhatsApp - Meeting moved to Sunday` |
| Something with no title and no text | The app and the time: `WhatsApp 2027-01-01 14.30` |

It never overwrites a file. A name that is taken gets a number.

## Your list and settings

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/window-dark.png">
  <img src="docs/window-light.png" width="680" alt="The Tapeshot window. Recent screenshots with their new and old names on the left, settings on the right.">
</picture>

Open the window from the icon near the clock. Every rename is listed there and can be undone later. You can also pick the tape colour, choose the corner for the card, add the date to names, watch more folders and start Tapeshot with Windows.

## Install

1. Download the file ending in `-setup.exe` from the [latest release](../../releases/latest).
2. Run it. It needs Windows 10 or 11.

Windows may say "Windows protected your PC", because the installer is not code-signed. Click **More info**, then **Run anyway**.

Closing the window leaves Tapeshot running near the clock. To stop it, right-click its icon there and choose **Quit**.

## Privacy

Everything happens on your PC. There is no account and no tracking, and your pictures are never sent anywhere. Text is read with the recognition built into Windows.

- Long numbers and email addresses found in a picture are left out of names.
- Screenshots of private browsing windows are only called "Private window".
- The list of recent names is kept in `%APPDATA%\cc.osmz.tapeshot`. **Clear list** empties it.

## Good to know

- Only new files with a default screenshot name are renamed. Your other pictures are left alone.
- With `Win + Print Screen` there is no selection, so the name comes from the window in front.
- Tools with their own naming, such as ShareX, are picked up only if their files start with "Screenshot".

Found a screenshot with a silly name? [Open an issue](../../issues) and say what you captured and what you expected.

## Build it yourself

Tapeshot is written in Rust with [Tauri](https://tauri.app). You need [Rust](https://rustup.rs) and Node.js.

```powershell
npx @tauri-apps/cli@2 build
```

The installer lands in `src-tauri/target/release/bundle/nsis`. Run the tests from `src-tauri` with `cargo test`.

The code that picks names is in [`naming.rs`](src-tauri/src/naming.rs). It makes no Windows calls, so it is a good place to start.

## Licence

[MIT](LICENSE), by Osaid Jameel. The typeface is [Rubik](https://github.com/googlefonts/rubik), under the [Open Font License](ui/fonts/OFL.txt).
