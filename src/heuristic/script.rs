//! Speech written as a script: `NAME: words` or `NAME [direction]: words`, one turn per line.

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
        if name.split_whitespace().count() > MAX_NAME_WORDS {
            continue;
        }
        let Some(colon) = body[end..].find(':').map(|i| end + i) else {
            continue;
        };
        // A direction before the colon must be a single bracketed group.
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
    if found.len() < MIN_TURNS || speakers.len() < MIN_SPEAKERS {
        found.clear();
    }
    found
}

/// Replace whatever the reader found inside script turns with one line per turn.
pub(super) fn apply(text: &str, document: &mut DocumentAnalysis) {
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
        // The listener of a turn is the previous different speaker, as in a two-party exchange.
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
        });
        document.mentions.push(CharacterMention {
            id: t.id.clone(),
            kind: MentionKind::Name,
            span: t.tag,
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
}
