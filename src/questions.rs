//! Questions about the speakers the text leaves uncertain, for any reader that can weigh a whole
//! scene: a language model on the user's machine, a service, or a person.
//!
//! The answers come back as [`ResolvedSpeaker`] evidence. Reading the text again with them in a
//! [`Context`](crate::heuristic::Context) gives the refined result.

use crate::types::{DocumentAnalysis, ResolvedSpeaker};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Lines asked about together.
const LINES: usize = 10;
/// The longest stretch of text between the first and the last of them, in bytes.
const STRETCH: usize = 9_000;
const BEFORE: usize = 1_800;
const AFTER: usize = 500;
/// People offered as answers.
const PEOPLE: usize = 14;

/// A passage with lines whose speakers are uncertain, and the people who might say them.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct SpeakerQuestion {
    /// Byte range of the passage to read.
    pub passage: [usize; 2],
    /// The passage's spoken lines in order, numbered from one in the prompt.
    pub lines: Vec<AskedLine>,
    /// The possible speakers, lettered from A in the prompt.
    pub people: Vec<AskedPerson>,
}

/// One spoken line of a [`SpeakerQuestion`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct AskedLine {
    /// Byte range of the line's first quotation.
    pub quote: [usize; 2],
    /// The position in `people` of a speaker that is already certain.
    pub known: Option<usize>,
}

/// A possible answer to a [`SpeakerQuestion`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct AskedPerson {
    pub id: String,
    pub name: String,
}

impl DocumentAnalysis {
    /// Ask about every line whose speaker is missing or less certain than `certain`, such as 0.85.
    /// `text` is the text this analysis was read from. Questions come in reading order and share no
    /// lines, so they can be answered in any order, or only in part.
    pub fn speaker_questions(&self, text: &str, certain: f32) -> Vec<SpeakerQuestion> {
        let lines = &self.dialogue.lines;
        let sure = |i: usize| {
            lines[i].speaker.is_some() && lines[i].confidence.map_or(true, |c| c >= certain)
        };
        let mut questions = Vec::new();
        let mut at = 0;
        while at < lines.len() {
            if sure(at) || lines[at].spoken_spans.is_empty() {
                at += 1;
                continue;
            }
            let mut end = at + 1;
            while end < lines.len()
                && end - at < LINES
                && lines[end].span[1].saturating_sub(lines[at].span[0]) <= STRETCH
            {
                end += 1;
            }
            while end > at + 1 && sure(end - 1) {
                end -= 1;
            }
            questions.extend(self.question(text, at..end, &sure));
            at = end;
        }
        questions
    }

    fn question(
        &self,
        text: &str,
        range: std::ops::Range<usize>,
        sure: &dyn Fn(usize) -> bool,
    ) -> Option<SpeakerQuestion> {
        let lines = &self.dialogue.lines;
        let (first, last) = (&lines[range.start], &lines[range.end - 1]);
        let mut start = first.span[0].saturating_sub(BEFORE);
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        if start > 0 {
            start = text[start..first.span[0]]
                .find(char::is_whitespace)
                .map_or(first.span[0], |space| start + space)
        }
        let mut end = (last.span[1] + AFTER).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        if end < text.len() {
            end = text[last.span[1]..end]
                .rfind(char::is_whitespace)
                .map_or(end, |space| last.span[1] + space);
        }
        let mut near = BTreeMap::<&str, usize>::new();
        let from = start.saturating_sub(4_000);
        for m in &self.mentions {
            if m.span[0] >= from && m.span[0] < end {
                *near.entry(&m.id).or_default() += 1;
            }
        }
        let around = range.start.saturating_sub(15)..(range.end + 8).min(lines.len());
        let named = lines[around].iter().filter(|line| !line.is_guess());
        for speaker in named.filter_map(|line| line.speaker.as_deref()) {
            *near.entry(speaker).or_default() += 3;
        }
        let mut ranked: Vec<_> = near.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let mut people: Vec<AskedPerson> = Vec::new();
        for (id, _) in ranked {
            if people.len() == PEOPLE {
                break;
            }
            let Some(profile) = self.characters.iter().find(|c| c.id == id) else {
                continue;
            };
            let mut names: Vec<_> = profile.aliases.iter().filter(|a| a.len() < 32).collect();
            names.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
            if let Some(name) = names
                .into_iter()
                .find(|name| people.iter().all(|p| p.name != **name))
            {
                people.push(AskedPerson {
                    id: id.to_string(),
                    name: name.clone(),
                });
            }
        }
        let asked = range
            .map(|i| AskedLine {
                quote: lines[i]
                    .spoken_spans
                    .first()
                    .copied()
                    .unwrap_or(lines[i].span),
                known: lines[i]
                    .speaker
                    .as_ref()
                    .filter(|_| sure(i))
                    .and_then(|id| people.iter().position(|p| &p.id == id)),
            })
            .collect();
        (people.len() > 1).then_some(SpeakerQuestion {
            passage: [start, end],
            lines: asked,
            people,
        })
    }
}

