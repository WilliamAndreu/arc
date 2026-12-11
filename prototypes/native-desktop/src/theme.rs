use eframe::egui::{self, Color32, Frame, Stroke};

pub const CANVAS: Color32 = Color32::from_rgb(17, 19, 25);
pub const FOCUS: Color32 = Color32::from_rgb(170, 189, 255);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(169, 178, 197);
pub const WARNING: Color32 = Color32::from_rgb(242, 196, 128);
pub const NEGATIVE: Color32 = Color32::from_rgb(249, 167, 174);
pub const POSITIVE: Color32 = Color32::from_rgb(145, 219, 180);
pub const ACTIVITY: [Color32; 4] = [
    Color32::from_rgb(44, 49, 62),
    Color32::from_rgb(62, 78, 123),
    Color32::from_rgb(102, 125, 196),
    FOCUS,
];

const CHROME: Color32 = Color32::from_rgb(25, 28, 37);
const FIELD: Color32 = Color32::from_rgb(13, 15, 21);
const CONTROL: Color32 = Color32::from_rgb(36, 41, 54);
const HOVER: Color32 = Color32::from_rgb(48, 57, 78);
const SELECTED: Color32 = Color32::from_rgb(52, 65, 107);
const BORDER: Color32 = Color32::from_rgb(54, 61, 78);
const TEXT: Color32 = Color32::from_rgb(232, 236, 246);

pub fn apply(context: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = CANVAS;
    visuals.window_fill = CHROME;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.extreme_bg_color = FIELD;
    visuals.faint_bg_color = CHROME;
    visuals.weak_text_color = Some(TEXT_MUTED);
    visuals.hyperlink_color = FOCUS;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = NEGATIVE;
    visuals.text_cursor.stroke = Stroke::new(2.0_f32, FOCUS);
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(2.0_f32, FOCUS);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    for (widget, fill, border) in [
        (&mut visuals.widgets.inactive, CONTROL, BORDER),
        (&mut visuals.widgets.hovered, HOVER, FOCUS),
        (&mut visuals.widgets.active, SELECTED, FOCUS),
        (&mut visuals.widgets.open, HOVER, FOCUS),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke.color = border;
        widget.fg_stroke.color = TEXT;
    }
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
