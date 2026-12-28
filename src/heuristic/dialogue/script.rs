//! Speech written as a script: `NAME: words` or `NAME [direction]: words`, one turn per line.

use std::collections::BTreeSet;

use crate::types::{
    CharacterMention, CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis, MentionKind,
};

const MIN_TURNS: usize = 3;
const MIN_SPEAKERS: usize = 2;
const MAX_NAME_WORDS: usize = 4;

struct Turn {
    id: String,
    name: String,
    tag: [usize; 2],
    spoken: [usize; 2],
}

fn name_end(line: &str) -> Option<usize> {
    let mut letters = 0;
    for (i, c) in line.char_indices() {
        match c {
            ':' => return (letters > 0).then_some(i),
            '[' | '(' => return (letters > 0).then(|| line[..i].trim_end().len()),
            c if c.is_uppercase() => letters += 1,
            c if c.is_lowercase() => return None,
            c if c.is_alphanumeric() || " .'\u{2019}-".contains(c) => {}
            _ => return None,
        }
    }
    None
}

const HEADING_WORDS: [&str; 10] = [
    "CHAPTER", "PART", "BOOK", "VOLUME", "SECTION", "ACT", "SCENE", "EPISODE", "CANTO", "STAGE",
];
const NUMBER_WORDS: &str = "ONE TWO THREE FOUR FIVE SIX SEVEN EIGHT NINE TEN ELEVEN TWELVE THIRTEEN FOURTEEN FIFTEEN SIXTEEN SEVENTEEN EIGHTEEN NINETEEN TWENTY THIRTY FORTY FIFTY SIXTY SEVENTY EIGHTY NINETY FIRST";

/// `CHAPTER 1`, `PART TWO`, `ACT IV`: a section heading, not a speaker.
fn is_heading(name: &str) -> bool {
    let mut words = name.split_whitespace();
    let (Some(first), Some(number)) = (words.next(), words.next()) else {
        return false;
    };
    let number = number.trim_end_matches('.');
    HEADING_WORDS.contains(&first)
        && (number.chars().next().is_some_and(|c| c.is_ascii_digit())
            || (!number.is_empty() && number.chars().all(|c| "IVXLCDM".contains(c)))
            || number
                .split('-')
                .all(|part| NUMBER_WORDS.split(' ').any(|word| word == part)))
}

fn id(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

fn turns(text: &str) -> Vec<Turn> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let body = line.trim_end();
        let Some(end) = name_end(body) else { continue };
        let name = body[..end].trim_end();
        if name.split_whitespace().count() > MAX_NAME_WORDS || is_heading(name) {
            continue;
        }
        let Some(colon) = body[end..].find(':').map(|i| end + i) else {
            continue;
        };
        let direction = body[end..colon].trim();
        if !direction.is_empty()
            && (!direction.starts_with(['[', '(']) || !direction.ends_with([']', ')']))
        {
            continue;
        }
        let from = colon + 1 + (body[colon + 1..].len() - body[colon + 1..].trim_start().len());
        if from >= body.len() {
            continue;
        }
        found.push(Turn {
            id: id(name),
            name: name.to_string(),
            tag: [start, start + end],
            spoken: [start + from, start + body.len()],
        });
    }
    let mut speakers: Vec<&str> = found.iter().map(|t| t.id.as_str()).collect();
    speakers.sort_unstable();
    speakers.dedup();
    // A script has someone who speaks more than once; one-off labels are headings or notes.
    if found.len() < MIN_TURNS || speakers.len() < MIN_SPEAKERS || speakers.len() == found.len() {
        found.clear();
    }
    found
}

/// Turns come one per line, so they are ordered and disjoint; any other slice is scanned whole.
struct TurnSpans<'a> {
    turns: &'a [Turn],
    ordered: bool,
}

impl<'a> TurnSpans<'a> {
    fn new(turns: &'a [Turn]) -> Self {
        let ordered = turns.iter().all(|t| t.tag[0] <= t.spoken[1])
            && turns.windows(2).all(|w| w[0].spoken[1] <= w[1].tag[0]);
        Self { turns, ordered }
    }

    /// Whether some turn runs from its tag through its words over all of `[a, b]`.
    fn inside(&self, a: usize, b: usize) -> bool {
        let covers = |t: &Turn| t.tag[0] <= a && b <= t.spoken[1];
        if !self.ordered || b < a {
            return self.turns.iter().any(covers);
        }
        // Every earlier turn ends no later than the last one opening at or before `a` begins.
        let opened = self.turns.partition_point(|t| t.tag[0] <= a);
        opened
            .checked_sub(1)
            .is_some_and(|i| covers(&self.turns[i]))
    }
}

