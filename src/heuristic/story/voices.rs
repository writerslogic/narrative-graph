use std::collections::BTreeSet;

use super::page::{words, Page, Span};
use crate::heuristic::dialogue::quotes::{has_paired_quote_marks, is_quote_mark, QuoteMap};
use crate::heuristic::pack::ENGLISH;
use crate::{
    Thought, TurnEvidence, VoiceEvidence, VoiceMode, VoiceResolution, VoiceRole, VoiceRoleKind,
};

pub(super) fn read(
    page: &Page<'_>,
    turns: &[TurnEvidence],
    thoughts: &[Thought],
    supplied: &BTreeSet<Span>,
) -> Vec<VoiceEvidence> {
    let mut marked = Vec::new();
    for paragraph in &page.paragraphs {
        let raw = page.at(paragraph.span);
        if !raw.contains(|c| is_quote_mark(c) || c == '‘') {
            continue;
        }
        let start = paragraph.span[0];
        for &(a, b) in QuoteMap::scan_in(raw, None, &ENGLISH).ranges() {
            let span = [start + a, start + b];
            let quoted = page.at(span);
            if !has_paired_quote_marks(quoted)
                || !quoted
                    .trim_matches(|c: char| {
                        is_quote_mark(c) || matches!(c, '‘' | '’' | '\'') || c.is_whitespace()
                    })
                    .chars()
                    .any(char::is_alphanumeric)
            {
                continue;
            }
            if let Some(voice) = introduced(page, start, span) {
                marked.push(voice);
            }
        }
    }
    let mut voices = marked;
    let marked_count = voices.len();
    let mut current = 0;
    let mut turns = turns.iter().peekable();
    for line in &page.document.dialogue.lines {
        while voices[..marked_count]
            .get(current)
            .is_some_and(|voice| voice.span[1] <= line.span[0])
        {
            current += 1;
        }
        if voices[..marked_count].get(current).is_some_and(|voice| {
            line.spoken_spans.len() == 1
                && voice.span[0] <= line.spoken_spans[0][0]
                && line.spoken_spans[0][1] <= voice.span[1]
        }) {
            continue;
        }
        let mut roles = Vec::new();
        if let Some(speaker) = &line.speaker {
            let mut role = known(
                VoiceRoleKind::Animator,
                vec![speaker.clone()],
                line.tag_span.unwrap_or(line.span),
            );
            role.supplied = line.supplied;
            roles.push(role);
        }
        while turns.peek().is_some_and(|turn| turn.utterance < line.span) {
            turns.next();
        }
        let addressed = turns
            .next_if(|turn| turn.utterance == line.span)
            .map_or(&[][..], |turn| turn.addressed.as_slice());
        let mut named: Vec<_> = addressed
            .iter()
            .filter(|term| term.named)
            .filter_map(|term| Some((term.character.clone()?, term.span)))
            .collect();
        named.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        named.dedup_by(|a, b| a.0 == b.0);
        if !named.is_empty() {
            let (characters, evidence): (Vec<_>, Vec<_>) = named.into_iter().unzip();
            let offered = line
                .listener
                .as_ref()
                .filter(|_| supplied.contains(&line.span));
            let resolution = match offered {
                Some(listener) if !characters.contains(listener) => VoiceResolution::Ambiguous {
                    alternatives: vec![characters, vec![listener.clone()]],
                },
                _ => VoiceResolution::Known { characters },
            };
            roles.push(VoiceRole {
                kind: VoiceRoleKind::LiveAddressee,
                resolution,
                evidence,
                supplied: offered.is_some(),
            });
        } else if let Some(listener) = &line.listener {
            let mut role = known(
                VoiceRoleKind::LiveAddressee,
                vec![listener.clone()],
                line.span,
            );
            role.supplied = supplied.contains(&line.span);
            roles.push(role);
        }
        voices.push(VoiceEvidence {
            span: line.span,
            mode: VoiceMode::DirectSpeech,
            content: line.spoken_spans.clone(),
            reporting: line.tag_span,
            artifact: None,
            roles,
        });
    }
    voices.extend(thoughts.iter().filter_map(|thought| {
        let cue = thought.cue?;
        Some(VoiceEvidence {
            span: thought.span,
            mode: VoiceMode::IndirectThought,
            content: vec![thought.span],
            reporting: Some(cue),
            artifact: None,
            roles: nonvocal(cue)
                .into_iter()
                .chain([known(
                    VoiceRoleKind::Thinker,
                    vec![thought.character.clone()],
                    cue,
                )])
                .collect(),
        })
    }));
    voices.sort_by_key(|voice| voice.span);
    voices
}

fn known(kind: VoiceRoleKind, characters: Vec<String>, evidence: Span) -> VoiceRole {
    VoiceRole {
        kind,
        resolution: VoiceResolution::Known { characters },
        evidence: vec![evidence],
        supplied: false,
    }
}

fn nonvocal(evidence: Span) -> [VoiceRole; 2] {
    [VoiceRoleKind::Animator, VoiceRoleKind::LiveAddressee].map(|kind| VoiceRole {
        kind,
        resolution: VoiceResolution::NotApplicable,
        evidence: vec![evidence],
        supplied: false,
    })
}

