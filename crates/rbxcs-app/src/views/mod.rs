//! Sayfalar (C# `HomeView`, `PacksView`, `AnimView`, `SettingsView`) ve ortak parçalar.

pub mod anim;
pub mod fonts;
pub mod home;
pub mod packs;
pub mod settings;

use eframe::egui::{self, Key, Ui};

use crate::app::App;
use crate::loc::t;
use crate::ui_kit::{self as k, Btn};

/// egui tuşu → Windows sanal tuş kodu.
pub fn vk_of(key: Key) -> Option<u32> {
    let name = key.name();
    let b = name.as_bytes();
    if b.len() == 1 && b[0].is_ascii_uppercase() {
        return Some(b[0] as u32);
    }
    if b.len() == 1 && b[0].is_ascii_digit() {
        return Some(b[0] as u32);
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x6F + n);
        }
    }
    Some(match name {
        "Up" => 0x26,
        "Down" => 0x28,
        "Left" => 0x25,
        "Right" => 0x27,
        "Space" => 0x20,
        "Enter" => 0x0D,
        "Tab" => 0x09,
        "Backspace" => 0x08,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Minus" => 0xBD,
        "Plus" | "Equals" => 0xBB,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        _ => return None,
    })
}

/// "Tuş Ata" düğmesi: tıklayınca bir sonraki kısayol kombinasyonunu kaydeder (Esc iptal).
#[derive(Default)]
pub struct KeyRec {
    pub recording: bool,
}

impl KeyRec {
    pub fn ui(&mut self, ui: &mut Ui, app: &mut App, allow_bare: bool) -> Option<String> {
        let label = if self.recording { t("quickswitch_press") } else { t("quickswitch_assign") };
        let style = if self.recording { Btn::PrimarySmall } else { Btn::Small };
        let resp = k::button(ui, style, &label);
        if resp.clicked() {
            self.recording = !self.recording;
            return None;
        }
        if !self.recording {
            return None;
        }
        app.recording = true;
        if ui.input(|i| i.pointer.any_pressed()) && !resp.hovered() {
            self.recording = false;
            return None;
        }
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            if let egui::Event::Key { key, pressed: true, modifiers, .. } = ev {
                if key == Key::Escape && !modifiers.ctrl && !modifiers.alt && !modifiers.shift {
                    self.recording = false;
                    return None;
                }
                let Some(vk) = vk_of(key) else { continue };
                if let Some(acc) = rbxcs_native::hotkeys::from_key_event(vk, modifiers.ctrl, modifiers.alt, modifiers.shift, false, allow_bare) {
                    self.recording = false;
                    ui.input_mut(|i| i.events.clear());
                    return Some(acc);
                }
            }
        }
        None
    }
}

/// Simge + metin satırı (C# `Ui.IconLabel`).
pub fn icon_label(ui: &mut Ui, icon: &str, text: egui::RichText, size: f32, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
        crate::icons::paint(ui, icon, r, color);
        ui.label(text);
    });
}
