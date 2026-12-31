//! The second question: a passage read once more to choose between Graph's speaker and the reader's.

use super::people::{People, Source};
use super::{Compared, ReaderEvidence};
use crate::text::ceil_char_boundary;
use std::collections::BTreeMap;

const INSTRUCTIONS: &str = "You read fiction and say who speaks. Where the speaker of a quotation is already known, the name stands before it in braces, such as {Anna}. Quotations whose speaker is in doubt have a number before them, such as [3], and two names to choose from. Work out the turns from the narration, from who answers whom, and from what each person knows and wants. Someone named inside a quotation is usually the person spoken to, not the speaker. Paragraph breaks usually change the speaker. Answer with one letter for each number.";

/// A text up to this many bytes is asked about whole.
const WHOLE: usize = 14_000;
/// How much of a longer text the lines of one question cover, and what stands before and after them.
const COVERED: usize = 8_000;
const BEFORE: usize = 3_000;
const AFTER: usize = 800;
/// Lines in one question.
const LINES: usize = 40;

/// A line of a [`ReaderQuestion`]. In the first prompt answer A is Graph's speaker and B the
/// reader's; in the second they change places. C is somebody else.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderChoice {
    /// The number of the line in the prompts.
    pub number: usize,
    /// The range of the [`super::ReaderQuote`].
    pub span: [usize; 2],
    pub graph: String,
    pub reader: String,
}

/// A stretch of the text with the speakers that Graph and the reader agree on written in, and
/// numbered lines to choose a speaker for. The model answers each prompt with one line per number,
/// as in `3: A`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderQuestion {
    /// The system message for both prompts.
    pub instructions: String,
    pub prompts: [String; 2],
    pub lines: Vec<ReaderChoice>,
}

/// A line that Graph and the reader give to different people.
pub(super) struct Dispute {
    pub at: usize,
    /// How likely Graph finds its speaker.
    chance: f32,
    /// Whether Graph knows the person whom the reader names.
    known: bool,
    /// Whether the reader gives the lines before and after to the same person.
    beside: [bool; 2],
    /// Confidence that the reader's speaker is actually the listener in a corroborated exchange.
    listener: Option<f32>,
}

impl Dispute {
    /// The underlying odds model was fitted on author-disjoint disagreements.
    pub(super) fn favours_graph(&self, answer: f32) -> bool {
        let odds = |chance: f32| {
            let chance = chance.clamp(0.01, 0.99);
            (chance / (1.0 - chance)).ln()
        };
        // Both listener links support the exchange. Keep the reader's choice
        // available when its log odds outweigh the conflicting listener link.
        if self.listener.is_some_and(|p| answer > -odds(p)) {
            return true;
        }
        let own = odds(self.chance);
        let one = |fact: bool| f32::from(u8::from(fact));
        -1.434_684_6 + 0.610_604_76 * own - 0.226_107_16 * (own - odds(0.95)).max(0.0)
            + 0.331_445_96 * answer
            + 1.479_930_9 * one(!self.known)
            - 0.231_688_8 * one(self.beside[0])
            + 0.787_117_6 * one(self.beside[1])
            > 0.0
    }
}

