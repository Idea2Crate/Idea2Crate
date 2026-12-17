#![cfg(target_arch = "wasm32")]

mod files;
mod manager;

pub use files::Files;
pub use manager::Manager;

use eframe::egui::{self, Key, Modifiers, Ui};
use idea2crate_ui::Text;

fn invoked(button: egui::Response, modifiers: Modifiers, key: Key) -> bool {
    let shortcut = egui::KeyboardShortcut::new(modifiers, key);
    idea2crate_virtual_desktop::desktop::tooltip(&button, button.ctx.format_shortcut(&shortcut));
    button.clicked() || button.enabled() && button.ctx.input_mut(|i| i.consume_shortcut(&shortcut))
}

fn search(ui: &mut Ui, query: &mut String) -> bool {
    let remaining = ui.available_size_before_wrap().x;
    if remaining >= 180.0 {
        ui.add_space(remaining - 176.0);
    }
    let id = ui.make_persistent_id("filter");
    let shortcut = egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
    if ui.is_enabled() && ui.input_mut(|i| i.consume_shortcut(&shortcut)) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if ui.is_enabled() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        query.clear();
    }
    let field = Text::Search.tag(
        ui.add(
            egui::TextEdit::singleline(query)
                .id(id)
                .hint_text(Text::Search.get())
                .margin(egui::Margin::symmetric(9, 6))
                .desired_width(168.0),
        )
        .accessible_name(Text::Search.get()),
    );
    idea2crate_virtual_desktop::desktop::tooltip(&field, field.ctx.format_shortcut(&shortcut));
    field.has_focus()
}

fn selection<'a, T, K: Clone + PartialEq>(
    ui: &Ui,
    enabled: bool,
    rows: &[&'a T],
    current: &mut Option<K>,
    key: impl Fn(&T) -> &K,
) -> Option<&'a T> {
    let index = rows
        .iter()
        .position(|row| current.as_ref() == Some(key(row)));
    let selected = if enabled && !rows.is_empty() && ui.input(|i| i.modifiers.is_none()) {
        ui.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                Some(index.map_or(0, |n| (n + 1).min(rows.len() - 1)))
            } else if i.key_pressed(Key::ArrowUp) {
                Some(index.map_or(rows.len() - 1, |n| n.saturating_sub(1)))
            } else {
                index
            }
        })
    } else {
        index
    };
    let row = selected.map(|i| rows[i]);
    if index != selected || row.is_none() {
        *current = row.map(|row| key(row).clone());
    }
    row
}

enum ListAction {
    Open,
    Remove,
}

fn actions(
    ui: &mut Ui,
    count: String,
    editing: bool,
    open: (Text, bool),
    remove: (Text, bool),
) -> Option<ListAction> {
    let mut action = None;
    egui::Panel::bottom("actions")
        .resizable(false)
        .frame(idea2crate_ui::toolbar(ui))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.weak(count);
                ui.separator();
                for ((label, enabled), key, command) in [
                    (open, Key::Enter, ListAction::Open),
                    (remove, Key::Delete, ListAction::Remove),
                ] {
                    let response = label.enabled_button(ui, enabled);
                    idea2crate_virtual_desktop::desktop::tooltip(&response, key.name());
                    if response.clicked()
                        || enabled
                            && !editing
                            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key))
                    {
                        action = Some(command);
                    }
                }
            });
        });
    action
}