/// Replace whatever the reader found inside script turns with one line per turn.
pub(crate) fn apply(text: &str, document: &mut DocumentAnalysis) {
    let turns = turns(text);
    if turns.is_empty() {
        return;
    }
    let spans = TurnSpans::new(&turns);
    let inside = |a: usize, b: usize| spans.inside(a, b);
    let mut lines: Vec<DialogueLine> = std::mem::take(&mut document.dialogue.lines)
        .into_iter()
        .filter(|l| !inside(l.span[0], l.span[1]))
        .collect();
    document.mentions.retain(|m| !inside(m.span[0], m.span[1]));
    let mut known: BTreeSet<String> = document.characters.iter().map(|c| c.id.clone()).collect();
    let mut listener: Option<String> = None;
    for (n, t) in turns.iter().enumerate() {
        // The listener of a turn is the previous different speaker, as in a two-party exchange.
        // Within a run of one speaker it stays the speaker before the run.
        if let Some(previous) = n.checked_sub(1).map(|p| &turns[p]).filter(|p| p.id != t.id) {
            listener = Some(previous.id.clone());
        }
        lines.push(DialogueLine {
            speaker: Some(t.id.clone()),
            listener: listener.clone(),
            span: t.spoken,
            spoken_spans: vec![t.spoken],
            tag_span: Some(t.tag),
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        });
        document.mentions.push(CharacterMention {
            id: t.id.clone(),
            kind: MentionKind::Name,
            span: t.tag,
            confidence: None,
        });
        if known.insert(t.id.clone()) {
            document.characters.push(CharacterProfile {
                id: t.id.clone(),
                aliases: vec![t.name.clone()],
                gender: None,
                family: Vec::new(),
            });
        }
    }
    lines.sort_by_key(|l| l.span);
    document.mentions.sort_by_key(|m| m.span);
    document.dialogue = Dialogue::from_lines(lines);
}

#[cfg(test)]
mod tests {
    use super::turns;

    #[test]
    fn reads_names_directions_and_ignores_prose() {
        let text = "WARDEN 2ND: We hold until dawn.\n\nMIRA [to the WARDEN]: Then we hold.\nNot a turn: lower case.\nWARDEN 2ND: Agreed.\n";
        let t = turns(text);
        assert_eq!(
            t.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["warden_2nd", "mira", "warden_2nd"]
        );
        assert_eq!(&text[t[1].spoken[0]..t[1].spoken[1]], "Then we hold.");
        assert_eq!(&text[t[0].tag[0]..t[0].tag[1]], "WARDEN 2ND");
    }

    #[test]
    fn one_speaker_or_two_lines_is_not_a_script() {
        assert!(turns("NOTE: remember this.\nNOTE: and this.\nNOTE: and that.\n").is_empty());
        assert!(turns("A: one.\nB: two.\n").is_empty());
    }

    #[test]
    fn section_headings_are_not_a_script() {
        let headings = "CHAPTER 1: THE ARRIVAL\nProse.\nCHAPTER 2: THE STORM\nMore.\nPART ONE: DUSK\nCHAPTER TWENTY-ONE: ASH\nCHAPTER THIRTY: SALT\nACT IV: LATE\n";
        assert!(turns(headings).is_empty());
        assert!(turns("NOTE: a.\nWARNING: b.\nSTORM: c.\n").is_empty());
        let mixed = "MIRA: Hello.\nCHAPTER 2: THE STORM\nBO: Hi.\nMIRA: Again.\n";
        assert_eq!(turns(mixed).len(), 3);
    }

    use super::{apply, id, TurnSpans};
    use crate::types::{
        CharacterMention, CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis, MentionKind,
    };
    use crate::{analyze_document, Options};

    const SCRIPT: &str = "Opening words before any turn.\nMIRA: One.\n\nWARDEN 2ND [aside]: Two words here.\nWARDEN 2ND: Three.\nWARDEN 2ND: Four.\nNote: lower case is prose.\nBO:   Five  \n  \nMIRA: Six\r\nBO: Seven.\nBO: Eight.\nMIRA: Nine.\nTrailing prose with no newline";

    fn blank() -> DocumentAnalysis {
        analyze_document("", &Options::default()).unwrap()
    }

