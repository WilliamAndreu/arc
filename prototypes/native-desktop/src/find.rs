use eframe::egui;
use std::ops::Range;

#[derive(Default)]
pub struct FindInFile {
    open: bool,
    query: String,
    selected: usize,
}

pub struct Match {
    pub range: Range<usize>,
    pub reveal: bool,
}

impl FindInFile {
    pub fn show(&mut self, ui: &mut egui::Ui, text: &str, focus_requested: bool) -> Option<Match> {
        self.open |= focus_requested;
        if !self.open {
            if ui
                .horizontal(|ui| ui.button("Find in file").clicked())
                .inner
            {
                self.open = true;
                ui.memory_mut(|memory| memory.request_focus(ui.id().with("find-query")));
            }
            return None;
        }

        let query_id = ui.id().with("find-query");
        let mut reveal = focus_requested;
        ui.horizontal_wrapped(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .id(query_id)
                    .hint_text("Find in file")
                    .desired_width(140.0),
            );
            if focus_requested {
                response.request_focus();
            }
            if response.changed() {
                self.selected = 0;
                reveal = true;
            }
            let count = count_matches(text, &self.query);
            self.selected = self.selected.min(count.saturating_sub(1));
            let (previous, next, escape) = if response.has_focus() || response.lost_focus() {
                ui.input_mut(|input| {
                    (
                        input.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter),
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                })
            } else {
                (false, false, false)
            };
            if previous || next {
                response.request_focus();
            }
            let can_navigate = count > 1;
            if ui
                .add_enabled(can_navigate, egui::Button::new("Previous"))
                .clicked()
                || (previous && count > 0)
            {
                self.selected = (self.selected + count - 1) % count;
                reveal = true;
            }
            if ui
                .add_enabled(can_navigate, egui::Button::new("Next"))
                .clicked()
                || (next && count > 0)
            {
                self.selected = (self.selected + 1) % count;
                reveal = true;
            }
            if count > 0 {
                ui.label(format!("{} of {count}", self.selected + 1));
            } else if !self.query.is_empty() {
                ui.label("No matches");
            }
            if ui.button("Close find").clicked() || escape {
                self.open = false;
            }
        });
        if self.open {
            match_range(text, &self.query, self.selected).map(|range| Match { range, reveal })
        } else {
            None
        }
    }

    pub fn layout(
        ui: &egui::Ui,
        text: &str,
        width: f32,
        range: Option<&Range<usize>>,
    ) -> std::sync::Arc<egui::Galley> {
        let format = egui::TextFormat {
            font_id: egui::TextStyle::Monospace.resolve(ui.style()),
            color: ui.visuals().text_color(),
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = width;
        if let Some(range) = range.filter(|range| text.get((*range).clone()).is_some()) {
            job.append(&text[..range.start], 0.0, format.clone());
            job.append(
                &text[range.clone()],
                0.0,
                egui::TextFormat {
                    background: ui.visuals().selection.bg_fill,
                    color: egui::Color32::from_rgb(240, 245, 251),
                    ..format.clone()
                },
            );
            job.append(&text[range.end..], 0.0, format);
        } else {
            job.append(text, 0.0, format);
        }
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }
}

fn count_matches(text: &str, query: &str) -> usize {
    if query.is_empty() {
        0
    } else {
        text.matches(query).count()
    }
}

fn match_range(text: &str, query: &str, selected: usize) -> Option<Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let (start, matched) = text.match_indices(query).nth(selected)?;
    Some(start..start + matched.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_exact_unicode_occurrences() {
        let text = "猫 dog 猫";
        assert_eq!(count_matches(text, "猫"), 2);
        assert_eq!(match_range(text, "猫", 1), Some(8..11));
        assert_eq!(match_range(text, "", 0), None);
        assert_eq!(match_range(text, "DOG", 0), None);
    }
}
