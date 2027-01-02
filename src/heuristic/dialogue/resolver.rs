mod addressees;
mod decode;
pub(in crate::heuristic) mod diction;
pub(in crate::heuristic) mod focus;
mod model;
pub(in crate::heuristic) mod patterns;
mod reconstruct;
pub(in crate::heuristic) mod reread;
mod speech;
pub(crate) use speech::section_break;

use crate::heuristic::context::Context;
use crate::heuristic::dialogue::QuoteMerging;
use crate::heuristic::entities::coreference::{Document, Sentence};
use crate::heuristic::entities::identities;
use crate::heuristic::entities::kinds::{self, Kind};
use crate::heuristic::entities::{self, names, EntityCandidate};
use crate::heuristic::pack::{lists, ENGLISH};
use crate::heuristic::words::WordTable;
use crate::heuristic::{DocumentEvidence, DocumentScope};
use crate::{CharacterProfile, DialogueLine, Gender, Options, Result};
use std::collections::{BTreeMap, BTreeSet};

/// Identity inference used by the document reader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resolution {
    /// Contextual scores and exact decoding over adjacent turns.
    Contextual,
    /// Bounded multiple-hypothesis dialogue tracking.
    #[default]
    Tracker,
    /// Score each turn independently.
    Local,
    /// Use the original mention and dialogue proposals.
    Legacy,
}

type Identity = usize;

pub(crate) fn single_quote_spans(text: &str) -> impl Iterator<Item = [usize; 2]> + '_ {
    speech::paired_single_quotes(text, true)
}
pub(in crate::heuristic) const SECOND_PERSON: &[&str] = &["you", "your", "yours", "yourself"];

/// Candidate scores before sequence decoding, indexed by source span.
#[doc(hidden)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct QuoteHypotheses {
    pub span: [usize; 2],
    /// Reporting-clause subject, including subjects with unresolved identity.
    pub reporting_subject: Option<[usize; 2]>,
    pub candidates: Vec<(Option<String>, [f32; speech::FEATURE_COUNT])>,
    /// Source mention for each candidate in order, when grounded in a text span.
    pub source_mentions: Vec<Option<[usize; 2]>>,
}

/// Diagnostic scores and phase timings from the document resolver.
#[doc(hidden)]
#[derive(Default)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct ResolutionTrace {
    pub quotes: Vec<QuoteHypotheses>,
    pub preparation_ns: u128,
    pub decoding_ns: u128,
    /// The evidence of the second reading, for fitting it.
    pub rereading: Vec<Rereading>,
    /// The evidence for each “he” and “she”, for fitting its reader.
    pub referents: Vec<WeighedReferent>,
    /// The evidence for each line's listener, for fitting its reader.
    pub listeners: Vec<WeighedListener>,
}

/// One line and everyone it may be spoken to: the person, the evidence, and the chance.
#[doc(hidden)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct WeighedListener {
    pub span: [usize; 2],
    pub possible: Vec<(String, Vec<f32>, f32)>,
}

/// Someone a pronoun might mean: the person, whether the text only describes them, their last mention
/// before it, the evidence, and the chance that it is right.
pub type PossibleReferent = (String, bool, Option<[usize; 2]>, Vec<f32>, f32);

/// One pronoun and everyone it might mean.
#[doc(hidden)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct WeighedReferent {
    pub span: [usize; 2],
    pub possible: Vec<PossibleReferent>,
}

/// One line as the second reading sees it.
#[doc(hidden)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct Rereading {
    pub span: [usize; 2],
    pub speaker: Option<String>,
    pub tagged: bool,
    pub exchange: usize,
    /// Each possible speaker, its evidence, and the chance that it is right.
    pub possible: Vec<(String, Vec<f32>, f32)>,
}

#[derive(Clone, Copy)]
struct Occurrence {
    span: [usize; 2],
    id: Identity,
    quoted: bool,
    direct: bool,
    /// Whether running narration uses the name, which headings and telegrams do not show.
    narrated: bool,
}

struct People<'a> {
    ids: BTreeMap<&'a str, Identity>,
    profiles: &'a [CharacterProfile],
    nominal_start: usize,
    names: Vec<Occurrence>,
    frequency: Vec<u8>,
    cast: BTreeSet<&'a str>,
    narrator: Option<Identity>,
    speech_verbs: &'static [&'static str],
}

