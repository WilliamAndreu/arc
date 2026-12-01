use eframe::egui;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

const MAX_HIGHLIGHT_BYTES: usize = 64 * 1024;

struct DocumentText {
    path: PathBuf,
    text: String,
}

pub struct HighlightedText {
    document: DocumentText,
    spans: Vec<(Range<usize>, egui::Color32)>,
}

#[derive(Default)]
pub struct SyntaxHighlighting {
    worker: Option<Worker>,
    unavailable: bool,
}

struct Worker {
    request: SyncSender<DocumentText>,
    response: Receiver<HighlightedText>,
    latest: Option<HighlightedText>,
    busy: bool,
}

impl SyntaxHighlighting {
    pub fn update(
        &mut self,
        context: &egui::Context,
        path: &Path,
        text: &str,
    ) -> Option<&HighlightedText> {
        if self.unavailable || text.len() > MAX_HIGHLIGHT_BYTES {
            return None;
        }
        if self.worker.is_none() {
            self.worker = Worker::start(context.clone()).ok();
            self.unavailable = self.worker.is_none();
        }
        let worker = self.worker.as_mut()?;
        match worker.response.try_recv() {
            Ok(result) => {
                worker.latest = Some(result);
                worker.busy = false;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.unavailable = true;
                return None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if let Some(result) = &worker.latest {
            if result.document.path == path && result.document.text == text {
                return (!result.spans.is_empty()).then_some(result);
            }
        }
        if !worker.busy {
            worker.busy = worker
                .request
                .try_send(DocumentText {
                    path: path.to_path_buf(),
                    text: text.to_owned(),
                })
                .is_ok();
        }
        None
    }
}

impl Worker {
    fn start(context: egui::Context) -> std::io::Result<Self> {
        let (request, work) = mpsc::sync_channel::<DocumentText>(1);
        let (result, response) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("editor-syntax".to_owned())
            .spawn(move || {
                let syntaxes = SyntaxSet::load_defaults_newlines();
                let themes = ThemeSet::load_defaults();
                let theme = &themes.themes["base16-eighties.dark"];
                for document in work {
                    let spans = highlight(&document, &syntaxes, theme).unwrap_or_default();
                    if result.send(HighlightedText { document, spans }).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            })?;
        Ok(Self {
            request,
            response,
            latest: None,
            busy: false,
        })
    }
}

type ColorSpans = Vec<(Range<usize>, egui::Color32)>;

fn highlight(
    document: &DocumentText,
    syntaxes: &SyntaxSet,
    theme: &syntect::highlighting::Theme,
) -> Option<ColorSpans> {
    let name = document.path.file_name()?.to_str()?;
    let syntax = syntaxes
        .find_syntax_by_extension(name)
        .or_else(|| syntaxes.find_syntax_by_extension(document.path.extension()?.to_str()?))?;
    let mut formatter = HighlightLines::new(syntax, theme);
    let mut spans = Vec::new();
    let mut offset = 0;
    for line in LinesWithEndings::from(&document.text) {
        for (style, part) in formatter.highlight_line(line, syntaxes).ok()? {
            let end = offset + part.len();
            if offset < end {
                let color = style.foreground;
                spans.push((
                    offset..end,
                    egui::Color32::from_rgb(color.r, color.g, color.b),
                ));
            }
            offset = end;
        }
    }
    (offset == document.text.len()).then_some(spans)
}

pub fn layout(
    ui: &egui::Ui,
    text: &str,
    width: f32,
    syntax: Option<&HighlightedText>,
    found: Option<&Range<usize>>,
) -> std::sync::Arc<egui::Galley> {
    let mut format = egui::TextFormat {
        font_id: egui::TextStyle::Monospace.resolve(ui.style()),
        color: ui.visuals().text_color(),
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let found = found.filter(|range| text.get((*range).clone()).is_some());
    if let Some(syntax) = syntax.filter(|syntax| syntax.document.text == text) {
        for (span, color) in &syntax.spans {
            format.color = *color;
            append_span(
                &mut job,
                text,
                span.clone(),
                found,
                &format,
                ui.visuals().selection.bg_fill,
            );
        }
    } else {
        append_span(
            &mut job,
            text,
            0..text.len(),
            found,
            &format,
            ui.visuals().selection.bg_fill,
        );
    }
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn append_span(
    job: &mut egui::text::LayoutJob,
    text: &str,
    span: Range<usize>,
    found: Option<&Range<usize>>,
    format: &egui::TextFormat,
    match_background: egui::Color32,
) {
    let overlap = found.map(|found| span.start.max(found.start)..span.end.min(found.end));
    if let Some(overlap) = overlap.filter(|range| !range.is_empty()) {
        job.append(&text[span.start..overlap.start], 0.0, format.clone());
        job.append(
            &text[overlap.clone()],
            0.0,
            egui::TextFormat {
                background: match_background,
                color: egui::Color32::from_rgb(240, 245, 251),
                ..format.clone()
            },
        );
        job.append(&text[overlap.end..span.end], 0.0, format.clone());
    } else {
        job.append(&text[span], 0.0, format.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_rust_without_changing_unicode_byte_ranges() {
        let document = DocumentText {
            path: "example.rs".into(),
            text: "fn main() { let value = \"猫\"; }\n".to_owned(),
        };
        let syntaxes = SyntaxSet::load_defaults_newlines();
        let themes = ThemeSet::load_defaults();
        let spans =
            highlight(&document, &syntaxes, &themes.themes["base16-eighties.dark"]).unwrap();
        let rebuilt = spans
            .iter()
            .map(|(range, _)| &document.text[range.clone()])
            .collect::<String>();
        assert_eq!(rebuilt, document.text);
        assert!(spans.iter().any(|(_, color)| *color != spans[0].1));
    }
}
