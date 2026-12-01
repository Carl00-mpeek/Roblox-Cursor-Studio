//! RBX Cursor Studio'nun Win32'ye özgü katmanı: katmanlı (saydam, tıklama geçiren) overlay
//! penceresi, animasyonlu imleç motoru ve denetleyicisi, efektler (tıklama sesi, imleç izi),
//! Discord RPC, genel kısayollar, sistem tepsisi, sistem entegrasyonu ve güncellemeler.
//! Yalnızca Windows'ta derlenir.
#![cfg(windows)]

pub mod anim_controller;
pub mod anim_engine;
pub mod click_sound;
pub mod discord;
pub mod hotkeys;
pub mod http;
pub mod system;
pub mod trail;
pub mod tray;
pub mod updates;
pub mod win32;

pub use anim_controller::AnimController;
pub use anim_engine::{AnimEngine, AnimSettings};
pub use hotkeys::HotkeyManager;
pub use tray::TrayIcon;