pub(crate) fn asserted_aliases(
    sentences: &[Sentence<'_>],
    redirects: &mut BTreeMap<String, String>,
    options: &Options,
) {
    let mut nominations: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let fixed: BTreeSet<_> = options.aliases.values().map(String::as_str).collect();
    for sentence in sentences {
        let [first, second] = sentence.named() else {
            continue;
        };
        if first.quoted
            || second.quoted
            || !sentence.text[..first.start].trim().is_empty()
            || !sentence.text[second.end..].trim().starts_with(['.', '!'])
        {
            continue;
        }
        let gap = &sentence.text[first.end..second.start];
        let form = gap
            .trim()
            .trim_start_matches(',')
            .trim()
            .to_ascii_lowercase();
        let (alias, actual) = match form.as_str() {
            "is also known as" | "was also known as" | "also known as" => (second, first),
            "'s real name is" | "'s real name was" | "’s real name is" | "’s real name was" => {
                (first, second)
            }
            _ => continue,
        };
        if alias.normalized != actual.normalized && !fixed.contains(alias.normalized.as_str()) {
            nominations
                .entry(&alias.normalized)
                .or_default()
                .insert(&actual.normalized);
        }
    }
    let mut resolutions = BTreeMap::new();
    for &alias in nominations.keys() {
        let mut path = Vec::new();
        let mut name = alias;
        let terminal = loop {
            if let Some(&resolved) = resolutions.get(name) {
                break resolved;
            }
            let Some(targets) = nominations.get(name) else {
                break (!redirects.contains_key(name)).then_some(name);
            };
            let mut targets = targets.iter().copied();
            let (Some(next), None) = (targets.next(), targets.next()) else {
                break None;
            };
            resolutions.insert(name, None);
            path.push(name);
            name = next;
        };
        for name in path {
            resolutions.insert(name, terminal);
        }
    }
    for target in redirects.values_mut() {
        if let Some(Some(actual)) = resolutions.get(target.as_str()) {
            *target = (*actual).to_string();
        }
    }
    redirects.extend(
        resolutions
            .into_iter()
            .filter_map(|(from, to)| to.map(|to| (from.to_string(), to.to_string()))),
    );
}

impl<'a> People<'a> {
    fn read(
        document: &Document<'_>,
        mentions: &[Vec<EntityCandidate>],
        profiles: &'a [CharacterProfile],
        options: &'a Options,
    ) -> Self {
        let ids = by_id(profiles);
        let narrator = document.narrator().and_then(|id| ids.get(id).copied());
        let mut names = Vec::new();
        let mut frequency = vec![0u8; profiles.len()];
        for (sentence, entities) in document.sentences.iter().zip(mentions) {
            for m in entities {
                let Some(&id) = ids.get(m.normalized.as_str()) else {
                    continue;
                };
                let narrated = !m.pronoun && !names::in_shouting(sentence.text, m);
                if narrated && !m.quoted {
                    frequency[id] = (frequency[id] + 1).min(30);
                }
                names.push(Occurrence {
                    span: [sentence.start + m.start, sentence.start + m.end],
                    id,
                    quoted: m.quoted,
                    direct: !m.pronoun,
                    narrated,
                });
            }
        }
        Self {
            ids,
            nominal_start: profiles.len(),
            profiles,
            names,
            frequency,
            cast: options
                .cast
                .iter()
                .map(|member| member.id.as_str())
                .collect(),
            narrator,
            speech_verbs: document.speech_verbs,
        }
    }

    fn mark_single_quoted_mentions(
        &mut self,
        document: &Document<'_>,
        mentions: &mut [Vec<EntityCandidate>],
    ) {
        let mut spans = document.single_quotes.iter().peekable();
        let original = std::mem::replace(&mut self.frequency, vec![0; self.profiles.len()]);
        for mention in &mut self.names {
            while spans.peek().is_some_and(|span| span[1] <= mention.span[0]) {
                spans.next();
            }
            if spans
                .peek()
                .is_some_and(|span| span[0] <= mention.span[0] && mention.span[1] <= span[1])
            {
                mention.quoted = true;
            }
            if mention.narrated && !mention.quoted {
                let count = &mut self.frequency[mention.id];
                *count = (*count + 1).min(30);
            }
        }
        let lost =
            |id: Identity| original[id] > 0 && self.frequency[id] == 0 && Some(id) != self.narrator;
        let mut discarded = BTreeSet::new();
        self.names.retain(|m| {
            let keep = m.direct || m.quoted || !lost(m.id);
            if !keep {
                discarded.insert(m.span);
            }
            keep
        });
        if !discarded.is_empty() {
            for (sentence, entities) in document.sentences.iter().zip(mentions) {
                entities.retain(|m| {
                    !m.pronoun
                        || !discarded.contains(&[sentence.start + m.start, sentence.start + m.end])
                });
            }
        }
    }

    fn speaker(&self, id: &str) -> Option<Identity> {
        (self.cast.is_empty() || self.cast.contains(id))
            .then(|| self.ids.get(id).copied())
            .flatten()
    }

    /// Whether this character may be a speaker: anyone, or only the cast that was supplied.
    fn may_speak(&self, id: Identity) -> bool {
        self.cast.is_empty() || self.cast.contains(self.id(id))
    }

    fn id(&self, id: Identity) -> &str {
        &self.profiles[id].id
    }

    fn gender(&self, id: Identity) -> Option<Gender> {
        self.profiles[id].gender
    }
}

/// The one person whose name carries the title that `description` uses alone: “the Professor” is
/// Professor de Worms when nobody else in the text is a professor.
fn titled_bearer(
    description: &str,
    profiles: &[CharacterProfile],
    options: &Options,
) -> Option<String> {
    let title = description.strip_prefix("the ")?;
    if options.aliases.contains_key(description) {
        return None;
    }
    let same = |word: &str| {
        let word = word.trim_end_matches('.');
        word.eq_ignore_ascii_case(title)
            || title == "doctor" && word.eq_ignore_ascii_case("dr")
            || title == "professor" && word.eq_ignore_ascii_case("prof")
    };
    let mut bearers = profiles.iter().filter(|p| {
        !p.id.contains(' ')
            && p.aliases.iter().any(|alias| {
                let mut words = alias.split_whitespace();
                words
                    .next()
                    .is_some_and(|first| first.starts_with(char::is_uppercase) && same(first))
                    && words.next().is_some_and(|name| {
                        name.starts_with(char::is_uppercase) || name == "de" || name == "von"
                    })
            })
    });
    let bearer = bearers.next()?;
    bearers.next().is_none().then(|| bearer.id.clone())
}

fn bind_report_names(
    document: &Document<'_>,
    mentions: &mut [Vec<EntityCandidate>],
    profiles: &[CharacterProfile],
    options: &Options,
    inside_single_quote: impl Fn([usize; 2]) -> bool,
) -> bool {
    let fixed: BTreeSet<_> = profiles
        .iter()
        .map(|p| p.id.as_str())
        .chain(options.aliases.values().map(String::as_str))
        .collect();
    let mut parts = BTreeMap::<String, Option<Identity>>::new();
    for (id, profile) in profiles.iter().enumerate() {
        for alias in profile
            .aliases
            .iter()
            .filter(|a| a.starts_with(char::is_uppercase))
        {
            let name = identities::form(alias);
            let tokens: Vec<&str> = name
                .split_whitespace()
                .filter(|w| !ENGLISH.honorifics.contains(w))
                .collect();
            if names::is_lady(&tokens) {
                continue;
            }
            let mut tokens = tokens.into_iter();
            for part in [tokens.next(), tokens.next_back()].into_iter().flatten() {
                if fixed.contains(part) {
                    continue;
                }
                parts
                    .entry(part.to_owned())
                    .and_modify(|owner| {
                        if *owner != Some(id) {
                            *owner = None;
                        }
                    })
                    .or_insert(Some(id));
            }
        }
    }
    let mut changed = false;
    for (sentence, entities) in document.sentences.iter().zip(mentions) {
        for m in entities.iter_mut().filter(|m| !m.pronoun && !m.quoted) {
            let Some(&Some(id)) = parts.get(&m.normalized) else {
                continue;
            };
            let other_sex = document
                .register
                .gender(&m.normalized)
                .zip(profiles[id].gender)
                .is_some_and(|(own, full)| own != full);
            if identities::can_reassign(&m.text, &m.normalized, &profiles[id], options)
                && !other_sex
                && !names::is_lady_of(&profiles[id].id, &m.normalized)
                && !inside_single_quote([sentence.start + m.start, sentence.start + m.end])
                && !document.title_distinguishes(&m.normalized, &profiles[id].id)
                && crate::heuristic::dialogue::names_quoted_speaker(
                    sentence.text,
                    [m.start, m.end],
                    &sentence.quotes,
                    &ENGLISH,
                )
            {
                m.normalized.clone_from(&profiles[id].id);
                changed = true;
            }
        }
    }
    changed
}

pub(crate) fn resolve(
    words: &WordTable<'_>,
    document: &Document<'_>,
    options: &Options,
    context: &Context,
    mentions: &mut [Vec<EntityCandidate>],
    evidence: &mut DocumentEvidence,
) -> Result<()> {
    context.proceed()?;
    let text = words.text();
    let profiles = &mut evidence.characters;
    let dialogue = &mut evidence.dialogue;
    let trace = evidence.hypotheses.as_mut();
    let started = trace.as_ref().map(|_| std::time::Instant::now());
    let revised_tags = revise_names(document, mentions, profiles, options);
    revise_descriptions(document, mentions, profiles, options);
    recover_narrative_subjects(document, mentions);
    if !evidence.merging.reconstructs() && dialogue.lines.is_empty() && !text.contains('‘') {
        return Ok(());
    }

    if evidence.merging.reconstructs() && options.cast.is_empty() {
        let established: BTreeSet<_> = profiles.iter().map(|profile| profile.id.clone()).collect();
        for reporter in document.described_reporters(mentions, &ENGLISH) {
            if established.contains(&reporter.profile.id)
                || options.aliases.contains_key(&reporter.profile.id)
            {
                continue;
            }
            profiles.push(reporter.profile);
            for (sentence, mention) in reporter.mentions {
                let at = mentions[sentence].partition_point(|m| m.start < mention.start);
                mentions[sentence].insert(at, mention);
            }
        }
    }

    let mut additions = BTreeMap::new();
    let established: BTreeSet<_> = profiles.iter().map(|p| p.id.as_str()).collect();
    for line in &mut dialogue.lines {
        if let Some([start, end]) = line.tag_span {
            if let Some((_, id)) = revised_tags.range(start..end).next() {
                line.speaker = Some(profiles[*id].id.clone());
            }
            if let Some(speaker) = &line.speaker {
                if !established.contains(speaker.as_str()) {
                    additions.insert(speaker.clone(), BTreeSet::new());
                }
            }
        }
    }
    if evidence.merging.reconstructs() && options.cast.is_empty() {
        let mut proposed = BTreeSet::new();
        for (sentence, entities) in document.sentences.iter().zip(mentions.iter()) {
            if sentence.quotes.ranges().is_empty() {
                continue;
            }
            let pronominal_tag = sentence.pronouns.iter().any(|p| {
                matches!(p.text, "he" | "she")
                    && !sentence.quotes.inside(p.start)
                    && crate::heuristic::dialogue::names_quoted_speaker(
                        sentence.text,
                        [p.start, p.end],
                        &sentence.quotes,
                        &ENGLISH,
                    )
            });
            if pronominal_tag {
                if let Some(m) = speech::adjacent_subject(
                    text,
                    document,
                    mentions,
                    sentence.start.saturating_sub(140),
                    sentence.start,
                    true,
                )
                .map(|(m, _)| m)
                .filter(|m| {
                    !established.contains(m.normalized.as_str())
                        && !document.register.is_thing(&m.normalized)
                        && !ENGLISH.sentence_openers.contains(&m.normalized.as_str())
                        && !ENGLISH.honorifics.contains(&m.normalized.as_str())
                }) {
                    proposed.insert(m.normalized.as_str());
                }
            }
            for m in entities {
                if established.contains(m.normalized.as_str())
                    || additions.contains_key(&m.normalized)
                {
                    continue;
                }
                let reporter = !m.quoted
                    && crate::heuristic::dialogue::names_quoted_speaker(
                        sentence.text,
                        [m.start, m.end],
                        &sentence.quotes,
                        &ENGLISH,
                    );
                let addressed = crate::heuristic::dialogue::names_addressed_participant(
                    sentence.text,
                    m,
                    &sentence.quotes,
                );
                if (reporter || addressed)
                    && !ENGLISH.sentence_openers.contains(&m.normalized.as_str())
                    && !ENGLISH.honorifics.contains(&m.normalized.as_str())
                    && matches!(
                        kinds::classify(sentence.text, m, &document.register, &ENGLISH),
                        Kind::Person | Kind::Unknown
                    )
                {
                    proposed.insert(m.normalized.as_str());
                }
            }
        }
        let common = words.common(proposed.iter().copied());
        for id in proposed.into_iter().filter(|id| !common.contains(*id)) {
            additions.insert(id.to_string(), BTreeSet::new());
        }
    }
    for entities in mentions.iter() {
        for m in entities {
            if !m.pronoun {
                if let Some(aliases) = additions.get_mut(&m.normalized) {
                    aliases.insert(m.text.clone());
                }
            }
        }
        if additions.is_empty() {
            break;
        }
    }
    if text.contains('‘') || evidence.merging.reconstructs() && text.contains('\'') {
        for (sentence, entities) in document.sentences.iter().zip(mentions.iter()) {
            for m in entities.iter().filter(|m| {
                !m.pronoun
                    && !established.contains(m.normalized.as_str())
                    && !document.register.is_thing(&m.normalized)
            }) {
                if speech::introduces_single_quote(&sentence.text[m.end..], document.speech_verbs) {
                    additions
                        .entry(m.normalized.clone())
                        .or_insert_with(BTreeSet::new)
                        .insert(m.text.clone());
                }
            }
        }
    }
    profiles.extend(additions.into_iter().map(|(id, aliases)| CharacterProfile {
        gender: document.register.character_gender(&id, &aliases),
        id,
        aliases: aliases.into_iter().collect(),
        family: Vec::new(),
    }));

    context.proceed()?;
    let mut people = People::read(document, mentions, profiles, options);
    if evidence.merging.reconstructs() && !document.single_quotes.is_empty() {
        people.mark_single_quoted_mentions(document, mentions);
    }
    if evidence.merging.reconstructs() {
        dialogue.lines =
            reconstruct::recover(text, document, &people, std::mem::take(&mut dialogue.lines));
    }
    let recovered = speech::recover_quoted_reports(text, &people, &dialogue.lines);
    let speech::RecoveredQuotes {
        standalone,
        mut embedded,
        nested_spans,
    } = recovered;
    if !standalone.is_empty() {
        dialogue.lines.extend(standalone);
        dialogue.lines.sort_unstable_by_key(|line| line.span);
    }
    if evidence.merging.reconstructs() && options.cast.is_empty() {
        let singles = &document.single_quotes;
        let inside_single_quote = |span| speech::within_nested_quote(singles, span);
        let aliases_changed =
            bind_report_names(document, mentions, profiles, options, inside_single_quote);
        let reporters = if options.separate.is_empty() {
            let mut found =
                document.reported_epithets(mentions, &ENGLISH, options, inside_single_quote);
            let established: BTreeSet<_> = profiles.iter().map(|p| p.id.as_str()).collect();
            found.extend(
                document
                    .nominal_participants(mentions, &ENGLISH, inside_single_quote)
                    .into_iter()
                    .filter(|r| {
                        !options.aliases.contains_key(&r.profile.id)
                            && !established.contains(r.profile.id.as_str())
                    }),
            );
            found
        } else {
            Vec::new()
        };
        if aliases_changed || !reporters.is_empty() {
            let nominal_start = profiles.len();
            drop(people);
            for mut reporter in reporters {
                if let Some(id) = titled_bearer(&reporter.profile.id, profiles, options) {
                    for (_, mention) in &mut reporter.mentions {
                        mention.normalized.clone_from(&id);
                    }
                    reporter.profile.id = id;
                }
                if let Some(p) = profiles.iter_mut().find(|p| p.id == reporter.profile.id) {
                    p.aliases.extend(reporter.profile.aliases);
                    p.aliases.sort();
                    p.aliases.dedup();
                } else {
                    profiles.push(reporter.profile);
                }
                for (i, mention) in reporter.mentions {
                    let row = &mut mentions[i];
                    let at =
                        row.partition_point(|m| (m.start, m.end) < (mention.start, mention.end));
                    if !row[at..]
                        .iter()
                        .take_while(|m| (m.start, m.end) == (mention.start, mention.end))
                        .any(|m| m.normalized == mention.normalized)
                    {
                        row.insert(at, mention);
                    }
                }
            }
            people = People::read(document, mentions, profiles, options);
            people.nominal_start = nominal_start;
            if !singles.is_empty() {
                people.mark_single_quoted_mentions(document, mentions);
            }
        }
    }
    let scope = if evidence.merging.reconstructs() {
        speech::Reading::Expanded
    } else {
        speech::Reading::Baseline
    };
    let vocatives = if evidence.merging.reconstructs() && options.cast.is_empty() {
        addressees::read(text, &dialogue.lines, &nested_spans, &people, options)
    } else {
        Vec::new()
    };
    let quoted = speech::QuotedMentions {
        nested: &nested_spans,
        vocatives: &vocatives,
    };
    let threads = context.threads(text);
    context.proceed()?;
    let mut quote_rows = speech::reading(
        text,
        &people,
        &dialogue.lines,
        document,
        mentions,
        &quoted,
        scope,
        threads,
    )?;
    let earlier_rows = (evidence.merging == QuoteMerging::Guarded)
        .then(|| {
            speech::reading(
                text,
                &people,
                &dialogue.lines,
                document,
                mentions,
                &quoted,
                speech::Reading::Earlier,
                threads,
            )
        })
        .transpose()?;
    context.proceed()?;
    let preparation = started.map(|start| start.elapsed().as_nanos());
    let started = trace.as_ref().map(|_| std::time::Instant::now());
    let mut chosen = decode::speakers(
        &quote_rows,
        evidence.resolution,
        evidence.merging,
        false,
        threads,
    )?;
    if let Some(earlier_rows) = earlier_rows {
        let earlier = decode::speakers(
            &earlier_rows,
            evidence.resolution,
            evidence.merging,
            true,
            threads,
        )?;
        for (((selected, (prior, at_close)), row), line) in chosen
            .iter_mut()
            .zip(earlier.into_iter().zip(earlier_rows))
            .zip(&mut quote_rows)
            .zip(&dialogue.lines)
        {
            if let Some(prior) = prior.filter(|prior| {
                Some(*prior) != *selected
                    && at_close.protects_earlier_choice(*prior)
                    && row.choices.iter().any(|choice| choice.id.is_some())
            }) {
                let supported = row.report.is_some_and(|report| {
                    report.named
                        && report.identity.is_some()
                        && report.identity == *selected
                        && report.span[0] >= line.span[1]
                });
                if !supported {
                    *selected = Some(prior);
                    if !row.choices.iter().any(|choice| choice.id == *selected) {
                        row.choices.extend(
                            at_close
                                .choices
                                .into_iter()
                                .filter(|choice| choice.id == *selected),
                        );
                    }
                }
            }
        }
    }
    if evidence.merging.reconstructs() {
        for (line, report) in embedded.iter_mut().filter(|(_, r)| r.first_person) {
            let i = dialogue
                .lines
                .partition_point(|outer| outer.span[1] <= line.span[0]);
            let selected = chosen[i].filter(|&id| {
                line.speaker.as_deref() == Some(people.id(id))
                    || quote_rows[i]
                        .report
                        .is_some_and(|r| r.named && !r.first_person && r.identity == Some(id))
            });
            line.speaker = selected.map(|id| people.id(id).to_owned());
            line.tag_span = line.speaker.as_ref().map(|_| report.span);
        }
    }
    if let Some(trace) = trace {
        trace.preparation_ns = preparation.unwrap_or(0);
        trace.decoding_ns = started.map_or(0, |start| start.elapsed().as_nanos());
        trace
            .quotes
            .extend(dialogue.lines.iter().zip(&quote_rows).map(|(line, row)| {
                QuoteHypotheses {
                    span: line.span,
                    reporting_subject: row.report.map(|report| report.subject),
                    source_mentions: row.choices.iter().map(|c| c.source).collect(),
                    candidates: row
                        .choices
                        .iter()
                        .map(|candidate| {
                            (
                                candidate.id.map(|id| people.id(id).to_string()),
                                candidate.features,
                            )
                        })
                        .collect(),
                }
            }));
        trace
            .quotes
            .extend(embedded.iter().map(|(line, report)| QuoteHypotheses {
                span: line.span,
                reporting_subject: Some(report.subject),
                source_mentions: vec![line.speaker.as_ref().map(|_| report.subject)],
                candidates: vec![(line.speaker.clone(), [0.0; speech::FEATURE_COUNT])],
            }));
    }
    let mut grounded = BTreeMap::new();
    let mut listener_limits = Vec::with_capacity(dialogue.lines.len());
    let mut added_listeners = BTreeMap::new();
    for ((line, row), selected) in dialogue.lines.iter_mut().zip(&quote_rows).zip(chosen) {
        let old_speaker = line.speaker.take();
        line.speaker = selected.map(|id| people.id(id).to_string());
        if line.speaker != old_speaker || evidence.merging.reconstructs() && line.tag_span.is_none()
        {
            line.tag_span = selected.and_then(|id| {
                row.report
                    .filter(|report| report.named && report.identity == Some(id))
                    .map(|report| report.span)
            });
        }
        let recipient_group = row.multiple_addressees;
        if recipient_group {
            evidence.shared.insert(line.span);
        }
        if line.listener == line.speaker || recipient_group {
            line.listener = None;
        }
        let limit = if line.listener.is_some() {
            (row.listener_weight == 1.0).then_some(line.span[1])
        } else if !recipient_group {
            opening_addressee(text, document, mentions, &people, line, &nested_spans).map(
                |(mention, end)| {
                    let id = &mention.normalized;
                    if !people.ids.contains_key(id.as_str()) {
                        added_listeners
                            .entry(id.clone())
                            .or_insert_with(|| CharacterProfile {
                                id: id.clone(),
                                aliases: vec![mention.text.clone()],
                                gender: document.register.character_gender(id, [&mention.text]),
                                family: Vec::new(),
                            });
                    }
                    line.listener = Some(id.clone());
                    end
                },
            )
        } else {
            None
        };
        listener_limits.push(limit);
        if let (Some(id), Some(report)) = (selected, row.report) {
            if let Some(span) = report.pronoun.filter(|_| {
                report.identity == Some(id)
                    || row
                        .choices
                        .iter()
                        .any(|c| c.id == Some(id) && c.score >= 2.4)
            }) {
                grounded.insert(span, id);
            }
        }
    }

    // Embedded lines are still appended below, even for the span-only projection.
    if evidence.merging.reconstructs() && evidence.scope != DocumentScope::NamesAndSpeech {
        let joins = crate::heuristic::names_to_join(
            words,
            options,
            document,
            mentions,
            people.profiles,
            dialogue,
        );
        let cast = reread::Cast::new(&people, &joins, &document.register);
        let reading = reread::Reading::new(text, &dialogue.lines, &quote_rows, &cast, threads)?;
        if let Some(trace) = evidence.hypotheses.as_mut() {
            trace.rereading = dialogue
                .lines
                .iter()
                .zip(&reading.standing)
                .zip(reading.possible().zip(&reading.second))
                .map(|((line, standing), (row, chances))| Rereading {
                    span: line.span,
                    speaker: line.speaker.clone(),
                    tagged: standing.tagged,
                    exchange: standing.exchange,
                    possible: row
                        .into_iter()
                        .zip(chances)
                        .map(|((id, local), &chance)| (id.to_string(), local.to_vec(), chance))
                        .collect(),
                })
                .collect();
        }
        reading.name_speakers(&mut dialogue.lines, &reading.second);
        evidence.reading = Some(reading);
        evidence.joins = joins;
        evidence.nested = nested_spans.clone();
    }

    if let Some(reports) = &mut evidence.speaker_reports {
        use crate::heuristic::SpeakerCues;
        for (line, row) in dialogue.lines.iter().zip(&quote_rows) {
            let subject = row.report.map(|report| report.subject);
            let mention = line.speaker.as_deref().and_then(|speaker| {
                row.choices.iter().find_map(|candidate| {
                    let id = people.id(candidate.id?);
                    let joined = evidence.joins.get(id).map_or(id, String::as_str);
                    candidate.source.filter(|_| joined == speaker)
                })
            });
            if subject.is_some() || mention.is_some() {
                reports.insert(line.span, SpeakerCues { subject, mention });
            }
        }
        for (line, report) in &embedded {
            reports.insert(
                line.span,
                SpeakerCues {
                    subject: Some(report.subject),
                    mention: line.speaker.as_ref().map(|_| report.subject),
                },
            );
        }
    }

    evidence.addressed = dialogue
        .lines
        .iter()
        .zip(&listener_limits)
        .filter(|(line, limit)| line.listener.is_some() && limit.is_some())
        .map(|(line, _)| line.span)
        .collect();

    let participants: Vec<_> = dialogue
        .lines
        .iter()
        .zip(listener_limits)
        .flat_map(|(line, limit)| {
            let speaker = line.speaker.as_deref().filter(|_| {
                line.tag_span.is_some() && !text[line.span[0]..line.span[1]].contains('‘')
            });
            let listener = line.listener.as_deref().zip(limit);
            line.spoken_spans.iter().filter_map(move |&span| {
                (speaker.is_some() || listener.is_some()).then_some(SpeechParticipants {
                    span,
                    speaker,
                    listener,
                })
            })
        })
        .collect();
    context.proceed()?;
    ground_pronouns(
        document,
        mentions,
        &people,
        &grounded,
        &participants,
        &nested_spans,
    );
    profiles.extend(added_listeners.into_values());
    if !embedded.is_empty() {
        dialogue
            .lines
            .extend(embedded.into_iter().map(|(line, _)| line));
        dialogue.lines.sort_unstable_by_key(|line| line.span);
    }
    dialogue.unattributed = dialogue
        .lines
        .iter()
        .filter(|line| line.speaker.is_none() || line.listener.is_none())
        .count();
    Ok(())
}

fn opening_addressee<'a>(
    text: &str,
    document: &Document<'_>,
    mentions: &'a [Vec<EntityCandidate>],
    people: &People<'_>,
    line: &DialogueLine,
    nested_spans: &[[usize; 2]],
) -> Option<(&'a EntityCandidate, usize)> {
    let [start, end] = *line.spoken_spans.first()?;
    let content = text[start..end]
        .trim_start_matches(crate::heuristic::dialogue::quotes::is_quote_mark)
        .trim_start();
    let at = end - content.len();
    let i = document
        .sentences
        .partition_point(|s| s.start <= at)
        .checked_sub(1)?;
    let sentence = &document.sentences[i];
    let entity = mentions[i]
        .binary_search_by_key(&(at - sentence.start), |mention| mention.start)
        .ok()?;
    let mention = &mentions[i][entity];
    if !mention.quoted
        || mention.pronoun
        || speech::within_nested_quote(nested_spans, [at, sentence.start + mention.end])
        || Some(mention.normalized.as_str()) == line.speaker.as_deref()
        || ENGLISH
            .sentence_openers
            .contains(&mention.normalized.as_str())
        || !people.cast.is_empty() && !people.cast.contains(mention.normalized.as_str())
    {
        return None;
    }
    let address = text
        .get(sentence.start + mention.end..end)?
        .trim_start()
        .strip_prefix(',')?
        .trim_start();
    let word = address.split(|c: char| !c.is_alphabetic()).next()?;
    if !lists(SECOND_PERSON, word) {
        return None;
    }
    let recognized = people.ids.contains_key(mention.normalized.as_str());
    if !recognized
        && (!matches!(
            kinds::classify(sentence.text, mention, &document.register, &ENGLISH),
            Kind::Person | Kind::Unknown
        ) || !speech::adjacent_subject(
            text,
            document,
            mentions,
            start.saturating_sub(140),
            start,
            false,
        )
        .is_some_and(|(subject, _)| subject.normalized == mention.normalized))
    {
        return None;
    }
    Some((mention, end - address.len() + word.len()))
}