    /// The scans `apply` used before turns were searched by position.
    fn apply_reference(text: &str, document: &mut DocumentAnalysis) {
        let turns = turns(text);
        if turns.is_empty() {
            return;
        }
        let inside = |a: usize, b: usize| turns.iter().any(|t| t.tag[0] <= a && b <= t.spoken[1]);
        let mut lines: Vec<DialogueLine> = std::mem::take(&mut document.dialogue.lines)
            .into_iter()
            .filter(|l| !inside(l.span[0], l.span[1]))
            .collect();
        document.mentions.retain(|m| !inside(m.span[0], m.span[1]));
        for (n, t) in turns.iter().enumerate() {
            let listener = turns[..n]
                .iter()
                .rev()
                .find(|p| p.id != t.id)
                .map(|p| p.id.clone());
            lines.push(DialogueLine {
                speaker: Some(t.id.clone()),
                listener,
                span: t.spoken,
                spoken_spans: vec![t.spoken],
                tag_span: Some(t.tag),
                supplied: false,
                confidence: None,
                listener_confidence: None,
                possible_speakers: Vec::new(),
            });
            document.mentions.push(CharacterMention {
                id: t.id.clone(),
                kind: MentionKind::Name,
                span: t.tag,
                confidence: None,
            });
            if !document.characters.iter().any(|c| c.id == t.id) {
                document.characters.push(CharacterProfile {
                    id: t.id.clone(),
                    aliases: vec![t.name.clone()],
                    gender: None,
                    family: Vec::new(),
                });
            }
        }
        lines.sort_by_key(|l| l.span);
        document.mentions.sort_by_key(|m| m.span);
        document.dialogue = Dialogue::from_lines(lines);
    }

    #[test]
    fn turn_containment_matches_a_scan_for_every_span() {
        for text in [SCRIPT, "A: x\nB: y\nA: z\n", "A: x\nB: y\n"] {
            let found = turns(text);
            let spans = TurnSpans::new(&found);
            assert!(spans.ordered);
            for a in 0..=text.len() + 2 {
                for b in 0..=text.len() + 2 {
                    let scan = found.iter().any(|t| t.tag[0] <= a && b <= t.spoken[1]);
                    assert_eq!(spans.inside(a, b), scan, "{text:?} [{a}, {b}]");
                }
            }
        }
    }

    #[test]
    fn apply_matches_the_scanning_version_on_a_busy_document() {
        let mut document = blank();
        let len = SCRIPT.len();
        for a in (0..len).step_by(3) {
            for width in [0, 1, 4, 9] {
                let b = (a + width).min(len);
                document.dialogue.lines.push(DialogueLine {
                    speaker: (a % 2 == 0).then(|| "someone".to_string()),
                    listener: None,
                    span: [a, b],
                    spoken_spans: vec![[a, b]],
                    tag_span: None,
                    supplied: false,
                    confidence: None,
                    listener_confidence: None,
                    possible_speakers: Vec::new(),
                });
                document.mentions.push(CharacterMention {
                    id: id("Bo"),
                    kind: MentionKind::Name,
                    span: [a, b],
                    confidence: None,
                });
            }
        }
        for known in ["mira", "elsewhere"] {
            document.characters.push(CharacterProfile {
                id: known.to_string(),
                aliases: vec![known.to_string()],
                gender: None,
                family: Vec::new(),
            });
        }
        let mut expected = document.clone();
        apply_reference(SCRIPT, &mut expected);
        apply(SCRIPT, &mut document);
        assert_eq!(format!("{document:?}"), format!("{expected:?}"));
        assert!(document.dialogue.lines.len() > 9);
    }
}

#[cfg(test)]
mod timing {
    use super::apply;
    use crate::types::{CharacterMention, DialogueLine, MentionKind};
    use crate::{analyze_document, Options};

    /// Wall-clock only; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn apply_on_a_long_script_with_one_speaker_runs() {
        for turns in [10_000usize, 20_000, 40_000] {
            let mut text = String::new();
            for i in 0..turns {
                let name = if i < 100 && i % 2 == 1 {
                    "BETA"
                } else {
                    "ALPHA"
                };
                text.push_str(&format!("{name}: line {i}\n"));
            }
            let mut document = analyze_document("", &Options::default()).unwrap();
            let mut at = 0;
            for line in text.split_inclusive('\n') {
                let span = [at + 7, at + line.len() - 1];
                document.dialogue.lines.push(DialogueLine {
                    speaker: None,
                    listener: None,
                    span,
                    spoken_spans: vec![span],
                    tag_span: None,
                    supplied: false,
                    confidence: None,
                    listener_confidence: None,
                    possible_speakers: Vec::new(),
                });
                document.mentions.push(CharacterMention {
                    id: "alpha".to_string(),
                    kind: MentionKind::Name,
                    span: [at, at + 5],
                    confidence: None,
                });
                at += line.len();
            }
            let started = std::time::Instant::now();
            apply(&text, &mut document);
            eprintln!(
                "apply: {turns} turns, {} lines, {:?}",
                document.dialogue.lines.len(),
                started.elapsed()
            );
        }
    }
}
