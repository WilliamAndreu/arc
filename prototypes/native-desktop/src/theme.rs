use eframe::egui::{self, Color32, Frame, Stroke};

pub const CANVAS: Color32 = Color32::from_rgb(15, 20, 24);
pub const FOCUS: Color32 = Color32::from_rgb(145, 226, 202);
const CHROME: Color32 = Color32::from_rgb(28, 37, 43);
const BORDER: Color32 = Color32::from_rgb(62, 77, 85);
const TEXT: Color32 = Color32::from_rgb(229, 236, 239);

pub fn apply(context: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = CANVAS;
    visuals.window_fill = CHROME;
    visuals.extreme_bg_color = Color32::from_rgb(20, 27, 33);
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(42, 83, 80);
    visuals.selection.stroke = Stroke::new(2.0_f32, FOCUS);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(44, 58, 65);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(57, 75, 82);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, FOCUS);
    context.set_visuals(visuals);
    context.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        style.spacing.interact_size.y = 25.0;
    });
}

pub fn chrome() -> Frame {
    Frame::new()
        .fill(CHROME)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(10)
}

pub fn content() -> Frame {
    Frame::new().fill(CANVAS).inner_margin(14)
}
