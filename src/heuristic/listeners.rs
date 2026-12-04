//! Fill a missing listener from turn-taking: the previous speaker in the same exchange.

use crate::types::{Dialogue, DocumentAnalysis};

/// Longest stretch of narration between two lines that still counts as one exchange.
const MAX_GAP: usize = 400;
/// More narration sentences than this between two lines is a change of scene.
const MAX_NARRATION_SENTENCES: usize = 1;

pub(super) fn fill_from_turns(text: &str, document: &mut DocumentAnalysis) {
    let mut lines = std::mem::take(&mut document.dialogue.lines);
    for i in 1..lines.len() {
        if lines[i].listener.is_some() {
            continue;
        }
        let Some(speaker) = lines[i].speaker.clone() else {
            continue;
        };
        let (before, rest) = lines.split_at(i);
        let previous = &before[i - 1];
        let gap_start = previous.span[1];
        let gap_end = rest[0].span[0];
        let Some(previous_speaker) = previous.speaker.as_deref() else {
            continue;
        };
        if previous_speaker == speaker
            || gap_end < gap_start
            || gap_end - gap_start > MAX_GAP
            || !text.is_char_boundary(gap_start)
            || !text.is_char_boundary(gap_end)
            || text[gap_start..gap_end].matches(['.', '!', '?']).count() > MAX_NARRATION_SENTENCES
        {
            continue;
        }
        lines[i].listener = Some(previous_speaker.to_string());
    }
    document.dialogue = Dialogue::from_lines(lines);
}
