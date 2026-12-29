//! CWE-011: workspace subtitle search with preview-checked batch changes.

use super::{commit_segment_edit, segment_dto, AppService, AppServiceError, SegmentDto};
use el_model::{EditOp, ModelError};
use regex::{Regex, RegexBuilder};
use std::io::{Error, ErrorKind};

fn invalid() -> AppServiceError {
    Error::new(
        ErrorKind::InvalidInput,
        "invalid subtitle query or excessive replacement",
    )
    .into()
}

// TODO(Q-013) The replacement is literal, including dollar signs. Bound expansion
// before allocating output, even for zero-width regular expression matches.
fn replace(
    re: &Regex,
    text: &str,
    replacement: &str,
    budget: &mut usize,
) -> Result<Option<String>, AppServiceError> {
    let mut result = String::new();
    let mut last = 0;
    let mut found = false;
    for hit in re.find_iter(text) {
        *budget = budget.checked_sub(replacement.len()).ok_or_else(invalid)?;
        result.push_str(&text[last..hit.start()]);
        result.push_str(replacement);
        last = hit.end();
        found = true;
    }
    if !found {
        return Ok(None);
    }
    result.push_str(&text[last..]);
    Ok(Some(result))
}

impl AppService {
    /// CWE-011: preview matches, or commit one undo step if all original rows still match.
    ///
    /// # Errors
    /// Reports invalid patterns, outdated previews, missing sessions, or storage errors.
    pub fn search_subtitles(
        &mut self,
        query: &str,
        replacement: &str,
        column: &str,
        pattern: bool,
        expected: Option<&[(String, String, String)]>,
    ) -> Result<Vec<SegmentDto>, AppServiceError> {
        if query.is_empty() || !matches!(column, "text" | "translation" | "both") {
            return Err(invalid());
        }
        let expr = if pattern {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let re = RegexBuilder::new(&expr)
            .size_limit(1_000_000)
            .build()
            .map_err(|_| invalid())?;
        let session = self
            .session
            .as_mut()
            .ok_or(AppServiceError::NoActiveSession)?;
        let rows = session.segments.as_slice();
        let mut matches = Vec::new();
        let mut budget = 8 * 1024 * 1024;
        for (index, row) in rows.iter().enumerate() {
            let text = if column == "translation" {
                None
            } else {
                replace(&re, &row.text, replacement, &mut budget)?
            };
            let translation = if column == "text" {
                None
            } else {
                replace(&re, &row.translation, replacement, &mut budget)?
            };
            if text.is_none() && translation.is_none() {
                continue;
            }
            let mut next = row.clone();
            if let Some(value) = text.filter(|v| v != &row.text) {
                next.needs_text = value.trim().is_empty();
                next.text = value;
                next.words.clear();
            }
            if let Some(value) = translation {
                next.translation = value;
            }
            matches.push((index, next));
        }
        let Some(expected) = expected else {
            return Ok(matches.iter().map(|(_, row)| segment_dto(row)).collect());
        };
        if expected.len() != matches.len()
            || matches
                .iter()
                .zip(expected)
                .any(|((i, _), (id, text, translation))| {
                    let row = &rows[*i];
                    row.id.0.to_string() != *id
                        || row.text != *text
                        || row.translation != *translation
                })
        {
            return Err(ModelError::EditConflict.into());
        }
        let first = matches.first().ok_or_else(invalid)?.0;
        let last = matches.last().ok_or_else(invalid)?.0;
        let removed = rows[first..=last].to_vec();
        let mut inserted = removed.clone();
        for (i, row) in matches {
            inserted[i - first] = row;
        }
        let op = EditOp {
            index: first,
            removed,
            inserted,
        };
        let next = session.segments.apply(&op)?;
        commit_segment_edit(&mut self.storage, session, next, op)
    }
}

#[cfg(test)]
mod tests {
    use crate::{write_16k_wav, AppService};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn cwe_011_preview_replace_undo_and_stale_guard() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let path = dir.path().join("find.wav");
        write_16k_wav(&path, &vec![0.0; 32000])?;
        fs::write(
            path.with_extension("lrc"),
            "[00:00.00]A. A.\n[00:01.00]A1\n",
        )?;
        let mut svc = AppService::new_in_memory(dir.path().join("data"))?;
        let ws = svc.open_media(&path, true)?;
        let id = &ws.segments[0].id;
        let before = svc.edit_subtitle(id, "A. A.", "", "A. A.", "A.译文")?;
        let preview = svc.search_subtitles("A.", "$1", "both", false, None)?;
        assert_eq!(preview.len(), 1);
        assert_eq!(preview[0].text, "$1 $1");
        assert_eq!(preview[0].translation, "$1译文");
        assert!(svc.search_subtitles("[", "", "text", true, None).is_err());
        assert!(svc
            .search_subtitles("A.", "B", "text", true, Some(&[]))
            .is_err());
        let expected: Vec<_> = before
            .iter()
            .map(|s| (s.id.clone(), s.text.clone(), s.translation.clone()))
            .collect();
        let after = svc.search_subtitles("A.", "B", "text", true, Some(&expected))?;
        assert_eq!(after[0].translation, "A.译文");
        assert_eq!(after[1].text, "B");
        assert!(svc
            .search_subtitles("A.", "B", "text", true, Some(&expected))
            .is_err());
        svc.set_segment_selected(id, false)?;
        svc.open_media(&path, true)?;
        let undo = svc.undo_segment_edit()?;
        assert_eq!(undo[0].text, "A. A.");
        assert_eq!(undo[1].text, "A1");
        assert!(!undo[0].selected);
        assert_eq!(svc.redo_segment_edit()?[0].text, "B B");
        Ok(())
    }
}
