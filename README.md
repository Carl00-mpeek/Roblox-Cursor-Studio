# 🎨 RBX Cursor Studio — Roblox Cursor Changer & Customizer

A lightweight Windows app for customizing Roblox cursors — make them yours, share them with friends, and switch packs in a second.

<p align="center">
  <a href="README.md">🇬🇧 English</a> •
  <a href="README.tr.md">🇹🇷 Türkçe</a>
</p>

## ⚠️ Disclaimer

RBX Cursor Studio is an independent, community-made tool — **not affiliated with or endorsed by Roblox Corporation**. It doesn't read Roblox's memory or inject into its code. It simply replaces cursor image files in your local Roblox folder, and (for animated cursors) draws a separate overlay with standard Windows APIs. Roblox doesn't officially support modifying game files, so **use it at your own risk**.

---

**Current version: 7.0.0**

## 🎬 Demo video

<!-- 👇 Replace YOUR_VIDEO_ID with your video's ID (or paste the full link) -->
[▶️ Watch the demo video](https://www.youtube.com/watch?v=YOUR_VIDEO_ID)

---

## 🆕 What's New in 7.0.0

- **Roblox font changer** — a new **Font** page: keep a font library (add any .ttf/.otf, "Find fonts" opens Google Fonts), preview it live, pick a separate font for bold text, and use it everywhere or only in the font families you choose. Originals are backed up and the font is re-applied after Roblox updates
- **New color changer** — **Paint** turns any cursor into the color you pick (white cursors too) while keeping shading and the dark outline; **Shift hue** rotates colorful cursors; preset colors and a strength slider
- **Cleaner, calmer design** — flat buttons, no divider lines, fewer captions (hover a title for details), sliding dock and page transitions, cursor card buttons that slide out from under "Select"
- **Settings reorganized** into General, Appearance, Effects and Automation; new **System color** theme (follows your Windows accent color), background dim / blur / plain, and **Reduce animations**
- **Safer** — stricter pack names (no more accidental data loss), hardened .ani and image loading
- Crash log: if the app closes unexpectedly, details are written to `error.log` and you're told on the next start

## 🆕 What's New in 6.1.0

- **Rewritten in Rust** — a single self-contained ~8 MB exe; **.NET Framework is no longer needed**, nothing else to install on Windows 10/11
- Same features, same look: packs, animated cursors, editor, trail, click sound, Discord presence, hotkeys and tray all work as before
- Your packs, history and settings carry over automatically; updating via Setup keeps your shortcuts, file association and startup setting
- Sharper on high-DPI screens (per-monitor DPI awareness)

## 🆕 What's New in 6.0.0

- **Rewritten from scratch as a native Windows app** (.NET Framework 4.8 / WPF) instead of Electron — one process, a single ~3 MB exe, far lower RAM and CPU use
- **No more Node.js, npm or C++ compiler** — animated cursors, click sound and Discord presence are built in
- Roblox detection no longer launches PowerShell every 5 seconds; the cursor trail only redraws the small area it covers
- Classic (non-alpha) `.ani` cursors now render correctly; fixed a freeze when applying an animated pack with the animation turned on
- All your packs, history and settings carry over automatically — same data folder and `.rbxcursor` format

## 🆕 What's New in 5.0.0

### 🖥️ Window
- **Close to tray** — new toggle in **Settings › General**: the ✕ button minimizes the app to the system tray instead of quitting. Shortcuts, the pack switcher and other automation keep running; click the tray icon to reopen, or use *Quit* in its menu.

### 🎨 Themes
- **Color themes** — pick the app's accent color from **Settings › General**: blue, purple, red, pink or yellow. The choice is remembered.

### 📦 Packs
- **Favorites, tags and search** — star your best packs (they float to the top), add tags, filter by name or tag
- **Share** button — exports the pack and opens a pre-filled GitHub Discussions post

### 🤖 Automation & Effects (new Settings tab)
- **Apply last pack when Roblox starts**
- **Timed / random pack switcher** — every N minutes, random or in order, optionally limited to chosen packs
- **Cursor trail** *(beta)* — effects behind your cursor: classic, stars, sparkles, smoke, fire, hearts, rainbow (color + length)
- **Click sound** *(beta)* — short sound on every left click while Roblox is focused
- **Discord Rich Presence** — shows “RBX Cursor Studio” on your Discord profile automatically while Discord is open (turn it off in Discord › Settings › Activity Privacy)
- **Release notes viewer** and **settings backup / restore** (one JSON file)
- 
## ✨ Features

### 🖱️ Cursor customization
Customize every Roblox cursor type (arrow, far arrow, I-beam, mouse-locked…) and apply instantly. Images are auto-fitted and centered on a 64×64 canvas, with smoothing off so pixel edges stay crisp.

### ✨ Animated cursors (.ANI)
> Automatic state detection uses heuristics and may occasionally misjudge in some games. [Open an issue](../../issues) if something feels off.

- Assign a `.ani` per state — **Normal, Click, Text, Shift Lock**
- Drawn by a small native helper: click-through, always-on-top, real per-pixel alpha
- Size, speed, and FPS (up to 240), auto-center or manual hotspot
- Adjustable mouse-follow interval · live status badges when a state is active
- **Preview** any animation on your desktop for 6 seconds — even without Roblox
- Toggle everything with a hotkey (`Ctrl+Alt+0` by default)

> Restart Roblox after assigning your first animation so it picks up the updated cursor files.

### 🎯 Built-in cursor editor
Auto-Fit + Center, Center Only, Reset Size · zoom 0.4x–3x · drag to position · Colorize with a hue slider · one-click Color Variations. Built for quick experiments without leaving the app.

### 📦 Cursor packs
Create and manage as many packs as you like. Export as `.rbxcursor` / `.zip`, import via button or drag-and-drop (one file or many). **Quick Pack Switching** (`Ctrl+Alt+1/2/3`) works even while Roblox is running.

### 🕓 History
Cursors you’ve saved stick around in History — reapply anytime with one click.

### 🖼️ In-Context Preview
Try cursors at true size on a mock Roblox-style scene: HUD, Play button, chat box, and Shift Lock included.

### 🔄 Roblox update handling
Detects the newest Roblox client folder. With Auto-Reinstall on, your saved cursors come back after Roblox updates. Back up and restore originals in one click.

### 🔤 Roblox font changer
Replace the in-game font with any .ttf or .otf from the new **Font** page ("Find fonts" opens Google Fonts): keep a small font library, preview it live (including Turkish letters), pick a separate font for bold text, and use it everywhere or only in the font families you choose. Originals are backed up, emoji fonts are left alone, "Restore Default" brings Roblox's fonts back, and with Auto-Reinstall on the font is re-applied after Roblox updates.

### 🌈 Color changer
Recolor every active cursor at once, or one cursor in the editor. **Paint** turns the cursor into the color you pick (white cursors too) while keeping its shading and dark outline; **Shift hue** rotates the colors of colorful cursors. A strength slider blends with the original.

### 🎬 Personalization & ⚙️ Settings
Swap the app background, pick a color theme (blue, purple, red, pink, yellow), switch English / Turkish instantly, launch on Windows startup, minimize to the tray on close, all from Settings, now grouped into General, Appearance, Effects and Automation tabs.

### 💻 Platform
A small Setup installer or a single ~8 MB portable exe. Native Windows app written in Rust with no runtime dependencies: one process, low RAM and CPU use. The animated cursor engine runs inside the app and only while it's needed. Source is public under a noncommercial license.

---

## 📥 Download

- **Setup** — `RBX Cursor Studio Setup <version>.exe`: installs for your user (no admin needed), adds Start menu / desktop shortcuts, `.rbxcursor` file association and an uninstaller  
- **Portable** — `RBX Cursor Studio Portable <version>.exe`: just download and run, no install needed  
- Requires Windows 10/11 — nothing else to install (no .NET or other runtime)  
- Your packs, history and settings from older versions are picked up automatically  
- Every release lists the SHA-256 checksum of each file (in the notes and `SHA256SUMS.txt`); the built-in updater checks it before running an update  

> Always grab the latest build from the [Releases](../../releases) page — only download from this repository.

### ❓ Windows says it “protected your PC”
The app isn’t code-signed yet, so SmartScreen may warn until enough people have run it — that alone doesn’t mean malware. Click **More info → Run anyway**. The full source code is public in this repository.

### ❓ Animated cursor doesn’t show up
- Exclusive fullscreen blocks overlays (same as Discord/Steam) — use windowed or borderless  
- Restart Roblox after your first animation assignment  
- Use **Preview** on the Animated tab to confirm rendering works  
- Make sure animation isn’t toggled off (`Ctrl+Alt+0` by default)

---

## 🔧 Building from source

**Requirements:** [Rust](https://rustup.rs) (stable) on Windows. Windows users can simply double-click `build.bat`.

```bash
git clone https://github.com/Carl00-mpeek/Roblox-Cursor-Studio.git
cd Roblox-Cursor-Studio
cargo build --release -p rbxcs-app
# → target/release/rbx-cursor-studio.exe
```

Pushing a `v*` tag (e.g. `v7.0.0`, matching `version` in the root `Cargo.toml`) makes GitHub Actions build the exe and attach it to a Release. See [ARCHITECTURE.md](ARCHITECTURE.md) for how the code is organised.

---

### ✍️ Code signing (optional)
The app isn't signed yet. Once you own a code-signing certificate, sign the built exe with `signtool sign /f certificate.pfx /p <password> /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 RBXCursorStudio.exe` (in GitHub Actions, keep the certificate and password as repository secrets).

## ☕ Support the project

RBX Cursor Studio is free. Your support helps keep updates and new features coming.

[☕ Buy me a coffee](https://buymeacoffee.com/carl00)

---

## 📄 License

Licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE.md).  
Required Notice: Copyright (c) 2026 Demhat Dayan

Free for personal, educational, and noncommercial use. **Commercial use, resale, or redistribution for profit is not permitted** without written permission.

---

💬 Liked it? A star helps a lot. Bugs or ideas → open an issue.  
Have fun, and make those cursors yours! 🖱️✨