fn recover_narrative_subjects(document: &Document<'_>, mentions: &mut [Vec<EntityCandidate>]) {
    const MAX_REFERENCE_SENTENCES: usize = 3;
    let mut anchor: Option<(usize, Option<Gender>)> = None;
    for (i, sentence) in document.sentences.iter().enumerate() {
        if sentence.blank_line || !sentence.quotes.ranges().is_empty() {
            anchor = None;
        }
        if !sentence.quotes.ranges().is_empty() {
            continue;
        }
        let word = sentence.text.split(|c: char| !c.is_alphabetic()).next();
        let subject = match word {
            Some(word) if word.eq_ignore_ascii_case("she") => Some((word, "she", Gender::Feminine)),
            Some(word) if word.eq_ignore_ascii_case("he") => Some((word, "he", Gender::Masculine)),
            _ => None,
        };
        let Some((surface, pronoun, gender)) = subject else {
            anchor = match mentions[i].as_slice() {
                [candidate]
                    if !candidate.pronoun
                        && !document.register.is_thing(&candidate.normalized)
                        && crate::heuristic::events::narrative_subject(
                            sentence.text,
                            &mentions[i],
                        ) == Some(0) =>
                {
                    Some((i, None))
                }
                _ => None,
            };
            continue;
        };
        let Some((from, previous_pronoun)) =
            anchor.filter(|&(from, _)| i - from <= MAX_REFERENCE_SENTENCES)
        else {
            continue;
        };
        let candidate = &mentions[from][0];
        if !sentence.named().is_empty()
            || previous_pronoun.is_some_and(|previous| previous != gender)
            || document
                .register
                .title_gender(&candidate.normalized)
                .is_some_and(|title| title != gender)
        {
            anchor = None;
            continue;
        }
        if let Some(existing) = mentions[i]
            .first()
            .filter(|mention| mention.start < surface.len())
        {
            if existing.normalized != candidate.normalized
                || crate::heuristic::events::narrative_subject(sentence.text, &mentions[i])
                    != Some(0)
            {
                anchor = None;
            } else {
                anchor = Some((from, Some(gender)));
            }
            continue;
        }
        let mention = entities::Pronoun {
            text: pronoun,
            start: 0,
            end: surface.len(),
        }
        .mention(&candidate.normalized);
        if i - from == 1 && !sentence.paragraph_start
            || crate::heuristic::events::narrative_subject(
                sentence.text,
                std::slice::from_ref(&mention),
            ) == Some(0)
        {
            mentions[i].insert(0, mention);
            anchor = Some((from, Some(gender)));
        } else {
            anchor = None;
        }
    }
}

