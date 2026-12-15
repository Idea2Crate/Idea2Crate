//! Fixed column widths shared by file and application lists.
use super::Text;
use egui::{Align, Button, Frame, Label, Layout, Response, RichText, Ui, vec2};

pub struct ListColumns([f32; 3]);

impl ListColumns {
    pub const HEADER_HEIGHT: f32 = 24.0;

    pub fn header(ui: &mut Ui, fractions: [f32; 3], titles: [Text; 3]) -> Self {
        let width = (ui.available_width() - ui.spacing().item_spacing.x * 2.0).max(0.0);
        let columns = Self(fractions.map(|fraction| width * fraction));
        Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(5)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, title) in titles.into_iter().enumerate() {
                        columns.cell(
                            ui,
                            index,
                            Self::HEADER_HEIGHT,
                            RichText::new(title.get()).weak(),
                        );
                    }
                });
            });
        columns
    }

    /// Only the name is a button. File lists can draw an icon before it.
    pub fn row(
        &self,
        ui: &mut Ui,
        height: f32,
        selected: bool,
        [name, detail, value]: [&str; 3],
        leading: impl FnOnce(&mut Ui),
    ) -> Response {
        let mut frame = Frame::new().corner_radius(5);
        if selected {
            frame = frame.fill(ui.visuals().selection.bg_fill);
        }
        frame
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let response = ui.allocate_ui(vec2(self.0[0], height), |ui| {
                        leading(ui);
                        ui.add_sized(
                            [ui.available_width(), height],
                            Button::new((name, egui::Atom::grow()))
                                .frame(false)
                                .selected(selected)
                                .truncate(),
                        )
                    });
                    self.cell(ui, 1, height, detail.into());
                    self.cell(ui, 2, height, value.into());
                    response.inner
                })
                .inner
            })
            .inner
    }

    fn cell(&self, ui: &mut Ui, index: usize, height: f32, text: RichText) {
        let layout = if index == 2 {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let size = vec2(self.0[index], height);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_size(size);
            ui.add(Label::new(text).truncate());
        });
    }
}
