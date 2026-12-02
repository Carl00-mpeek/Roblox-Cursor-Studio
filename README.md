# 🎨 RBX Cursor Studio

**Roblox cursor and font changer for Windows.** Make your cursors your own, animate them, recolor them, swap the in-game font, and switch between packs in a second.

<p align="center">
  <a href="README.md">🇬🇧 English</a> •
  <a href="README.tr.md">🇹🇷 Türkçe</a>
</p>

<p align="center">
  <a href="../../releases/latest"><b>⬇️ Download the latest version (7.0.0)</b></a>
</p>

---

## ✨ Features

### 🖱️ Cursors
- Customize every Roblox cursor type (arrow, far arrow, I-beam, mouse-locked…) and apply instantly
- Images are auto-fitted and centered on a 64×64 canvas; smoothing is off so pixel edges stay crisp
- **History:** cursors you save stay in a list and can be reapplied with one click
- **In-context preview:** try your cursors at true size on a mock Roblox screen (HUD, Play button, chat, Shift Lock)

### ✨ Animated cursors (.ani)
- Assign a `.ani` file to each state: **Normal, Click, Text, Shift Lock**
- Click-through, always-on-top overlay with real per-pixel transparency
- Size, speed, FPS (up to 240), auto-center or manual hotspot
- **Preview** any animation on your desktop for 6 seconds, even without Roblox
- Toggle with a hotkey (`Ctrl+Alt+0` by default)

### 🎯 Cursor editor
- Auto-fit + center, center only, reset size, zoom 0.4×–3×, drag to position
- **Outline & shadow**, plus a one-click **accessibility** preset (bold high-contrast outline)
- **Paint / Shift hue** color tools (see below)

### 🌈 Color changer
- Recolor all active cursors at once, or a single cursor in the editor
- **Paint** turns the cursor into the color you pick (white cursors too) while keeping its shading and dark outline
- **Shift hue** rotates the colors of colorful cursors
- 9 preset colors, a custom color picker and a strength slider that blends with the original

### 🔤 Font changer
- Replace Roblox's in-game font with any `.ttf` / `.otf`; **Find fonts** opens Google Fonts
- Keep a font library (add with the button or drag-and-drop)
- Live preview, including Turkish letters and bold text
- Pick a separate font for **bold** text
- Use it **everywhere** or only in the font families you choose (Builder Sans, Gotham, Source Sans Pro…)
- Originals are backed up; **Restore Default** brings Roblox's fonts back; emoji fonts are left alone

### 📦 Packs
- Create as many packs as you like; favorite, tag and search them
- Export as `.rbxcursor` / `.zip`; import with a button or drag-and-drop (one file or many)
- **Share** button: exports the pack and opens a pre-filled GitHub Discussions post
- **Quick switch** with `Ctrl+Alt+1/2/3`, even while Roblox is running

### 🤖 Automation
- **Apply last pack when Roblox starts**
- **Timed / random pack switcher:** every N minutes, random or in order, optionally limited to chosen packs
- **Auto-reinstall:** detects the newest Roblox client and puts your cursors and font back after Roblox updates
- Back up and restore Roblox's original cursors in one click

### 🎆 Effects *(beta)*
- **Cursor trail:** classic, stars, sparkles, smoke, fire, hearts, rainbow, with color and length settings
- **Click sound:** a short sound on every left click while Roblox is focused; use your own sound file and volume

### ⚙️ App & settings
- Settings grouped into **General, Appearance, Effects, Automation**
- Color themes: blue, purple, red, pink, yellow, or **System color** (follows your Windows accent color)
- Custom background with dim / blur, or a plain background
- **Reduce animations** for slower PCs or motion sensitivity
- English / Turkish, switch instantly
- Launch on Windows startup, close to tray
- Built-in update checker (verifies the SHA-256 checksum before installing)
- Back up / restore all settings as a single JSON file
- Discord Rich Presence while Discord is open
- Crash log: if the app closes unexpectedly, details go to `error.log` and you're told on the next start

### 💻 Platform
- Native Windows app written in Rust: a single ~8 MB exe, one process, low RAM and CPU use
- Windows 10/11, nothing else to install (no .NET or other runtime)

---

## 📥 Download

Get both files from the [Releases](../../releases/latest) page:

| File | What it is |
|---|---|
| `RBX Cursor Studio Setup 7.0.0.exe` | Installer. Installs for your user (no admin needed), adds shortcuts, `.rbxcursor` file association and an uninstaller |
| `RBX Cursor Studio Portable 7.0.0.exe` | Single exe. Download and run, no install |

Each release lists the SHA-256 checksum of every file (in the notes and `SHA256SUMS.txt`). Only download from this repository.

---

## ❓ FAQ

**Windows says it "protected your PC"**
The app isn't code-signed yet, so SmartScreen may warn. Click **More info → Run anyway**. The full source code is in this repository.

**The animated cursor doesn't show up**
- Exclusive fullscreen blocks overlays; use windowed or borderless
- Restart Roblox after assigning your first animation
- Use **Preview** on the Animated tab to check that rendering works
- Make sure animation isn't toggled off (`Ctrl+Alt+0`)

**"Roblox font folder not found"**
The font changer relies on Roblox's `content/fonts/families` files. If Roblox changes that layout, the font page can't apply until the app is updated.

---

## ⚠️ Disclaimer

RBX Cursor Studio is an independent, community-made tool, **not affiliated with or endorsed by Roblox Corporation**. It doesn't read Roblox's memory or inject code. It only replaces cursor and font files in your local Roblox folder, and draws animated cursors as a separate overlay with standard Windows APIs. Roblox doesn't officially support modifying game files, so **use it at your own risk**.

---

## 🔧 Building from source

Requires [Rust](https://rustup.rs) (stable) on Windows. You can also double-click `build.bat`.

```bash
git clone https://github.com/Carl00-mpeek/Roblox-Cursor-Studio.git
cd Roblox-Cursor-Studio
cargo build --release -p rbxcs-app
# → target/release/rbx-cursor-studio.exe
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for how the code is organized and [CHANGELOG.md](CHANGELOG.md) for the release history.

---

## ☕ Support

RBX Cursor Studio is free. If you like it, [buy me a coffee](https://buymeacoffee.com/carl00) or leave a ⭐. Bugs or ideas → [open an issue](../../issues).

## 📄 License

[PolyForm Noncommercial License 1.0.0](LICENSE.md). Required Notice: Copyright (c) 2026 Demhat Dayan

Free for personal, educational and noncommercial use. **Commercial use, resale or redistribution for profit is not permitted** without written permission.
