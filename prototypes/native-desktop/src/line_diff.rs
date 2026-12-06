use gix_imara_diff::{Algorithm, Diff, InternedInput};
use similar::{ChangeTag, DiffableStr};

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

#[cfg(test)]
mod tests {
    use super::*;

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
