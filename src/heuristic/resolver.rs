mod decode;
mod model;
mod speech;

use super::coreference::{Document, Sentence};
use super::entities::{self, EntityCandidate};
use super::identities;
use super::kinds::{self, Kind};
use super::pack::ENGLISH;
use super::DocumentEvidence;
use crate::{CharacterProfile, DialogueLine, Gender, Options};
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
const SECOND_PERSON: &[&str] = &["you", "your", "yours", "yourself"];

/// Candidate scores before sequence decoding, indexed by source span.
#[doc(hidden)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct QuoteHypotheses {
    pub span: [usize; 2],
    pub candidates: Vec<(Option<String>, [f32; speech::FEATURE_COUNT])>,
}

/// Diagnostic scores and phase timings from the document resolver.
#[doc(hidden)]
#[derive(Default)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub struct ResolutionTrace {
    pub quotes: Vec<QuoteHypotheses>,
    pub preparation_ns: u128,
    pub decoding_ns: u128,
}

#[derive(Clone, Copy)]
struct Occurrence {
    span: [usize; 2],
    id: Identity,
    quoted: bool,
    direct: bool,
}

struct People<'a> {
    ids: BTreeMap<&'a str, Identity>,
    profiles: &'a [CharacterProfile],
    names: Vec<Occurrence>,
    frequency: Vec<u8>,
    cast: BTreeSet<&'a str>,
    narrator: Option<Identity>,
}

pub(super) fn asserted_aliases(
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
            // An unresolved entry also marks an alias on the current path.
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
        let ids: BTreeMap<_, _> = profiles
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect();
        let narrator = document.narrator().and_then(|id| ids.get(id).copied());
        let mut names = Vec::new();
        let mut frequency = vec![0u8; profiles.len()];
        for (sentence, entities) in document.sentences.iter().zip(mentions) {
            for m in entities {
                let Some(&id) = ids.get(m.normalized.as_str()) else {
                    continue;
                };
                if !m.pronoun && !m.quoted {
                    frequency[id] = (frequency[id] + 1).min(30);
                }
                names.push(Occurrence {
                    span: [sentence.start + m.start, sentence.start + m.end],
                    id,
                    quoted: m.quoted,
                    direct: !m.pronoun,
                });
            }
        }
        Self {
            ids,
            profiles,
            names,
            frequency,
            cast: options
                .cast
                .iter()
                .map(|member| member.id.as_str())
                .collect(),
            narrator,
        }
    }

    fn speaker(&self, id: &str) -> Option<Identity> {
        (self.cast.is_empty() || self.cast.contains(id))
            .then(|| self.ids.get(id).copied())
            .flatten()
    }

    fn id(&self, id: Identity) -> &str {
        &self.profiles[id].id
    }

    fn gender(&self, id: Identity) -> Option<Gender> {
        self.profiles[id].gender
    }
}

