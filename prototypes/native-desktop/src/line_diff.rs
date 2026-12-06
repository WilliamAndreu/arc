use eframe::egui::{Context, ViewportId};
use gix_imara_diff::{Algorithm, Diff, InternedInput};
use similar::{ChangeTag, DiffableStr};
use std::sync::{mpsc, Arc, Mutex};

pub fn compare(before: &str, after: &str) -> Vec<(ChangeTag, String)> {
    // Keep the existing line boundaries, including lone CR and missing final newlines.
    let before = before.tokenize_lines();
    let after = after.tokenize_lines();
    let mut input = InternedInput::default();
    input.reserve(before.len() as u32, after.len() as u32);
    input.update_before(before.iter().copied());
    input.update_after(after.iter().copied());

    let diff = Diff::compute(Algorithm::Myers, &input);
    let mut rows = Vec::with_capacity(before.len().max(after.len()));
    let mut remaining_start = 0;
    for hunk in diff.hunks() {
        let start = hunk.before.start as usize;
        let end = hunk.before.end as usize;
        rows.extend(
            before[remaining_start..start]
                .iter()
                .map(|&line| (ChangeTag::Equal, line.to_owned())),
        );
        rows.extend(
            before[start..end]
                .iter()
                .map(|&line| (ChangeTag::Delete, line.to_owned())),
        );
        rows.extend(
            after[hunk.after.start as usize..hunk.after.end as usize]
                .iter()
                .map(|&line| (ChangeTag::Insert, line.to_owned())),
        );
        remaining_start = end;
    }
    rows.extend(
        before[remaining_start..]
            .iter()
            .map(|&line| (ChangeTag::Equal, line.to_owned())),
    );
    rows
}

type Rows = Vec<(ChangeTag, String)>;
type Latest<T> = Arc<Mutex<Option<T>>>;

struct Request {
    revision: u64,
    before: String,
    after: String,
}

struct Worker {
    request: Latest<Request>,
    wake: mpsc::SyncSender<()>,
    result: Latest<(u64, Rows)>,
}

pub struct Background {
    context: Context,
    worker: Option<Worker>,
    revision: u64,
    pending: bool,
}

impl Background {
    pub fn new(context: &Context) -> Self {
        Self {
            context: context.clone(),
            worker: None,
            revision: 0,
            pending: false,
        }
    }

    pub fn reset(&mut self) {
        self.revision += 1;
        self.pending = false;
        if let Some(worker) = &self.worker {
            worker.request.lock().unwrap().take();
            worker.result.lock().unwrap().take();
        }
    }

    pub fn update(&mut self, before: &str, after: &str) -> Rows {
        const BACKGROUND_BYTES: usize = 64 * 1024;
        self.reset();
        if before == after {
            return Vec::new();
        }
        if before.len().max(after.len()) < BACKGROUND_BYTES {
            return compare(before, after);
        }
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::start(self.context.clone()));
        let request = Request {
            revision: self.revision,
            before: before.to_owned(),
            after: after.to_owned(),
        };
        *worker.request.lock().unwrap() = Some(request);
        self.pending = match worker.wake.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => true,
            Err(mpsc::TrySendError::Disconnected(())) => false,
        };
        if self.pending {
            Vec::new()
        } else {
            self.worker = None;
            compare(before, after)
        }
    }

    pub fn collect(&mut self, rows: &mut Rows) {
        let Some(worker) = &self.worker else {
            return;
        };
        let latest = worker.result.lock().unwrap().take();
        if let Some((_, result)) =
            latest.filter(|(revision, _)| self.pending && *revision == self.revision)
        {
            *rows = result;
            self.pending = false;
        }
    }

    pub fn pending(&self) -> bool {
        self.pending
    }
}

impl Worker {
    fn start(context: Context) -> Self {
        let request: Latest<Request> = Default::default();
        let result: Latest<(u64, Rows)> = Default::default();
        let (wake, ready) = mpsc::sync_channel(1);
        let work = request.clone();
        let completed = result.clone();
        let _ = std::thread::Builder::new()
            .name("editor-diff".to_owned())
            .spawn(move || {
                while ready.recv().is_ok() {
                    let request = work.lock().unwrap().take();
                    if let Some(request) = request {
                        let rows = compare(&request.before, &request.after);
                        *completed.lock().unwrap() = Some((request.revision, rows));
                        context.request_repaint_of(ViewportId::ROOT);
                    }
                }
            });
        Self {
            request,
            wake,
            result,
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.request.lock().unwrap().take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_updates_replace_queued_requests_and_ignore_stale_results() {
        let context = Context::default();
        let mut background = Background::new(&context);
        let (wake, ready) = mpsc::sync_channel(1);
        background.worker = Some(Worker {
            request: Default::default(),
            wake,
            result: Default::default(),
        });

        let before = "unchanged line\n".repeat(5_000);
        let mut rows = background.update(&before, "first");
        ready.try_recv().unwrap();
        let older = background.revision;
        background.update(&before, "queued");
        background.update(&before, "latest");
        let worker = background.worker.as_ref().unwrap();
        assert_eq!(
            worker.request.lock().unwrap().as_ref().unwrap().after,
            "latest"
        );

        *worker.result.lock().unwrap() = Some((older, compare("", "obsolete")));
        background.collect(&mut rows);
        assert!(rows.is_empty());
        assert!(background.pending());

        let worker = background.worker.as_ref().unwrap();
        *worker.result.lock().unwrap() = Some((background.revision, compare("", "latest")));
        background.collect(&mut rows);
        assert_eq!(rows, vec![(ChangeTag::Insert, "latest".to_owned())]);
        assert!(!background.pending());
    }

    #[test]
    fn aligns_unchanged_lines_in_a_dense_comparison() {
        let before: String = (0..12_500).map(|i| format!("{i:05} original\n")).collect();
        let after: String = (0..12_500)
            .map(|i| {
                format!(
                    "{i:05} {}\n",
                    if i % 2 == 0 { "edited" } else { "original" }
                )
            })
            .collect();
        let changes = compare(&before, &after);
        assert_eq!(changes.len(), 18_750);
        for (index, group) in changes.as_chunks::<3>().0.iter().enumerate() {
            let removed = 2 * index;
            let retained = removed + 1;
            assert_eq!(
                group[0],
                (ChangeTag::Delete, format!("{removed:05} original\n"))
            );
            assert_eq!(
                group[1],
                (ChangeTag::Insert, format!("{removed:05} edited\n"))
            );
            assert_eq!(
                group[2],
                (ChangeTag::Equal, format!("{retained:05} original\n"))
            );
        }
    }

    #[test]
    fn retains_line_endings_and_can_reconstruct_both_versions() {
        for (before, after) in [
            ("", "new\n"),
            ("removed\n", ""),
            ("first\rkeep\r\nlast", "first\nkeep\r\nnew\nlast\n"),
            ("é\nkept", "🦀\nkept"),
        ] {
            let rows = compare(before, after);
            let rebuild = |excluded| {
                rows.iter()
                    .filter(|(tag, _)| *tag != excluded)
                    .map(|(_, line)| line.as_str())
                    .collect::<String>()
            };
            assert_eq!(rebuild(ChangeTag::Insert), before);
            assert_eq!(rebuild(ChangeTag::Delete), after);
        }
    }
}