fn revise_descriptions(
    document: &Document<'_>,
    mentions: &mut [Vec<EntityCandidate>],
    profiles: &[CharacterProfile],
    options: &Options,
) {
    if !document.has_ambiguous_descriptions() {
        return;
    }
    let people = People::read(document, mentions, profiles, options);
    let anchors = &people.names;
    for (sentence, entities) in document.sentences.iter().zip(mentions) {
        for ([start, end], owners) in document.description_options(sentence) {
            if entities
                .iter()
                .chain(sentence.descriptions())
                .any(|m| start < m.end && m.start < end)
            {
                continue;
            }
            let a = sentence.start + start;
            let low = anchors.partition_point(|m| m.span[0] < a.saturating_sub(900));
            let high = anchors.partition_point(|m| m.span[0] < a.saturating_add(900));
            let mut scores = BTreeMap::<Identity, f32>::new();
            for m in anchors[low..high].iter().filter(|m| !m.quoted && m.direct) {
                if !owners.contains(people.id(m.id))
                    || !identities::can_reassign(
                        &sentence.text[start..end],
                        "",
                        &profiles[m.id],
                        options,
                    )
                {
                    continue;
                }
                let distance = a.abs_diff(m.span[0]) as f32;
                let score = 1.0 / (1.0 + distance / 130.0);
                scores
                    .entry(m.id)
                    .and_modify(|x| *x = x.max(score))
                    .or_insert(score);
            }
            let mut ranked: Vec<_> = scores.into_iter().collect();
            ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let Some(&(id, score)) = ranked.first() else {
                continue;
            };
            if score >= 0.48 && score - ranked.get(1).map_or(0.0, |(_, next)| *next) >= 0.28 {
                let at = entities.partition_point(|m| m.start < start);
                entities.insert(
                    at,
                    EntityCandidate {
                        text: sentence.text[start..end].to_string(),
                        normalized: people.id(id).to_string(),
                        start,
                        end,
                        pronoun: false,
                        quoted: sentence.quotes.inside(start),
                        supplied: None,
                    },
                );
            }
        }
    }
}

