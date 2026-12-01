use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;

pub fn show(
    ui: &mut egui::Ui,
    repositories: &[PathBuf],
    activity: Option<&[u32; 84]>,
    selected: &mut usize,
) {
    ui.add_space(12.0);
    ui.heading("Home");
    ui.add_space(12.0);
    ui.columns(2, |columns| {
        let projects = &mut columns[0];
        projects.strong("Projects");
        projects.separator();
        if repositories.is_empty() {
            projects.label("Attach a Git repository to begin.");
        }
        for path in repositories {
            projects.strong(path.file_name().unwrap_or_default().to_string_lossy());
            projects.label(path.display().to_string());
            projects.separator();
        }

        let usage = &mut columns[1];
        usage.strong("Assistant activity");
        usage.separator();
        let Some(activity) = activity else {
            usage.label("Loading local session activity…");
            return;
        };
        usage.label(format!(
            "{} sessions started in the last 84 days",
            activity.iter().map(|&n| u64::from(n)).sum::<u64>()
        ));
        egui::ScrollArea::horizontal()
            .id_salt("activity")
            .show(usage, |ui| {
                egui::Grid::new("assistant-days")
                    .spacing([4.0, 4.0])
                    .min_col_width(16.0)
                    .max_col_width(16.0)
                    .min_row_height(16.0)
                    .show(ui, |ui| {
                        for weekday in 0..7 {
                            for week in 0..12 {
                                let index = week * 7 + weekday;
                                let count = activity[index];
                                let days_ago = 83 - index;
                                let description =
                                    format!("{days_ago} days ago, {count} assistant sessions");
                                let fill = match count {
                                    0 => Color32::from_rgb(42, 46, 51),
                                    1 => Color32::from_rgb(53, 99, 87),
                                    2..=4 => Color32::from_rgb(77, 148, 128),
                                    _ => Color32::from_rgb(138, 197, 177),
                                };
                                let mut day =
                                    egui::Button::new(RichText::new("").size(1.0)).fill(fill);
                                if index == *selected {
                                    day = day.stroke(egui::Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgb(188, 211, 224),
                                    ));
                                }
                                let response = ui.add_sized([16.0, 16.0], day);
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        &description,
                                    )
                                });
                                if response.on_hover_text(description).clicked() {
                                    *selected = index;
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        if *selected == 83 {
            usage.label(format!("Today · {} sessions", activity[*selected]));
        } else {
            usage.label(format!(
                "{} days ago · {} sessions",
                83 - *selected,
                activity[*selected]
            ));
        }
        usage.label("Token usage is unavailable for terminal sessions.");
    });
}
