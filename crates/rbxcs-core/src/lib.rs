//! RBX Cursor Studio çekirdeği (C# `RBXCursorStudio/Core`, `Packs`, `Roblox` klasörlerinin
//! Rust karşılığı). Arayüzden bağımsızdır; uygulama ve testler bu crate'i kullanır.
//!
//! Veri klasörü (`%APPDATA%\RBXCursorStudio`), `config.json`, paketler, geçmiş ve
//! `.rbxcursor` biçimi C# / Electron sürümleriyle birebir aynıdır.

pub mod config;
pub mod cursor_manager;
pub mod detector;
pub mod font_manager;
pub mod error;
pub mod json;
pub mod pack_format;
pub mod pack_manager;
pub mod pngzip;
mod win;

pub use error::{Error, Result};
