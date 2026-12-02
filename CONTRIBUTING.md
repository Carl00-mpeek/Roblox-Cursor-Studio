# Contributing to RBX Cursor Studio

Thanks for your interest in contributing! 🎨

## 🐛 Reporting Bugs

Before opening an issue, please check if it has already been reported.

When reporting a bug, include:
- Your Windows version
- RBX Cursor Studio version (portable or setup)
- Steps to reproduce the issue
- Screenshots if applicable
- Any error messages from the console (if running from source)
- If it involves animated cursors (`.ANI`): the `error.log` file from `%APPDATA%\RBXCursorStudio\`

## 💡 Suggesting Features

Feature requests are welcome! Open an issue and describe:
- What problem the feature would solve
- How you imagine it working

## 🔧 Development Setup

Requirements: [Rust](https://rustup.rs) (stable) on Windows. The app is Windows-only.

```bash
git clone https://github.com/Carl00-mpeek/Roblox-Cursor-Studio.git
cd Roblox-Cursor-Studio
cargo run -p rbxcs-app                    # debug build, starts the app
cargo build --release -p rbxcs-app        # → target/release/rbx-cursor-studio.exe
```

Windows users can also double-click `build.bat`. See [ARCHITECTURE.md](ARCHITECTURE.md) for the crate and folder layout.

### 🧪 Tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

`tests/compat` cross-checks `.rbxcursor` compatibility against the previous version's JavaScript implementation (`tests/compat/reference-js`). Node.js 18+ is needed for that part only:

```bash
node tests/compat/make-fixtures.js . ./fx
cargo run -p rbxcs-core --bin core-tests -- ./fx
node tests/compat/verify-output.js . ./fx
```

### 🎞️ Animated cursors

The animated cursor engine lives in `crates/rbxcs-native/src/anim_engine.rs` (no separate helper exe). If you change the invisible marker values, keep `MARKERS` in `anim_controller.rs` and the `MARKER_*` constants in `anim_engine.rs` in sync. `cargo run -p rbxcs-native --bin anim-demo -- <file.ani>` plays an `.ani` without Roblox.

## 📝 Pull Requests

1. Fork the repository
2. Create a new branch (`git checkout -b feature/my-feature`)
3. Make your changes
4. Test that the app still builds and runs correctly, and that `cargo test --workspace` and `cargo clippy` pass. If you touched the animation engine, try an animated cursor
5. Commit with a clear message describing your change
6. Push to your fork and open a Pull Request

Please keep PRs focused — one feature or fix per PR makes review much easier.

### Code Style

- Keep code readable and consistent with the existing style in the file you're editing
- Comment non-obvious logic, especially anything related to detecting the Roblox client directory
- If you add a new UI string, please provide both English and Turkish translations (both live in `assets/lang.json`)

## 🌍 Translations

The app currently supports English and Turkish. Contributions to add or improve translations are welcome — UI strings are in `assets/lang.json` (embedded into the exe at build time).

## 🚀 Releases (maintainers)

Releases are built by GitHub Actions (`.github/workflows/build.yml`) on a Windows runner, which produces the Setup and Portable exe.

1. Set `version` under `[workspace.package]` in the root `Cargo.toml` (e.g. `6.1.0`) and run `cargo build` once so `Cargo.lock` is updated
2. Push a matching tag: `git tag v6.1.0 && git push origin v6.1.0`
3. The workflow builds both files and attaches them to a GitHub Release, together with `SHA256SUMS.txt`; the SHA-256 checksums are also written into the release notes (the in-app updater verifies them). If the `RBXCS_UPDATE_SIGNING_KEY` repository secret is set, `SHA256SUMS.txt.sig` (Ed25519) is attached too — required once `UPDATE_PUBLIC_KEY` is set in `updates.rs` (see ARCHITECTURE.md → "Güncelleme imzası")

The tag must start with `v` + the `Cargo.toml` version. A suffix such as `_hotfix` or `-beta.1` is fine (`v6.1.0_hotfix`); a different version number (`v6.1.1` while `Cargo.toml` says `6.1.0`) makes the workflow fail on purpose.

To test a build without creating a release, run the workflow manually from the **Actions** tab (**Run workflow**). The exe files are then available as downloadable artifacts only.

## 🌍 Adding a new language

1. In `assets/lang.json`, copy the `"en"` block to a new top-level key (e.g. `"de"`) and translate every value — keep the keys and `{placeholders}` as they are.
2. Add the language to the selector in `crates/rbxcs-app/src/views/settings.rs` (the `language` row) and allow its code in `language()` in `crates/rbxcs-core/src/config.rs`.

Missing keys automatically fall back to Turkish, so a partial translation still works.

## ❓ Questions

If anything is unclear, feel free to open an issue with the `question` label.
