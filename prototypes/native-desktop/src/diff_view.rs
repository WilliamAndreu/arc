use eframe::egui::{self, Color32, RichText};
use similar::ChangeTag;
use std::path::Path;

const PAGE_ROWS: usize = 200;
const CONTEXT_LINES: usize = 3;

type Line = (ChangeTag, String);

enum Row<'a> {
    Line(&'a Line),
    Hidden(usize),
}

#[derive(Clone, Copy, Default)]
struct View {
    full: bool,
    page: usize,
}

pub fn show(ui: &mut egui::Ui, path: &Path, diff: &[Line]) {
    let area = egui::ScrollArea::both().id_salt(("diff", path));
    if diff.iter().all(|(tag, _)| *tag == ChangeTag::Equal) {
        area.show(ui, |ui| ui.label("No changes."));
        return;
    }
    if diff.len() <= PAGE_ROWS {
        area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in diff {
                draw_line(ui, line);
            }
        });
        return;
    }

    let rows = compact_rows(diff);
    let pages = rows.len().div_ceil(PAGE_ROWS);
    let id = ui.make_persistent_id(("diff-view", path));
    let mut view = ui.data_mut(|data| data.get_temp::<View>(id).unwrap_or_default());
    let previous_page = view.page;
    let previous_full = view.full;
    view.page = view.page.min(pages - 1);

    ui.horizontal_wrapped(|ui| {
        let mode = match (view.full, pages > 1) {
            (false, _) => "Show all lines",
            (true, false) => "Show context only",
            (true, true) => "Show paged diff",
        };
        if ui.button(mode).clicked() {
            view.full = !view.full;
        }

        if !view.full && pages > 1 {
            let previous = ui.add_enabled(view.page > 0, egui::Button::new("Previous page"));
            let next = ui.add_enabled(view.page + 1 < pages, egui::Button::new("Next page"));
            if previous.clicked() {
                view.page -= 1;
                if view.page == 0 {
                    next.request_focus();
                }
            }
            if next.clicked() {
                view.page += 1;
                if view.page + 1 == pages {
                    previous.request_focus();
                }
            }
            let status = ui.label(format!("Page {} of {pages}", view.page + 1));
            ui.ctx().accesskit_node_builder(status.id, |node| {
                node.set_live(egui::accesskit::Live::Polite);
            });
        }
    });

    let changed = view.page != previous_page || view.full != previous_full;
    let area = if changed {
        ui.data_mut(|data| data.insert_temp(id, view));
        area.scroll_offset(egui::Vec2::ZERO)
    } else {
        area
    };
    area.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if view.full {
            for line in diff {
                draw_line(ui, line);
            }
            return;
        }
        let start = view.page * PAGE_ROWS;
        for row in &rows[start..(start + PAGE_ROWS).min(rows.len())] {
            match row {
                Row::Line(line) => draw_line(ui, line),
                Row::Hidden(count) => {
                    ui.label(format!("{count} unchanged lines hidden"));
                }
            }
        }
    });
}

fn compact_rows(diff: &[Line]) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    let mut runs = diff
        .chunk_by(|left, right| (left.0 == ChangeTag::Equal) == (right.0 == ChangeTag::Equal))
        .enumerate()
        .peekable();

    while let Some((index, run)) = runs.next() {
        if run[0].0 != ChangeTag::Equal || run.len() <= 2 * CONTEXT_LINES {
            rows.extend(run.iter().map(Row::Line));
            continue;
        }
        let leading = if index == 0 { 0 } else { CONTEXT_LINES };
        let trailing = if runs.peek().is_none() {
            0
        } else {
            CONTEXT_LINES
        };
        rows.extend(run[..leading].iter().map(Row::Line));
        rows.push(Row::Hidden(run.len() - leading - trailing));
        rows.extend(run[run.len() - trailing..].iter().map(Row::Line));
    }
    rows
}

fn draw_line(ui: &mut egui::Ui, (tag, text): &Line) {
    let (prefix, color) = match tag {
        ChangeTag::Delete => ("Removed:", Color32::from_rgb(249, 166, 161)),
        ChangeTag::Insert => ("Added:", Color32::from_rgb(151, 224, 182)),
        ChangeTag::Equal => ("", Color32::from_gray(175)),
    };
    let line = text.trim_end_matches(['\r', '\n']);
    ui.label(
        RichText::new(format!("{prefix:<9}{line}"))
            .monospace()
            .color(color),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_rows_preserve_changes_across_page_boundaries() {
        let mut diff = vec![(ChangeTag::Equal, String::new()); 10];
        diff.extend((0..PAGE_ROWS + 1).map(|index| (ChangeTag::Insert, index.to_string())));
        diff.extend(vec![(ChangeTag::Equal, String::new()); 10]);

        let rows = compact_rows(&diff);
        assert!(matches!(rows[0], Row::Hidden(7)));
        assert!(matches!(rows[rows.len() - 1], Row::Hidden(7)));
        let changes: Vec<_> = rows
            .chunks(PAGE_ROWS)
            .flatten()
            .filter_map(|row| match row {
                Row::Line((ChangeTag::Insert, line)) => Some(line.as_str()),
                _ => None,
            })
            .collect();
        let expected: Vec<_> = diff[10..11 + PAGE_ROWS]
            .iter()
            .map(|(_, line)| line.as_str())
            .collect();
        assert_eq!(changes, expected);
    }
}