impl SpeakerQuestion {
    /// The question in plain words, for a language model or a person. The reply should look like
    /// `{"1":"A","2":"C"}`.
    pub fn prompt(&self, text: &str) -> String {
        let mut out = String::from(
            "Read this passage from a novel. Some spoken lines are marked with a number in square \
             brackets just before they begin.\n\nPASSAGE\n",
        );
        let mut at = self.passage[0];
        for (i, line) in self.lines.iter().enumerate() {
            out.push_str(&text[at..line.quote[0]]);
            let _ = match line.known.and_then(|k| self.people.get(k)) {
                Some(person) => write!(out, "[{}: {}]", i + 1, person.name),
                None => write!(out, "[{}]", i + 1),
            };
            at = line.quote[0];
        }
        out.push_str(&text[at..self.passage[1]]);
        out.push_str("\n\nPEOPLE\n");
        for (person, letter) in self.people.iter().zip('A'..='Z') {
            let _ = writeln!(out, "{letter} = {}", person.name);
        }
        let _ = write!(
            out,
            "\nFor each marked line 1 to {}, say which of the PEOPLE speaks it. Use the narration \
             around the line, who is being addressed, and the turns of the conversation. A name \
             inside a spoken line is usually the person addressed, not the speaker. Where a name \
             already follows the number, that speaker is known. Answer with one JSON object that \
             gives each number the letter of the person, such as {{\"1\":\"A\"}}, or \"?\" if the \
             speaker is not in the list.",
            self.lines.len()
        );
        out
    }

    /// Read a reply to [`Self::prompt`]. `confidence` is how often this answerer is right, from 0 to
    /// 1; about 0.7 suits a small local language model. Anything unclear in the reply is left out.
    pub fn answers(&self, reply: &str, confidence: f32) -> Vec<ResolvedSpeaker> {
        let mut answers = BTreeMap::new();
        let mut number = None;
        for word in reply.split(|c: char| !c.is_alphanumeric()) {
            if word.is_empty() {
                continue;
            }
            if let Ok(line) = word.parse::<usize>() {
                number = Some(line);
            } else if let Some(line) = number.take() {
                let mut letters = word.chars();
                if let (Some(letter @ 'A'..='Z'), None) = (letters.next(), letters.next()) {
                    answers.insert(line, usize::from(letter as u8 - b'A'));
                }
            }
        }
        answers
            .into_iter()
            .filter_map(|(line, person)| {
                let line = self.lines.get(line.checked_sub(1)?)?;
                let person = self.people.get(person)?;
                line.known.is_none().then(|| ResolvedSpeaker {
                    quote: line.quote,
                    speaker: person.id.clone(),
                    confidence,
                })
            })
            .collect()
    }
}