pub(super) fn resolve(
    text: &str,
    document: &Document<'_>,
    options: &Options,
    mentions: &mut [Vec<EntityCandidate>],
    evidence: &mut DocumentEvidence,
) {
    let profiles = &mut evidence.characters;
    let dialogue = &mut evidence.dialogue;
    let trace = evidence.hypotheses.as_mut();
    let started = trace.as_ref().map(|_| std::time::Instant::now());
    let revised_tags = revise_names(document, mentions, profiles, options);
    revise_descriptions(document, mentions, profiles, options);
    recover_narrative_subjects(document, mentions);
    if dialogue.lines.is_empty() && !text.contains('‘') {
        return;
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
                    additions.insert(
                        speaker.clone(),
                        (document.register.gender(speaker), BTreeSet::new()),
                    );
                }
            }
        }
    }
    for entities in mentions.iter() {
        for m in entities {
            if !m.pronoun {
                if let Some((_, aliases)) = additions.get_mut(&m.normalized) {
                    aliases.insert(m.text.clone());
                }
            }
        }
        if additions.is_empty() {
            break;
        }
    }
    if text.contains('‘') {
        for (sentence, entities) in document.sentences.iter().zip(mentions.iter()) {
            for m in entities.iter().filter(|m| {
                !m.pronoun
                    && !established.contains(m.normalized.as_str())
                    && !document.register.is_thing(&m.normalized)
            }) {
                if speech::introduces_single_quote(&sentence.text[m.end..]) {
                    additions
                        .entry(m.normalized.clone())
                        .or_insert_with(|| {
                            (document.register.gender(&m.normalized), BTreeSet::new())
                        })
                        .1
                        .insert(m.text.clone());
                }
            }
        }
    }
    profiles.extend(
        additions
            .into_iter()
            .map(|(id, (gender, aliases))| CharacterProfile {
                id,
                aliases: aliases.into_iter().collect(),
                gender,
                family: Vec::new(),
            }),
    );

    let people = People::read(document, mentions, profiles, options);
    let recovered = speech::recover_quoted_reports(text, &people, &dialogue.lines);
    let speech::RecoveredQuotes {
        standalone,
        embedded,
        nested_spans,
    } = recovered;
    if !standalone.is_empty() {
        dialogue.lines.extend(standalone);
        dialogue.lines.sort_unstable_by_key(|line| line.span);
    }
    let quote_rows = speech::reading(
        text,
        &people,
        &dialogue.lines,
        document,
        mentions,
        &nested_spans,
    );
    let preparation = started.map(|start| start.elapsed().as_nanos());
    let started = trace.as_ref().map(|_| std::time::Instant::now());
    let chosen = decode::speakers(&quote_rows, evidence.resolution);
    if let Some(trace) = trace {
        trace.preparation_ns = preparation.unwrap_or(0);
        trace.decoding_ns = started.map_or(0, |start| start.elapsed().as_nanos());
        trace
            .quotes
            .extend(dialogue.lines.iter().zip(&quote_rows).map(|(line, row)| {
                QuoteHypotheses {
                    span: line.span,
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
            .extend(embedded.iter().map(|line| QuoteHypotheses {
                span: line.span,
                candidates: vec![(line.speaker.clone(), [0.0; speech::FEATURE_COUNT])],
            }));
    }
    let mut grounded = BTreeMap::new();
    let mut listener_limits = Vec::with_capacity(dialogue.lines.len());
    let mut added_listeners = BTreeMap::new();
    for ((line, row), selected) in dialogue.lines.iter_mut().zip(&quote_rows).zip(chosen) {
        let old_speaker = line.speaker.take();
        line.speaker = selected.map(|id| people.id(id).to_string());
        if line.speaker != old_speaker {
            line.tag_span = selected.and_then(|id| {
                row.report
                    .filter(|report| report.named && report.identity == Some(id))
                    .map(|report| report.span)
            });
        }
        let recipient_group = row.multiple_addressees;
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
                                gender: document.register.gender(id),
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
        dialogue.lines.extend(embedded);
        dialogue.lines.sort_unstable_by_key(|line| line.span);
    }
    dialogue.unattributed = dialogue
        .lines
        .iter()
        .filter(|line| line.speaker.is_none() || line.listener.is_none())
        .count();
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
        .trim_start_matches(crate::heuristic::quotes::is_quote_mark)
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
    if !SECOND_PERSON.iter().any(|p| word.eq_ignore_ascii_case(p)) {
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
        )
        .is_some_and(|subject| subject.normalized == mention.normalized))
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
                        && super::events::narrative_subject(sentence.text, &mentions[i])
                            == Some(0) =>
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
                || super::events::narrative_subject(sentence.text, &mentions[i]) != Some(0)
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
            || super::events::narrative_subject(sentence.text, std::slice::from_ref(&mention))
                == Some(0)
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
        for ([start, end], owners) in document.description_options(sentence, &ENGLISH) {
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
                    },
                );
            }
        }
    }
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
    let ids: BTreeMap<_, _> = profiles
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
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
                    identities::can_reassign(&m.text, &m.normalized, &profiles[id], options)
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
                if let Some(pronoun) = entities::extract_pronouns(&sentence.text[a..b], &ENGLISH)
                    .iter()
                    .find(|p| p.start == 0 && p.end == b - a)
                {
                    let mut m = pronoun.mention(people.id(id));
                    m.start = a;
                    m.end = b;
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