impl Compared<'_> {
    pub(super) fn disputes<'s>(
        &'s self,
        people: &'s People<'_>,
    ) -> impl Iterator<Item = Dispute> + 's {
        self.0.iter().enumerate().filter_map(|(at, line)| {
            let ((found, name), id) = (line.graph?, line.reader?);
            let person = people.identity(Source::Reader, id);
            if people.identity(Source::Graph, name).id == person.id {
                return None;
            }
            let same = |other: Option<usize>| {
                other
                    .and_then(|other| self.0.get(other))
                    .is_some_and(|other| other.reader == line.reader)
            };
            Some(Dispute {
                at,
                listener: found.listener_confidence.filter(|&p| {
                    line.addressed
                        && p >= crate::WORTH_QUOTING
                        && found
                            .listener
                            .as_deref()
                            .is_some_and(|id| people.graph_matches(id, person))
                }),
                chance: found.confidence.unwrap_or(0.0),
                known: person.id.starts_with("g:"),
                beside: [same(at.checked_sub(1)), same(at.checked_add(1))],
            })
        })
    }

    pub(super) fn questions(
        &self,
        text: &str,
        people: &People<'_>,
        evidence: &ReaderEvidence,
    ) -> Vec<ReaderQuestion> {
        let called: BTreeMap<_, _> = evidence
            .identities
            .iter()
            .map(|person| {
                let name = person.aliases.first().unwrap_or(&person.id);
                (person.id.as_str(), name.as_str())
            })
            .collect();
        let disputed: Vec<usize> = self.disputes(people).map(|d| d.at).collect();
        let mut questions = Vec::new();
        let mut rest = &disputed[..];
        while let Some(&first) = rest.first() {
            let start = self.0[first].span[0];
            let (count, range) = if text.len() <= WHOLE {
                (rest.len(), 0..text.len())
            } else {
                let count = rest
                    .iter()
                    .take(LINES)
                    .take_while(|&&at| at == first || self.0[at].span[1] - start <= COVERED)
                    .count();
                let end = self.0[rest[count - 1]].span[1];
                let from = ceil_char_boundary(text, start.saturating_sub(BEFORE));
                (
                    count,
                    from..ceil_char_boundary(text, (end + AFTER).min(text.len())),
                )
            };
            let (part, later) = rest.split_at(count);
            rest = later;
            let passage = self.marked(&text[range.clone()], range.start, part, people);
            for (batch, lines) in part.chunks(LINES).enumerate() {
                let lines: Vec<_> = lines
                    .iter()
                    .enumerate()
                    .filter_map(|(at, &line)| {
                        let line = &self.0[line];
                        Some(ReaderChoice {
                            number: batch * LINES + at + 1,
                            span: line.span,
                            graph: line.graph?.1.to_owned(),
                            reader: called[line.reader?].to_owned(),
                        })
                    })
                    .collect();
                let ask = |swapped: bool| {
                    let mut prompt = format!("{passage}\n\nWho says these quotations?");
                    for line in &lines {
                        let mut names = [&line.graph, &line.reader];
                        if swapped {
                            names.reverse();
                        }
                        prompt += &format!(
                            "\n[{}] A: {} | B: {} | C: somebody else",
                            line.number, names[0], names[1]
                        );
                    }
                    prompt
                };
                questions.push(ReaderQuestion {
                    instructions: INSTRUCTIONS.to_owned(),
                    prompts: [ask(false), ask(true)],
                    lines,
                });
            }
        }
        questions
    }

    /// `text`, which starts at byte `start` of the source, with the agreed speakers and the numbers
    /// of the lines in doubt written before their quotations.
    fn marked(&self, text: &str, start: usize, doubted: &[usize], people: &People<'_>) -> String {
        let mut out = String::with_capacity(text.len() + text.len() / 8);
        let mut written = 0;
        for (at, line) in self.0.iter().enumerate() {
            let Some(here) = line.span[0]
                .checked_sub(start)
                .filter(|here| (written..text.len()).contains(here))
            else {
                continue;
            };
            let mark = match (doubted.binary_search(&at), line.graph, line.reader) {
                (Ok(number), ..) => format!("[{}]", number + 1),
                (Err(_), Some((_, name)), Some(id))
                    if people.identity(Source::Graph, name).id
                        == people.identity(Source::Reader, id).id =>
                {
                    format!("{{{name}}}")
                }
                _ => continue,
            };
            out.push_str(&text[written..here]);
            out.push_str(&mark);
            written = here;
        }
        out.push_str(&text[written..]);
        out.trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::analyze_document;

    /// Graph and the reader agree on Mara's line and differ on the other.
    fn disputed(chance: f32, padding: usize) -> (String, DocumentAnalysis, ReaderEvidence) {
        let text = format!(
            "{}Mara said, “Wait.”\n\n“Why?” said Éva.\n\n{}",
            "é ".repeat(padding),
            "So it went. ".repeat(padding)
        );
        let mut graph = analyze_document(&text, &Options::default()).unwrap();
        let line = graph
            .dialogue
            .lines
            .iter_mut()
            .find(|line| text[line.span[0]..line.span[1]].contains("Why"));
        line.unwrap().confidence = Some(chance);
        let quote = |quote: &str, speaker: &str| {
            let start = text.find(quote).unwrap();
            ReaderQuote {
                span: [start, start + quote.len()],
                quote: quote.into(),
                speaker: Some(speaker.into()),
            }
        };
        let person = |id: &str, name: &str| ReaderIdentity {
            id: id.into(),
            aliases: vec![name.into()],
        };
        let evidence = ReaderEvidence {
            identities: vec![person("1", "Mara"), person("2", "the stranger")],
            quotes: vec![quote("“Why?”", "2"), quote("“Wait.”", "1")],
            answers: Vec::new(),
        };
        (text, graph, evidence)
    }

    #[test]
    fn a_question_shows_what_is_agreed_and_numbers_what_is_not() {
        for padding in [1, 3_000] {
            let (text, graph, evidence) = disputed(0.9, padding);
            let asked = graph
                .reader_questions(&text, &evidence, &Options::default())
                .unwrap();
            let [question] = &asked[..] else {
                panic!("{asked:?}")
            };
            let shown = "Mara said, {mara}“Wait.”\n\n[1]“Why?” said Éva.";
            assert!(question.prompts.iter().all(|p| p.contains(shown)));
            assert!(
                question.prompts[0].ends_with("[1] A: éva | B: the stranger | C: somebody else")
            );
            assert!(
                question.prompts[1].ends_with("[1] A: the stranger | B: éva | C: somebody else")
            );
            assert!(question.prompts[0].len() < 14_000);
            assert_eq!(question.lines[0].span, evidence.quotes[0].span);
        }
    }

    #[test]
    fn both_ends_of_an_exchange_can_correct_a_listener_mistaken_for_a_speaker() {
        let (text, mut graph, mut evidence) = disputed(0.65, 1);
        // The reader hears Mara speak twice. Graph hears Mara address Éva and Éva answer Mara.
        evidence.quotes[0].speaker = Some("1".into());
        evidence.answers.push(ReaderAnswer {
            span: evidence.quotes[0].span,
            graph_over_reader: -1.0,
        });
        let speaker = |document: &DocumentAnalysis, evidence: &ReaderEvidence| {
            document
                .reconcile_reader_dialogue(&text, evidence)
                .unwrap()
                .lines[1]
                .speaker
                .clone()
                .unwrap()
        };
        let (before, reply) = graph.dialogue.lines.split_at_mut(1);
        before[0].listener = reply[0].speaker.clone();
        before[0].listener_confidence = Some(WORTH_QUOTING);
        reply[0].listener = before[0].speaker.clone();
        reply[0].listener_confidence = Some(WORTH_QUOTING);
        assert_eq!(speaker(&graph, &evidence), "g:éva");
        evidence.answers[0].graph_over_reader = -10.0;
        assert_eq!(speaker(&graph, &evidence), "g:mara");
        evidence.answers[0].graph_over_reader = -1.0;
        graph.dialogue.lines[1].listener_confidence = Some(WORTH_QUOTING - 0.001);
        assert_eq!(speaker(&graph, &evidence), "g:mara");
        graph.dialogue.lines[1].listener_confidence = Some(WORTH_QUOTING);
        graph.dialogue.lines[0].listener_confidence = None;
        assert_eq!(speaker(&graph, &evidence), "g:mara");
        graph.dialogue.lines[0].listener_confidence = Some(WORTH_QUOTING);
        graph.dialogue.lines[1].listener = Some("outside".into());
        assert_eq!(speaker(&graph, &evidence), "g:mara");
    }

    #[test]
    fn the_answer_settles_a_disagreement_and_nothing_else() {
        let (text, graph, mut evidence) = disputed(0.9, 1);
        let speakers = |evidence: &ReaderEvidence| {
            let read = graph.reconcile_reader_dialogue(&text, evidence).unwrap();
            read.lines
                .into_iter()
                .map(|line| line.speaker.unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(speakers(&evidence), ["g:mara", "g:éva"]);
        for (graph_over_reader, speaker) in [(-15.0, "r:2"), (15.0, "g:éva")] {
            evidence.answers = evidence
                .quotes
                .iter()
                .map(|quote| ReaderAnswer {
                    span: quote.span,
                    graph_over_reader,
                })
                .collect();
            assert_eq!(speakers(&evidence), ["g:mara", speaker]);
        }
        evidence.answers[0].span[1] += 1;
        assert!(graph.reconcile_reader_dialogue(&text, &evidence).is_err());
        evidence.answers[0].span[1] -= 1;
        evidence.answers[0].graph_over_reader = f32::NAN;
        assert!(graph.reconcile_reader_dialogue(&text, &evidence).is_err());
    }
}