fn by_id(profiles: &[CharacterProfile]) -> BTreeMap<&str, Identity> {
    profiles
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect()
}

fn revise_names(
    document: &Document<'_>,
    mentions: &mut [Vec<EntityCandidate>],
    profiles: &[CharacterProfile],
    options: &Options,
) -> BTreeMap<usize, Identity> {
    let mut revised = BTreeMap::new();
    let mut names: BTreeMap<String, Vec<(Identity, usize)>> = BTreeMap::new();
    let mut full_at = BTreeMap::new();
    let ids = by_id(profiles);
    for (sentence, entities) in document.sentences.iter().zip(mentions.iter()) {
        for m in entities.iter().filter(|m| !m.pronoun && !m.quoted) {
            let Some(&id) = ids.get(m.normalized.as_str()) else {
                continue;
            };
            let name = identities::form(&m.text);
            let mut tokens = name.split_whitespace();
            let Some(first) = tokens
                .by_ref()
                .find(|word| !ENGLISH.honorifics.contains(word))
            else {
                continue;
            };
            if let Some(last) = tokens.last() {
                let position = sentence.start + m.start;
                full_at.insert(position, id);
                if names::tells_apart(first) || names::is_lady(&[first, last]) {
                    continue;
                }
                for word in [first, last] {
                    names
                        .entry(word.to_string())
                        .or_default()
                        .push((id, position));
                }
            }
        }
    }
    for anchors in names.values_mut() {
        anchors.sort_unstable_by_key(|&(_, pos)| pos);
    }

    let fixed: BTreeSet<_> = options.aliases.values().map(String::as_str).collect();
    for (sentence, entities) in document.sentences.iter().zip(mentions.iter_mut()) {
        for m in entities.iter_mut().filter(|m| !m.pronoun) {
            let position = sentence.start + m.start;
            if full_at.contains_key(&position)
                || fixed.contains(m.normalized.as_str())
                || !matches!(
                    kinds::classify(sentence.text, m, &document.register, &ENGLISH),
                    Kind::Person | Kind::Unknown
                )
                || !sentence
                    .named()
                    .binary_search_by_key(&m.start, |name| name.start)
                    .is_ok_and(|i| sentence.named()[i].end == m.end)
            {
                continue;
            }
            let normalized = identities::form(&m.text);
            let titled = normalized
                .split_whitespace()
                .next()
                .is_some_and(|w| ENGLISH.honorifics.contains(&w));
            let mut words = normalized
                .split_whitespace()
                .filter(|w| !ENGLISH.honorifics.contains(w));
            let (Some(word), None) = (words.next(), words.next()) else {
                continue;
            };
            let Some(anchors) = names.get(word) else {
                continue;
            };
            let at = anchors.partition_point(|&(_, other)| other < position);
            let nearest = anchors[at.saturating_sub(12)..(at + 12).min(anchors.len())]
                .iter()
                .filter(|&&(id, _)| {
                    let full = &profiles[id].id;
                    // `separate_wives` has already decided whether “Mrs. Joe” is Mrs. Joe Wexley.
                    let husbands = titled && names::is_wife(full) && !full.ends_with(word);
                    !husbands
                        && (titled || !names::is_lady_of(full, word))
                        && !document.title_distinguishes(&m.normalized, full)
                        && identities::can_reassign(&m.text, &m.normalized, &profiles[id], options)
                });
            let mut candidates: BTreeMap<Identity, f32> = BTreeMap::new();
            for &(id, other) in nearest {
                let distance = position.abs_diff(other) as f32;
                let mut score = 2.8 / (1.0 + distance / 180.0);
                if profiles[id].id == m.normalized {
                    score += 0.55;
                }
                match (document.register.gender(&m.normalized), profiles[id].gender) {
                    (Some(a), Some(b)) if a == b => score += 0.35,
                    (Some(_), Some(_)) => score -= 1.95,
                    (Some(_), None) if titled => score -= 1.85,
                    _ => {}
                }
                candidates
                    .entry(id)
                    .and_modify(|s| *s = s.max(score))
                    .or_insert(score);
            }
            let mut order = candidates.into_iter().collect::<Vec<_>>();
            order.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let Some(&(best, score)) = order.first() else {
                continue;
            };
            let margin = score - order.get(1).map_or(0.0, |(_, score)| *score);
            if profiles[best].id != m.normalized && score >= 1.05 && margin >= 0.72 {
                m.normalized.clone_from(&profiles[best].id);
                revised.insert(position, best);
            }
        }
    }
    revised
}