fn introduced(page: &Page<'_>, paragraph_start: usize, span: Span) -> Option<VoiceEvidence> {
    let lead = page.text[paragraph_start..span[0]].trim_end();
    if !lead.ends_with([':', ',']) {
        return None;
    }
    let last = lead
        .rfind(['.', '!', '?', ';', '\n', '”', '"'])
        .map_or(0, |at| {
            at + lead[at..]
                .chars()
                .next()
                .expect("at is within lead")
                .len_utf8()
        });
    let mut tail = words(
        page.text,
        [paragraph_start + last, paragraph_start + lead.len()],
    );
    let mut before = None;
    let mut verb = tail.next()?;
    for next in tail {
        before = Some(verb);
        verb = next;
    }
    let (mode, role, cue_start) = match page.lower(verb).as_ref() {
        "wrote" => (
            VoiceMode::DirectWriting,
            VoiceRoleKind::SourceAuthor,
            verb[0],
        ),
        "thought" => (VoiceMode::DirectThought, VoiceRoleKind::Thinker, verb[0]),
        "aloud" if before.is_some_and(|v| page.at(v).eq_ignore_ascii_case("read")) => {
            (VoiceMode::ReadAloud, VoiceRoleKind::Animator, before?[0])
        }
        _ => return None,
    };
    let at = page
        .document
        .mentions
        .partition_point(|m| m.span[0] < cue_start);
    let from = page
        .document
        .mentions
        .partition_point(|m| m.span[0] < paragraph_start + last);
    let mention = page
        .document
        .mentions
        .get(from..at)?
        .iter()
        .rev()
        .find(|m| {
            page.text
                .get(m.span[1]..cue_start)
                .is_some_and(|gap| gap == " ")
        })?;
    let cue = [mention.span[0], verb[1]];
    let mut roles = vec![known(role, vec![mention.id.clone()], cue)];
    if mode != VoiceMode::ReadAloud {
        roles.extend(nonvocal(cue));
    }
    Some(VoiceEvidence {
        span,
        mode,
        content: vec![span],
        reporting: Some(cue),
        artifact: matches!(mode, VoiceMode::DirectWriting | VoiceMode::ReadAloud).then_some(span),
        roles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze_document, Options};

    #[test]
    fn open_or_empty_quotes_are_not_artifacts() {
        for text in [
            "Nora wrote: “",
            "Nora wrote: “ ”",
            "Nora wrote: “unfinished",
        ] {
            let result = analyze_document(text, &Options::default()).unwrap();
            assert!(!result
                .story
                .voices
                .iter()
                .any(|voice| voice.artifact.is_some()));
        }
    }

    #[test]
    fn an_explicit_frame_distinguishes_actual_speech_thought_and_written_text() {
        let text = "🦊. Nora met Arun. Nora wrote: “I leave at dawn.” Arun read aloud: “It is late.” Nora thought, “I should go.” “Arun, wait,” said Nora.";
        let result = analyze_document(text, &Options::default()).unwrap();
        for turn in result.supported_turns() {
            if let Some(frame) = turn.voice {
                match frame.mode {
                    VoiceMode::DirectThought | VoiceMode::DirectWriting => {
                        assert!(turn.speaker.is_none());
                        assert!(turn.addressees.is_empty());
                    }
                    VoiceMode::ReadAloud => {
                        let actor = frame
                            .roles
                            .iter()
                            .find(|role| role.kind == VoiceRoleKind::Animator)
                            .unwrap();
                        let VoiceResolution::Known { characters } = &actor.resolution else {
                            panic!("reading aloud should identify a single animator")
                        };
                        assert_eq!(turn.speaker, Some(characters[0].as_str()));
                    }
                    _ => {}
                }
            }
        }
        let voices = result.story.voices;
        for (wording, mode, role, identity, tag) in [
            (
                "“I leave at dawn.”",
                VoiceMode::DirectWriting,
                VoiceRoleKind::SourceAuthor,
                "nora",
                "Nora wrote",
            ),
            (
                "“It is late.”",
                VoiceMode::ReadAloud,
                VoiceRoleKind::Animator,
                "arun",
                "Arun read aloud",
            ),
            (
                "“I should go.”",
                VoiceMode::DirectThought,
                VoiceRoleKind::Thinker,
                "nora",
                "Nora thought",
            ),
            (
                "“Arun, wait,”",
                VoiceMode::DirectSpeech,
                VoiceRoleKind::LiveAddressee,
                "arun",
                "said Nora",
            ),
        ] {
            let matching: Vec<_> = voices
                .iter()
                .filter(|voice| voice.content.iter().any(|&[a, b]| &text[a..b] == wording))
                .collect();
            let [voice] = matching.as_slice() else {
                panic!("{wording}: {matching:?}; {voices:?}");
            };
            assert_eq!(voice.mode, mode, "{wording}");
            let [a, b] = voice.reporting.unwrap();
            assert!(text[a..b].contains(tag), "{wording}");
            assert!(
                voice.roles.iter().any(|r| r.kind == role
                    && r.resolution
                        == VoiceResolution::Known {
                            characters: vec![identity.into()]
                        }),
                "{wording}"
            );
        }
    }
}
