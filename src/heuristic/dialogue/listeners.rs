//! Fill a missing listener from turn-taking: the previous speaker in the same exchange.

use crate::types::{Dialogue, DialogueLine, DocumentAnalysis, MentionKind};
use std::collections::{BTreeMap, BTreeSet};

/// Longest stretch of narration between two lines that still counts as one exchange.
const MAX_GAP: usize = 400;
/// More narration sentences than this between two lines is a change of scene.
const MAX_NARRATION_SENTENCES: usize = 1;

/// How likely each line's listener is right, from how sure the speakers around it are. The shares
/// are how often such listeners were right on public fiction.
pub(crate) fn chances(lines: &[DialogueLine]) -> Vec<Option<f32>> {
    let sure = |line: &DialogueLine| line.speaker.as_ref().and(line.confidence).unwrap_or(0.0);
    let start = |i: usize| lines[i].span[0];
    (0..lines.len())
        .map(|i| {
            let listener = lines[i].listener.as_ref()?;
            let answered = (i.saturating_sub(2)..(i + 3).min(lines.len()))
                .filter(|&j| start(j).abs_diff(start(i)) < 1_500)
                .filter(|&j| lines[j].speaker.as_ref() == Some(listener))
                .map(|j| sure(&lines[j]))
                .fold(0.0, f32::max);
            let parties: BTreeSet<_> = (i.saturating_sub(3)..(i + 4).min(lines.len()))
                .filter(|&j| start(j).abs_diff(start(i)) < 2_500)
                .filter_map(|j| lines[j].speaker.as_ref())
                .collect();
            Some(match answered.min(sure(&lines[i])) {
                both if both >= 0.85 && parties.len() == 2 => 0.97,
                both if both >= 0.85 => 0.9,
                both if both >= 0.7 => 0.84,
                both if both >= 0.5 => 0.76,
                _ => 0.6,
            })
        })
        .collect()
}

fn same_exchange(text: &str, before: &DialogueLine, after: &DialogueLine) -> bool {
    let (from, to) = (before.span[1], after.span[0]);
    from <= to
        && to - from <= MAX_GAP
        && text.is_char_boundary(from)
        && text.is_char_boundary(to)
        && text[from..to].matches(['.', '!', '?']).count() <= MAX_NARRATION_SENTENCES
}

/// Fill unattributed lines of a two-person exchange by turn parity.
///
/// A run is a stretch of lines separated only by brief narration. When every known speaker in the
/// run always falls on one parity and the two parties differ, the other lines belong to the other party.
/// With a single known speaker, the other party is the latest name mentioned before the run.
pub(crate) fn fill_speakers_from_alternation(text: &str, document: &mut DocumentAnalysis) {
    let mut lines = std::mem::take(&mut document.dialogue.lines);
    let mut start = 0;
    while start < lines.len() {
        let mut end = start + 1;
        while end < lines.len() && same_exchange(text, &lines[end - 1], &lines[end]) {
            end += 1;
        }
        if end - start >= 2 {
            fill_run(document, &mut lines[start..end]);
        }
        start = end;
    }
    document.dialogue = Dialogue::from_lines(lines);
}

fn fill_run(document: &DocumentAnalysis, run: &mut [DialogueLine]) {
    let mut parity: BTreeMap<String, usize> = BTreeMap::new();
    for (i, line) in run.iter().enumerate() {
        if let Some(speaker) = &line.speaker {
            if *parity.entry(speaker.clone()).or_insert(i % 2) != i % 2 {
                return;
            }
        }
    }
    let mut parties: [Option<String>; 2] = [None, None];
    for (speaker, p) in &parity {
        if parties[*p].replace(speaker.clone()).is_some() {
            return;
        }
    }
    if parties.iter().all(Option::is_some) || parties.iter().all(Option::is_none) {
        if parties.iter().all(Option::is_none) {
            return;
        }
    } else {
        let known = parties.iter().flatten().next().expect("one party is known");
        let missing = usize::from(parties[0].is_some());
        let first = run[0].span[0];
        let other = document
            .mentions
            .iter()
            .filter(|m| {
                m.kind == MentionKind::Name && m.span[1] <= first && first - m.span[1] <= MAX_GAP
            })
            .filter(|m| &m.id != known)
            .max_by_key(|m| m.span[1]);
        let Some(other) = other else { return };
        parties[missing] = Some(other.id.clone());
    }
    for (i, line) in run.iter_mut().enumerate() {
        if line.speaker.is_none() {
            line.speaker = parties[i % 2].clone();
        }
    }
}

pub(crate) fn fill_from_turns(text: &str, document: &mut DocumentAnalysis) {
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
