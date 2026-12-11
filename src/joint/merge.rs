//! Interrupted-quotation merging as the training data saw it: the reporting-verb rule with the
//! English speech verbs of that build. The reader's own merging has since gained verbs, which
//! would join lines the model never saw joined.

use crate::DialogueLine;

const SPEECH_VERBS: [&str; 49] = [
    "added",
    "adds",
    "answered",
    "answers",
    "asked",
    "asks",
    "began",
    "called",
    "calls",
    "continued",
    "continues",
    "cried",
    "cries",
    "declared",
    "demanded",
    "demands",
    "exclaimed",
    "exclaims",
    "growled",
    "hallooed",
    "inquired",
    "inquires",
    "insisted",
    "interrupted",
    "interrupts",
    "laughed",
    "murmured",
    "muttered",
    "observed",
    "pleaded",
    "pronounced",
    "rejoined",
    "remarked",
    "repeated",
    "replied",
    "replies",
    "resumed",
    "retorted",
    "returned",
    "said",
    "says",
    "screamed",
    "shouted",
    "shouts",
    "snapped",
    "sobbed",
    "urged",
    "whispered",
    "whispers",
];

pub(super) fn merge_interrupted(text: &str, mut lines: Vec<DialogueLine>) -> Vec<DialogueLine> {
    lines.sort_by_key(|line| line.span);
    let mut merged: Vec<DialogueLine> = Vec::with_capacity(lines.len());
    for line in lines {
        match merged.last_mut() {
            Some(previous) if resumes(text, previous, &line) => {
                previous.span[1] = previous.span[1].max(line.span[1]);
                previous.spoken_spans.extend(line.spoken_spans);
                if previous.speaker.is_none() {
                    previous.speaker = line.speaker;
                }
                if previous.listener.is_none() {
                    previous.listener = line.listener;
                }
            }
            _ => merged.push(line),
        }
    }
    merged
}

fn resumes(text: &str, previous: &DialogueLine, next: &DialogueLine) -> bool {
    let agree = match (&previous.speaker, &next.speaker) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let (Some(&[_, end]), Some(&[start, _])) =
        (previous.spoken_spans.last(), next.spoken_spans.first())
    else {
        return false;
    };
    let Some(gap) = text.get(end..start) else {
        return false;
    };
    let narration = gap
        .trim_start_matches(|c: char| {
            c.is_whitespace()
                || is_quote_mark(c)
                || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '—' | '-')
        })
        .trim_end_matches(|c: char| c.is_whitespace() || is_quote_mark(c));
    agree
        && !paragraph_break(gap)
        && narration
            .split(|c: char| !c.is_alphabetic())
            .filter(|word| !word.is_empty())
            .any(|word| {
                SPEECH_VERBS
                    .iter()
                    .any(|verb| word.eq_ignore_ascii_case(verb))
            })
}

/// Whether `gap` holds a blank line.
fn paragraph_break(gap: &str) -> bool {
    let mut segments = gap.split('\n').skip(1);
    let mut between = segments.next();
    for segment in segments {
        if between.is_some_and(|s| s.trim().is_empty()) {
            return true;
        }
        between = Some(segment);
    }
    false
}

fn is_quote_mark(c: char) -> bool {
    matches!(
        c,
        '"' | '\u{201C}'
            | '\u{201E}'
            | '\u{00AB}'
            | '\u{300C}'
            | '\u{201D}'
            | '\u{00BB}'
            | '\u{300D}'
    )
}
