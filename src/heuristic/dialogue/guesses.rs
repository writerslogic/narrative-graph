//! Lines the text does not settle: a guess where nobody is likely enough to be named, and the second
//! person where two may be speaking.

use super::resolver::reread::WORTH_NAMING;
use crate::{Dialogue, DocumentAnalysis, PossibleSpeaker};
use std::collections::BTreeSet;

/// A line nobody is named for takes its likeliest speaker from this chance on. On authors the reader
/// never saw, 39% of the guesses above it are right, and 29% of those just below.
const WORTH_GUESSING: f32 = 0.28;
/// The second likeliest speaker is given from this chance on.
const WORTH_MENTIONING: f32 = 0.15;
/// How many people are kept until the last names are settled, when some turn out to be one person.
const KEPT: usize = 4;

pub(in crate::heuristic) fn rounded(chance: f32) -> f32 {
    (chance * 1_000.0).round() / 1_000.0
}

/// The people likeliest to say a line, likeliest first. The last of equals comes first, as it does
/// where the speaker is chosen.
pub(in crate::heuristic) fn likeliest<'a>(
    possible: impl Iterator<Item = (&'a str, f32)>,
) -> Vec<PossibleSpeaker> {
    let mut ranked: Vec<_> = possible.collect();
    ranked.reverse();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.truncate(KEPT);
    ranked
        .into_iter()
        .map(|(speaker, chance)| PossibleSpeaker {
            speaker: speaker.to_string(),
            confidence: rounded(chance),
        })
        .collect()
}

/// Guess at lines without a speaker when `guess` is set, and leave two possible speakers only where
/// the text leaves it open between them. This comes last, so nothing else is read from a guess.
pub(in crate::heuristic) fn finish(document: &mut DocumentAnalysis, guess: bool) {
    let known: BTreeSet<&str> = document.characters.iter().map(|c| c.id.as_str()).collect();
    let Dialogue {
        lines,
        unattributed,
        ..
    } = &mut document.dialogue;
    for line in lines.iter_mut() {
        let mut possible = std::mem::take(&mut line.possible_speakers);
        let unlikely = possible.iter().all(|p| p.confidence < WORTH_NAMING);
        let mut seen = BTreeSet::new();
        possible.retain(|p| {
            known.contains(p.speaker.as_str())
                && line.listener.as_ref() != Some(&p.speaker)
                && seen.insert(p.speaker.clone())
        });
        let Some(first) = possible.first() else {
            continue;
        };
        if guess && unlikely && line.speaker.is_none() && first.confidence >= WORTH_GUESSING {
            line.speaker = Some(first.speaker.clone());
            line.confidence = Some(first.confidence);
            *unattributed -= usize::from(line.listener.is_some());
        }
        possible.truncate(2);
        if line.speaker.as_ref() == Some(&possible[0].speaker)
            && possible
                .get(1)
                .is_some_and(|second| second.confidence >= WORTH_MENTIONING)
        {
            line.possible_speakers = possible;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{finish, likeliest};
    use crate::{CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis};

    /// A line nobody is named for, with these people as its possible speakers.
    fn open_line(possible: &[(&str, f32)], listener: Option<&str>) -> DocumentAnalysis {
        let mut document =
            crate::analyze_document("", &crate::Options::default()).expect("empty text");
        document.characters = ["ann", "ben", "cass"]
            .map(|id| CharacterProfile {
                id: id.into(),
                aliases: vec![id.into()],
                gender: None,
                family: Vec::new(),
            })
            .into();
        document.dialogue = Dialogue::from_lines(vec![DialogueLine {
            speaker: None,
            listener: listener.map(str::to_string),
            span: [0, 5],
            spoken_spans: vec![[0, 5]],
            tag_span: None,
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: likeliest(possible.iter().copied()),
        }]);
        document
    }

    fn finished(possible: &[(&str, f32)], listener: Option<&str>) -> (DialogueLine, usize) {
        let mut document = open_line(possible, listener);
        finish(&mut document, true);
        let unattributed = document.dialogue.unattributed;
        (document.dialogue.lines.remove(0), unattributed)
    }

    #[test]
    fn only_a_likely_enough_person_is_guessed() {
        for (chance, guessed) in [(0.279, false), (0.28, true), (0.349, true), (0.35, false)] {
            let (line, _) = finished(&[("ann", chance)], None);
            assert_eq!(line.speaker.is_some(), guessed, "{chance}");
            assert_eq!(line.is_guess(), guessed, "{chance}");
            assert_eq!(line.confidence, guessed.then_some(chance));
        }
    }

    #[test]
    fn a_guess_is_never_the_listener_and_settles_the_line() {
        let mut document = open_line(&[("ann", 0.32), ("ben", 0.3)], Some("ann"));
        finish(&mut document, true);
        let turn = document.supported_turns().next().unwrap();
        assert!(turn.line.is_guess());
        assert_eq!(turn.speaker, None);
        assert_eq!(turn.addressees, ["ann"]);
        assert!(document.supported_addresses().is_empty());
        let line = turn.line;
        let unattributed = document.dialogue.unattributed;
        assert_eq!(line.speaker.as_deref(), Some("ben"));
        assert!(line.possible_speakers.is_empty());
        assert_eq!(unattributed, 0);
    }

    #[test]
    fn a_second_person_is_given_only_with_a_real_chance() {
        for (second, given) in [(0.149, 0), (0.15, 2)] {
            let (line, _) = finished(&[("ben", second), ("ann", 0.3), ("cass", 0.1)], None);
            assert_eq!(line.speaker.as_deref(), Some("ann"));
            assert_eq!(line.possible_speakers.len(), given, "{second}");
        }
        let (line, _) = finished(&[("ann", 0.2), ("ben", 0.2)], None);
        assert_eq!((line.speaker, line.possible_speakers), (None, Vec::new()));
    }

    #[test]
    fn nobody_unknown_is_guessed() {
        let (line, _) = finished(&[("dora", 0.33), ("ann", 0.2)], None);
        assert_eq!((line.speaker, line.possible_speakers), (None, Vec::new()));
    }
}