#[derive(Clone, Copy)]
struct SpeechParticipants<'a> {
    span: [usize; 2],
    speaker: Option<&'a str>,
    listener: Option<(&'a str, usize)>,
}

fn ground_pronouns(
    document: &Document<'_>,
    mentions: &mut [Vec<EntityCandidate>],
    people: &People<'_>,
    grounded: &BTreeMap<[usize; 2], Identity>,
    spoken: &[SpeechParticipants<'_>],
    nested_spans: &[[usize; 2]],
) {
    for (sentence, entities) in document.sentences.iter().zip(mentions) {
        let start = sentence.start;
        let end = start + sentence.text.len();
        for (&[a, b], &id) in grounded.range([start, 0]..[end, 0]) {
            if b > end {
                continue;
            }
            let (a, b) = (a - start, b - start);
            if let Some(m) = entities.iter_mut().find(|m| m.start == a && m.end == b) {
                if m.pronoun {
                    m.normalized = people.id(id).to_string();
                }
            } else if !entities.iter().any(|m| a < m.end && m.start < b) {
                if let Some(pronoun) = sentence
                    .pronouns
                    .iter()
                    .find(|p| p.start == a && p.end == b)
                {
                    let m = pronoun.mention(people.id(id));
                    let at = entities.partition_point(|other| other.start < a);
                    entities.insert(at, m);
                }
            }
        }
        let first = spoken.partition_point(|frame| frame.span[1] <= start);
        let possible = &spoken[first..];
        if !possible.first().is_some_and(|frame| frame.span[0] < end) {
            continue;
        }
        for (forms, address) in [
            (ENGLISH.first_person_pronouns, false),
            (SECOND_PERSON, true),
        ] {
            if !possible
                .iter()
                .take_while(|frame| frame.span[0] < end)
                .any(|frame| {
                    if address {
                        frame.listener.is_some()
                    } else {
                        frame.speaker.is_some()
                    }
                })
            {
                continue;
            }
            for mut pronoun in
                entities::personal_mentions(sentence.text, forms, "", &Default::default())
            {
                if pronoun.text.eq_ignore_ascii_case("our") {
                    continue;
                }
                let a = start + pronoun.start;
                let b = start + pronoun.end;
                let cut = possible.partition_point(|frame| frame.span[0] <= a);
                let Some(frame) = cut.checked_sub(1).map(|i| possible[i]) else {
                    continue;
                };
                let referent = if address {
                    frame
                        .listener
                        .filter(|&(_, end)| b <= end)
                        .map(|(id, _)| id)
                } else {
                    frame.speaker
                };
                let Some(id) = referent else {
                    continue;
                };
                if b > frame.span[1]
                    || !sentence.quotes.inside(pronoun.start)
                    || speech::within_nested_quote(nested_spans, [a, b])
                {
                    continue;
                }
                let at = entities.partition_point(|m| m.start < pronoun.start);
                if at
                    .checked_sub(1)
                    .is_some_and(|i| entities[i].end > pronoun.start)
                    || entities.get(at).is_some_and(|m| m.start < pronoun.end)
                {
                    continue;
                }
                pronoun.normalized = id.to_string();
                pronoun.quoted = true;
                entities.insert(at, pronoun);
            }
        }
    }
}
