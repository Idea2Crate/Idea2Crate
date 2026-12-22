//! Aligned columns with one selectable, keyboard-accessible button per row.
use super::Text;
use egui::{Align2, Atom, AtomExt, Button, Frame, Label, Response, RichText, Ui, vec2};

pub struct ListColumns([f32; 3]);

impl ListColumns {
    pub const HEADER_HEIGHT: f32 = 28.0;

    pub fn header(ui: &mut Ui, fractions: [f32; 3], titles: [Text; 3]) -> Self {
        let padding = ui.spacing().button_padding.x;
        let width = (ui.available_width() - 2.0 * (padding + ui.spacing().item_spacing.x)).max(0.0);
        let columns = Self(fractions.map(|fraction| width * fraction));
        Frame::new()
            .inner_margin(egui::Margin::symmetric(padding as i8, 0))
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, title) in titles.into_iter().enumerate() {
                        let size = vec2(columns.0[index], Self::HEADER_HEIGHT);
                        ui.allocate_ui_with_layout(
                            size,
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_size(size);
                                ui.add(
                                    Label::new(RichText::new(title.get()).weak().size(12.0))
                                        .truncate(),
                                );
                            },
                        );
                    }
                });
            });
        columns
    }

    pub fn row(
        &self,
        ui: &mut Ui,
        height: f32,
        selected: bool,
        [name, detail, value]: [&str; 3],
        icon: Atom<'_>,
    ) -> Response {
        let cell = |text: &str, column| {
            RichText::new(text)
                .weak()
                .atom_size(vec2(self.0[column], 18.0))
                .atom_align(Align2::LEFT_CENTER)
        };
        let cells = (icon, name, Atom::grow(), cell(detail, 1), cell(value, 2));
        let row = ui.add(
            Button::selectable(selected, cells)
                .min_size(vec2(ui.available_width(), height))
                .gap(ui.spacing().item_spacing.x)
                .truncate(),
        );
        if selected
            && ui
                .input(|i| i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowDown))
        {
            row.scroll_to_me(None);
        }
        row
    }
}
