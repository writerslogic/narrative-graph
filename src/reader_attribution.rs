use std::collections::{BTreeMap, BTreeSet};

mod disputes;
mod people;

use crate::{DialogueLine, DocumentAnalysis, NarrativeGraphError, Options, Result, WORTH_QUOTING};
use people::{pronoun_gender, People, Source, NARRATOR};

pub use disputes::{ReaderChoice, ReaderQuestion};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderIdentity {
    pub id: String,
    pub aliases: Vec<String>,
}

/// A reader's own quotation boundary and proposed speaker. The range is in UTF-8 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderQuote {
    pub span: [usize; 2],
    pub quote: String,
    pub speaker: Option<String>,
}

/// The reader's choice between Graph's speaker and its own, for one of its quotations.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderAnswer {
    /// The range of the [`ReaderQuote`].
    pub span: [usize; 2],
    /// The log probability of Graph's speaker less that of the reader's own, averaged over both
    /// prompts of the [`ReaderQuestion`].
    pub graph_over_reader: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderEvidence {
    pub identities: Vec<ReaderIdentity>,
    pub quotes: Vec<ReaderQuote>,
    /// Answers to [`DocumentAnalysis::reader_questions`], when they were asked.
    #[cfg_attr(feature = "serde", serde(default))]
    pub answers: Vec<ReaderAnswer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum AttributionSource {
    Graph,
    Reader,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderAttribution {
    pub span: [usize; 2],
    pub speaker: Option<String>,
    pub confidence: Option<f32>,
    pub source: AttributionSource,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderDialogue {
    pub identities: Vec<ReaderIdentity>,
    pub lines: Vec<ReaderAttribution>,
}

/// How sure Graph is of a narrator whose line has an "I said".
const SAID_I: f32 = 0.95;
/// Lines without a name that are this close belong to one unnamed speaker.
const UNNAMED_LINES: usize = 4;

/// Attributed Graph lines in source order, searchable by the text they speak.
struct SpokenLines<'a>(Vec<(&'a DialogueLine, &'a str, usize)>);

impl<'a> SpokenLines<'a> {
    fn new(lines: &'a [DialogueLine], keep: impl Fn(&DialogueLine) -> bool) -> Self {
        let mut spoken: Vec<_> = lines
            .iter()
            .filter(|line| !line.is_guess() && keep(line))
            .filter_map(|line| {
                let end = line.spoken_spans.iter().map(|span| span[1]).max()?;
                Some((line, line.speaker.as_deref()?, end))
            })
            .collect();
        spoken.sort_by_key(|item| item.0.span);
        let mut max_end = 0;
        for item in &mut spoken {
            max_end = max_end.max(item.2);
            item.2 = max_end;
        }
        Self(spoken)
    }

    /// The first line that speaks any of the words in the range.
    fn overlapping(&self, [start, end]: [usize; 2]) -> Option<(&'a DialogueLine, &'a str)> {
        let first = self.0.partition_point(|item| item.2 <= start);
        self.0[first..]
            .iter()
            .take_while(|item| item.0.span[0] < end)
            .find(|item| {
                item.0
                    .spoken_spans
                    .iter()
                    .any(|&[a, b]| a < end && start < b)
            })
            .map(|&(line, speaker, _)| (line, speaker))
    }
}

impl DocumentAnalysis {
    /// [`Self::reconcile_reader_dialogue_with`] for an analysis made without a cast, aliases or
    /// separations.
    pub fn reconcile_reader_dialogue(
        &self,
        text: &str,
        evidence: &ReaderEvidence,
    ) -> Result<ReaderDialogue> {
        self.reconcile_reader_dialogue_with(text, evidence, &Options::default())
    }

    /// Use an external reader's quotation boundaries. Keep a confident Graph
    /// speaker when one of its spoken spans overlaps the reader's quote.
    ///
    /// Run both systems over the same source, and pass the options that this analysis used. The
    /// reader's quote text is checked at its exact byte range.
    ///
    /// Both systems' characters become one list. Two identities are the same person when they share
    /// a name that nobody else has, or when the reader gives most of a Graph character's lines to
    /// one identity. Conflicting titles, genders or full names keep them apart, as do
    /// `Options::separate` and distinct members of `Options::cast`. An ID starts with `g:` when
    /// Graph knows the person and with `r:` when only the reader does. A line whose speaker neither
    /// can name has an ID that starts with `u:` and belongs to an identity without aliases, which it
    /// shares with the other such lines close to it.
    pub fn reconcile_reader_dialogue_with(
        &self,
        text: &str,
        evidence: &ReaderEvidence,
        opts: &Options,
    ) -> Result<ReaderDialogue> {
        let compared = Compared::new(self, text, evidence)?;
        let mut answers = compared.plain();
        if !evidence.answers.is_empty() {
            let mut asked = BTreeMap::new();
            for answer in &evidence.answers {
                let known = compared
                    .0
                    .binary_search_by_key(&answer.span, |line| line.span);
                if known.is_err() || !answer.graph_over_reader.is_finite() {
                    return Err(NarrativeGraphError::InvalidEvidenceSpan(answer.span));
                }
                asked.insert(answer.span, answer.graph_over_reader);
            }
            let people = compared.people(self, &answers, evidence, opts);
            let choices: Vec<_> = compared.disputes(&people).collect();
            for dispute in choices {
                let line = &compared.0[dispute.at];
                if let Some(&answer) = asked.get(&line.span) {
                    answers[dispute.at] = if dispute.favours_graph(answer) {
                        line.graph.map(|(_, name)| (Source::Graph, name))
                    } else {
                        line.reader.map(|id| (Source::Reader, id))
                    };
                }
            }
        }
        let people = compared.people(self, &answers, evidence, opts);
        let mut identities = BTreeMap::new();
        let mut unnamed = (0, None);
        let lines = compared
            .0
            .iter()
            .zip(answers)
            .enumerate()
            .map(|(at, (line, speaker))| ReaderAttribution {
                span: line.span,
                speaker: Some(match speaker {
                    Some((source, id)) => {
                        let person = people.identity(source, id);
                        identities
                            .entry(person.id.clone())
                            .or_insert_with(|| person.clone());
                        person.id.clone()
                    }
                    None => {
                        let (count, last) = &mut unnamed;
                        if !last.is_some_and(|last| at - last <= UNNAMED_LINES) {
                            *count += 1;
                        }
                        *last = Some(at);
                        let id = format!("u:{count}");
                        identities
                            .entry(id.clone())
                            .or_insert_with(|| ReaderIdentity {
                                id: id.clone(),
                                aliases: Vec::new(),
                            });
                        id
                    }
                }),
                confidence: match speaker {
                    Some((Source::Graph, _)) => line.graph.and_then(|(line, _)| line.confidence),
                    _ => None,
                },
                source: match speaker {
                    Some((Source::Graph, _)) => AttributionSource::Graph,
                    _ => AttributionSource::Reader,
                },
            })
            .collect();
        Ok(ReaderDialogue {
            identities: identities.into_values().collect(),
            lines,
        })
    }

    /// What to ask the reader about the quotations whose speaker it and Graph disagree on.
    ///
    /// Reading a passage once more with the speakers that both agree on written in settles such a
    /// line better than either system's first answer. Put the answers in
    /// [`ReaderEvidence::answers`] and reconcile the same evidence again.
    pub fn reader_questions(
        &self,
        text: &str,
        evidence: &ReaderEvidence,
        opts: &Options,
    ) -> Result<Vec<ReaderQuestion>> {
        let compared = Compared::new(self, text, evidence)?;
        let people = compared.people(self, &compared.plain(), evidence, opts);
        Ok(compared.questions(text, &people, evidence))
    }
}

/// One quotation of the reader's, with what each system says about it.
struct Line<'a> {
    span: [usize; 2],
    graph: Option<(&'a DialogueLine, &'a str)>,
    reader: Option<&'a str>,
    /// Graph's speaker stands without asking the reader.
    settled: bool,
}

/// The quotations of the reader in source order.
struct Compared<'a>(Vec<Line<'a>>);

impl<'a> Compared<'a> {
    fn new(
        document: &'a DocumentAnalysis,
        text: &str,
        evidence: &'a ReaderEvidence,
    ) -> Result<Self> {
        crate::error::check_text_len(text)?;
        if evidence.quotes.len() > text.len()
            || evidence.identities.len() > text.len()
            || evidence.answers.len() > evidence.quotes.len()
        {
            return Err(NarrativeGraphError::InvalidReaderEvidence);
        }
        let name_ok = |value: &str| {
            !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
        };
        let mut reader = BTreeSet::new();
        for person in &evidence.identities {
            if !name_ok(&person.id)
                || person.aliases.len() > 64
                || person.aliases.iter().any(|alias| !name_ok(alias))
                || !reader.insert(person.id.as_str())
            {
                return Err(NarrativeGraphError::InvalidReaderEvidence);
            }
        }
        let attributed = SpokenLines::new(&document.dialogue.lines, |_| true);
        let confident = SpokenLines::new(&document.dialogue.lines, sure);
        let pronouns: BTreeMap<_, _> = evidence
            .identities
            .iter()
            .filter_map(|person| Some((person.id.as_str(), pronoun_gender(person)?)))
            .collect();
        let genders: BTreeMap<_, _> = document
            .characters
            .iter()
            .filter_map(|person| Some((person.id.as_str(), person.gender?)))
            .collect();
        let mut spans = BTreeSet::new();
        let mut lines = Vec::with_capacity(evidence.quotes.len());
        for quote in &evidence.quotes {
            let [start, end] = quote.span;
            if start >= end
                || text.get(start..end) != Some(quote.quote.as_str())
                || !spans.insert(quote.span)
            {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(quote.span));
            }
            let external = quote.speaker.as_deref();
            if external.is_some_and(|id| !reader.contains(id)) {
                return Err(NarrativeGraphError::InvalidReaderEvidence);
            }
            let graph = confident
                .overlapping(quote.span)
                .or_else(|| attributed.overlapping(quote.span));
            // "She" is nobody's name, so whomever Graph finds is the better answer.
            let named = graph.is_some_and(|(_, name)| {
                let sex = external.and_then(|id| pronouns.get(id));
                sex.is_some_and(|sex| {
                    name != NARRATOR && genders.get(name).map_or(true, |known| known == sex)
                })
            });
            lines.push(Line {
                span: quote.span,
                graph,
                reader: external.filter(|_| !named),
                settled: named || graph.is_some_and(|(line, _)| sure(line)),
            });
        }
        lines.sort_by_key(|line| line.span);
        Ok(Self(lines))
    }

    /// Graph's speaker where it is sure, and the reader's otherwise.
    fn plain(&self) -> Vec<Option<(Source, &'a str)>> {
        self.0
            .iter()
            .map(|line| match line.graph {
                Some((_, name)) if line.settled => Some((Source::Graph, name)),
                _ => line.reader.map(|id| (Source::Reader, id)),
            })
            .collect()
    }

    fn people(
        &self,
        document: &'a DocumentAnalysis,
        answers: &[Option<(Source, &'a str)>],
        evidence: &'a ReaderEvidence,
        opts: &Options,
    ) -> People<'a> {
        let mut shared = BTreeMap::new();
        let mut told = BTreeMap::new();
        for line in &self.0 {
            let by_narrator = |&(found, name): &(&DialogueLine, &str)| {
                name == NARRATOR && found.confidence.is_some_and(|chance| chance >= SAID_I)
            };
            if line.graph.as_ref().is_some_and(by_narrator) {
                *told.entry(line.reader).or_insert(0) += 1;
            }
            if let (Some((_, name)), Some(id)) = (line.graph, line.reader) {
                *shared.entry((name, id)).or_insert(0) += 1;
            }
        }
        let mut people = People::new(
            &document.characters,
            answers.iter().copied(),
            &evidence.identities,
            opts,
        );
        people.link(&shared, &told);
        people
    }
}

/// Whether Graph's speaker stands without asking the reader.
fn sure(line: &DialogueLine) -> bool {
    line.confidence
        .is_some_and(|chance| chance >= WORTH_QUOTING)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze_document, Gender, Options};

    #[test]
    fn reader_fills_unrecognized_quotes_and_graph_keeps_confident_speakers() {
        let text = "Mara said, “Wait.”\n\nÉva left.";
        let mut graph = analyze_document(text, &Options::default()).unwrap();
        let first = &mut graph.dialogue.lines[0];
        first.confidence = Some(WORTH_QUOTING);
        let original = first.speaker.clone().unwrap();
        let quotes = ["Wait.", "Éva"]
            .into_iter()
            .map(|quote| {
                let start = text.find(quote).unwrap();
                ReaderQuote {
                    span: [start, start + quote.len()],
                    quote: quote.into(),
                    speaker: Some(original.clone()),
                }
            })
            .collect();
        let mut evidence = ReaderEvidence {
            identities: vec![ReaderIdentity {
                id: original.clone(),
                aliases: vec!["Another speaker".into()],
            }],
            quotes,
            ..Default::default()
        };
        let dialogue = graph.reconcile_reader_dialogue(text, &evidence).unwrap();
        assert_eq!(dialogue.lines[0].source, AttributionSource::Graph);
        assert_eq!(dialogue.lines[0].speaker, Some(format!("g:{original}")));
        assert_eq!(dialogue.lines[1].source, AttributionSource::Reader);
        assert_eq!(dialogue.lines[1].speaker, Some(format!("r:{original}")));
        assert_eq!(dialogue.lines[1].confidence, None);
        evidence.quotes[1].span[0] += 1;
        assert!(matches!(
            graph.reconcile_reader_dialogue(text, &evidence),
            Err(NarrativeGraphError::InvalidEvidenceSpan(_))
        ));
    }

    #[test]
    fn one_person_has_one_id_whichever_system_answers() {
        let text = "Mara said, “Wait.”\n\nÉva left.";
        let mut graph = analyze_document(text, &Options::default()).unwrap();
        graph.dialogue.lines[0].confidence = Some(WORTH_QUOTING);
        let id = format!("g:{}", graph.dialogue.lines[0].speaker.as_ref().unwrap());
        let quotes = ["Wait.", "Éva"].map(|quote| {
            let start = text.find(quote).unwrap();
            ReaderQuote {
                span: [start, start + quote.len()],
                quote: quote.into(),
                speaker: Some("7".into()),
            }
        });
        let person = |id: &str, alias: &str| ReaderIdentity {
            id: id.into(),
            aliases: vec![alias.into()],
        };
        let mut evidence = ReaderEvidence {
            identities: vec![person("7", "Mara"), person("8", "Unused")],
            quotes: quotes.into(),
            ..Default::default()
        };
        let dialogue = graph.reconcile_reader_dialogue(text, &evidence).unwrap();
        assert_eq!(dialogue.identities.len(), 1);
        assert_eq!(dialogue.identities[0].id, id);
        let speakers: Vec<_> = dialogue.lines.iter().map(|l| l.speaker.as_ref()).collect();
        assert_eq!(speakers, [Some(&id); 2]);
        assert_eq!(dialogue.lines[1].source, AttributionSource::Reader);

        evidence.quotes.reverse();
        evidence.identities.reverse();
        let reversed = graph.reconcile_reader_dialogue(text, &evidence).unwrap();
        assert_eq!(reversed, dialogue);
    }

    /// A quotation for each word of the text, by the speaker given for it.
    fn quoted(text: &str, speakers: &[Option<&str>]) -> Vec<ReaderQuote> {
        let words = text.split_whitespace().zip(speakers);
        words
            .map(|(word, speaker)| {
                let start = text.find(word).unwrap();
                ReaderQuote {
                    span: [start, start + word.len()],
                    quote: word.into(),
                    speaker: speaker.map(str::to_owned),
                }
            })
            .collect()
    }

    #[test]
    fn lines_nobody_names_share_an_id_when_they_are_close() {
        let text = "a b c d e f g h i j";
        let mut speakers = [Some("7"); 10];
        // Four lines apart, then five.
        for at in [0, UNNAMED_LINES, 2 * UNNAMED_LINES + 1] {
            speakers[at] = None;
        }
        let evidence = ReaderEvidence {
            identities: vec![ReaderIdentity {
                id: "7".into(),
                aliases: vec!["Mara".into()],
            }],
            quotes: quoted(text, &speakers),
            ..Default::default()
        };
        let graph = analyze_document(text, &Options::default()).unwrap();
        let dialogue = graph.reconcile_reader_dialogue(text, &evidence).unwrap();
        let ids: Vec<_> = dialogue
            .lines
            .iter()
            .map(|line| line.speaker.as_deref().unwrap())
            .collect();
        assert_eq!(
            ids,
            ["u:1", "r:7", "r:7", "r:7", "u:1", "r:7", "r:7", "r:7", "r:7", "u:2"]
        );
        for person in &dialogue.identities {
            assert_eq!(person.aliases.is_empty(), person.id.starts_with("u:"));
        }
        assert_eq!(dialogue.identities.len(), 3);
    }

    #[test]
    fn a_reader_that_answers_she_leaves_the_line_to_graph() {
        let text = "Mara said, “Wait.”";
        let mut graph = analyze_document(text, &Options::default()).unwrap();
        graph.dialogue.lines[0].confidence = Some(0.5);
        let start = text.find("Wait").unwrap();
        let evidence = ReaderEvidence {
            identities: vec![ReaderIdentity {
                id: "she".into(),
                aliases: vec!["she".into()],
            }],
            quotes: vec![ReaderQuote {
                span: [start, start + 5],
                quote: "Wait.".into(),
                speaker: Some("she".into()),
            }],
            ..Default::default()
        };
        let name = graph.dialogue.lines[0].speaker.clone().unwrap();
        let source = |sex| {
            let mut graph = graph.clone();
            for person in graph.characters.iter_mut().filter(|p| p.id == name) {
                person.gender = sex;
            }
            graph
                .reconcile_reader_dialogue(text, &evidence)
                .unwrap()
                .lines[0]
                .source
        };
        assert_eq!(source(None), AttributionSource::Graph);
        assert_eq!(source(Some(Gender::Feminine)), AttributionSource::Graph);
        assert_eq!(source(Some(Gender::Masculine)), AttributionSource::Reader);
    }
}
