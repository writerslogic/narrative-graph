use super::{Identity, Occurrence, People};
use crate::heuristic::entities::coreference::Document;
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{among, lists, ENGLISH};
use crate::text::ceil_char_boundary;
use crate::{DialogueLine, Gender, Result};
use std::collections::BTreeMap;

const WINDOW: usize = 1_350;
pub(super) const MAX_CANDIDATES: usize = 10;
const REPORT_WINDOW: usize = 180;
const ANCHOR_DISTANCE: usize = 5_000;
const EXTRA_CANDIDATES: usize = 6;
const NEARBY_MENTIONS: usize = 16;
pub(super) const FEATURE_COUNT: usize = 28;

#[derive(Clone, Copy)]
pub(super) struct Report {
    pub identity: Option<Identity>,
    pub span: [usize; 2],
    pub subject: [usize; 2],
    pub pronoun: Option<[usize; 2]>,
    pub named: bool,
    pub resume: bool,
    pub first_person: bool,
    gender: Option<Gender>,
    anonymous: bool,
}

impl Report {
    /// Whether the tag gives the line to “someone”, or to a person who cannot be a speaker here.
    pub fn names_no_one(&self) -> bool {
        self.anonymous || self.named && self.identity.is_none()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Candidate {
    pub source: Option<[usize; 2]>,
    pub id: Option<Identity>,
    pub score: f32,
    pub features: [f32; FEATURE_COUNT],
}

pub(super) struct Turn {
    pub choices: Vec<Candidate>,
    pub listener: Option<Identity>,
    pub listener_weight: f32,
    pub multiple_addressees: bool,
    pub report: Option<Report>,
    pub starts_exchange: bool,
    pub new_paragraph: bool,
    pub responds: bool,
    pub continuity: f32,
}

impl Turn {
    pub(super) fn protects_earlier_choice(&self, id: Identity) -> bool {
        if self
            .report
            .is_some_and(|report| report.named && report.identity == Some(id))
        {
            return true;
        }
        let Some((first, other)) = self.choices.split_first() else {
            return false;
        };
        first.id == Some(id)
            && first.score >= other.iter().map(|c| c.score).fold(0.0, f32::max) + 1.0
            && (first.features[2] >= 1.45 || first.features[4] >= 1.0)
    }
}

struct Evidence {
    speaker: Option<Identity>,
    tag: Option<Identity>,
    tag_subject: Option<[usize; 2]>,
    fixed: bool,
    listener: Option<Identity>,
    listener_weight: f32,
    multiple_addressees: bool,
    report: Option<Report>,
    starts_exchange: bool,
    new_paragraph: bool,
    responds: bool,
    continuity: f32,
    before: usize,
    after: usize,
    focal_subject: Option<(Identity, [usize; 2])>,
    addressed: Option<Occurrence>,
}

struct Voice {
    id: Identity,
    count: usize,
    subject: Option<[usize; 2]>,
}

impl Evidence {
    fn speaker_source(&self, id: Identity) -> Option<[usize; 2]> {
        self.report
            .filter(|r| r.identity == Some(id))
            .map(|r| r.subject)
            .or_else(|| self.tag_subject.filter(|_| self.tag == Some(id)))
    }
}

#[derive(Clone, Copy, Default)]
struct Compatibility {
    source: Option<[usize; 2]>,
    name: f32,
    mention: f32,
    action: f32,
    anchor: f32,
    reply: f32,
    parity: f32,
    address: bool,
    before: f32,
    after: f32,
    previous_tag: f32,
    next_tag: f32,
    in_quote: bool,
}

pub(super) fn introduces_single_quote(tail: &str, speech_verbs: &[&str]) -> bool {
    let Some(verb) = words(tail, 0).next() else {
        return false;
    };
    tail[..verb.span[0]].chars().all(char::is_whitespace)
        && is_word(verb.text, speech_verbs)
        && tail[verb.span[1]..]
            .trim_start_matches([',', ':', ' ', '\t'])
            .starts_with(['‘', '\''])
}

#[derive(Default)]
pub(super) struct RecoveredQuotes {
    pub standalone: Vec<DialogueLine>,
    pub embedded: Vec<(DialogueLine, Report)>,
    pub nested_spans: Vec<[usize; 2]>,
}

pub(super) fn recover_quoted_reports(
    text: &str,
    people: &People<'_>,
    existing: &[DialogueLine],
) -> RecoveredQuotes {
    let mut recovered = RecoveredQuotes::default();
    for [start, end] in paired_single_quotes(text, false) {
        let content = quote_content(&text[start..end]);
        if content.is_empty() || !content.chars().any(char::is_alphabetic) {
            continue;
        }
        let first = existing.partition_point(|line| line.span[1] <= start);
        let parent = existing.get(first).filter(|line| line.span[0] < end);
        let container = parent.and_then(|line| {
            line.spoken_spans
                .iter()
                .find(|span| span[0] < start && end < span[1])
        });
        if parent.is_some() && container.is_none() {
            continue;
        }
        if container.is_some() {
            recovered.nested_spans.push([start, end]);
        }
        let floor = container.map_or_else(
            || first.checked_sub(1).map_or(0, |i| existing[i].span[1]),
            |span| span[0],
        );
        let ceiling = container.map_or_else(
            || existing.get(first).map_or(text.len(), |line| line.span[0]),
            |span| span[1],
        );
        let a = ceil_char_boundary(text, floor.max(start.saturating_sub(REPORT_WINDOW)));
        let b = ceil_char_boundary(text, ceiling.min(end.saturating_add(REPORT_WINDOW)));
        let after = content
            .ends_with([',', '!', '?', '.', '…'])
            .then(|| report(text, people, end, b, true, container.is_some()))
            .flatten();
        let report = after.or_else(|| {
            report(text, people, a, start, false, container.is_some()).filter(|cue| {
                let tail = text[cue.span[1]..start].trim();
                matches!(tail, "," | ":")
                    || tail.is_empty() && content.ends_with(['.', '!', '?', '…'])
            })
        });
        if let Some(cue) = report {
            let id = if cue.first_person && container.is_some() {
                parent
                    .filter(|outer| outer.tag_span.is_some())
                    .and_then(|outer| outer.speaker.as_deref())
                    .and_then(|id| people.speaker(id))
            } else {
                cue.identity.filter(|_| cue.named)
            };
            if id.is_some() || container.is_some() && cue.pronoun.is_some() {
                let line = DialogueLine {
                    speaker: id.map(|id| people.id(id).to_string()),
                    listener: None,
                    span: [start, end],
                    spoken_spans: vec![[start, end]],
                    tag_span: id.map(|_| cue.span),
                    supplied: false,
                    confidence: None,
                    listener_confidence: None,
                    possible_speakers: Vec::new(),
                };
                if container.is_some() {
                    recovered.embedded.push((line, cue));
                } else {
                    recovered.standalone.push(line);
                }
            }
        }
    }
    for &[start, end] in existing.iter().flat_map(|line| &line.spoken_spans) {
        plain_nested_quotes(
            &text[start..end],
            start,
            people.speech_verbs,
            &mut recovered.nested_spans,
        );
    }
    recovered.nested_spans.sort_unstable();
    let mut merged: Vec<[usize; 2]> = Vec::with_capacity(recovered.nested_spans.len());
    for span in recovered.nested_spans {
        match merged.last_mut() {
            Some(last) if span[0] < last[1] => last[1] = last[1].max(span[1]),
            _ => merged.push(span),
        }
    }
    recovered.nested_spans = merged;
    recovered
}

pub(super) fn paired_single_quotes(
    text: &str,
    straight: bool,
) -> impl Iterator<Item = [usize; 2]> + '_ {
    let mut open = None;
    // Every curly mark begins with this byte, which occurs nowhere inside another character.
    let marks = text
        .bytes()
        .enumerate()
        .filter(|&(_, b)| b == b'\'' || b == 0xE2);
    marks.filter_map(move |(at, _)| {
        let mark = text[at..].chars().next()?;
        if mark != '‘' && mark != '’' && !(straight && mark == '\'') {
            return None;
        }
        let end = at + mark.len_utf8();
        let tail = &text[end..];
        if mark == '‘' {
            open = Some((at, '’'));
            return None;
        }
        if mark == '\''
            && tail.starts_with(char::is_alphabetic)
            && (at == 0
                || text[..at]
                    .ends_with(|c: char| c.is_whitespace() || matches!(c, ':' | ',' | '—')))
            && !open.is_some_and(|(_, close)| close == '’')
        {
            let first = tail
                .split(|c: char| !c.is_alphabetic())
                .next()
                .unwrap_or("");
            if among(
                &["tis", "twas", "em", "til", "cause", "bout", "round"],
                first,
            ) {
                return None;
            }
            open = Some((at, mark));
            return None;
        }
        let (start, close) = open?;
        if mark != close {
            return None;
        }
        if tail.starts_with(char::is_alphabetic)
            || (text[..at].ends_with(['s', 'S'])
                && tail.starts_with(char::is_whitespace)
                && tail.trim_start().starts_with(char::is_lowercase))
        {
            return None;
        }
        open = None;
        (end - start <= 12_000 && !text[start..end].contains("\n\n")).then_some([start, end])
    })
}

fn plain_nested_quotes(
    body: &str,
    offset: usize,
    speech_verbs: &[&str],
    ranges: &mut Vec<[usize; 2]>,
) {
    let mut open = None;
    for (at, _) in body.match_indices('\'') {
        let before = &body[..at];
        let after = &body[at + 1..];
        if after.starts_with(char::is_alphanumeric) {
            if open.is_none()
                && before.ends_with(|c: char| c.is_whitespace() || matches!(c, ',' | ':'))
            {
                let head = before[ceil_char_boundary(before, at.saturating_sub(REPORT_WINDOW))..]
                    .trim_end();
                let punctuated = head.ends_with([',', ':']);
                let clause = head
                    .trim_end_matches([',', ':'])
                    .rsplit(|c| {
                        matches!(c, '.' | '!' | '?' | ';' | '\n')
                            || crate::heuristic::dialogue::quotes::is_quote_mark(c)
                    })
                    .next()
                    .unwrap_or("");
                if words(clause, 0)
                    .rev()
                    .take(if punctuated { 4 } else { 1 })
                    .any(|w| {
                        is_word(w.text, speech_verbs)
                            || crate::heuristic::events::is_communication_verb(w.text)
                    })
                {
                    open = Some(at);
                }
            }
        } else if let Some(start) = open {
            let next = words(after, 0).next().map(|word| word.text);
            let possessive = before.ends_with(['s', 'S'])
                && after.trim_start().starts_with(char::is_lowercase)
                && !next.is_some_and(|word| is_word(word, &["and", "but", "then", "or"]));
            if !possessive {
                ranges.push([offset + start, offset + at + 1]);
                open = None;
            }
        }
    }
    // An unresolved end still limits where the outer participants can be grounded.
    if let Some(start) = open {
        ranges.push([offset + start, offset + body.len()]);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    Baseline,
    Expanded,
    Earlier,
}

pub(super) struct QuotedMentions<'a> {
    pub nested: &'a [[usize; 2]],
    pub vocatives: &'a [Option<Occurrence>],
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reading(
    text: &str,
    people: &People<'_>,
    lines: &[DialogueLine],
    document: &Document<'_>,
    mentions: &[Vec<EntityCandidate>],
    quoted: &QuotedMentions<'_>,
    scope: Reading,
    threads: usize,
) -> Result<Vec<Turn>> {
    let nested_spans = quoted.nested;
    let vocatives = quoted.vocatives;
    let earlier = scope == Reading::Earlier;
    let narrator_source = people.narrator.and_then(|id| {
        people
            .names
            .iter()
            .find(|m| {
                m.id == id
                    && !m.quoted
                    && !m.direct
                    && is_word(&text[m.span[0]..m.span[1]], ENGLISH.first_person_pronouns)
            })
            .map(|m| m.span)
    });
    let mut addresses = Vec::new();
    if scope != Reading::Baseline {
        for (sentence, entities) in document.sentences.iter().zip(mentions) {
            for m in entities {
                if !crate::heuristic::dialogue::names_addressed_participant(
                    sentence.text,
                    m,
                    &sentence.quotes,
                ) {
                    continue;
                }
                let span = [sentence.start + m.start, sentence.start + m.end];
                if !within_nested_quote(nested_spans, span) {
                    if let Some(id) = people.speaker(&m.normalized) {
                        addresses.push(Occurrence {
                            id,
                            span,
                            quoted: true,
                            direct: true,
                            narrated: true,
                        });
                    }
                }
            }
        }
    }
    let evidence = crate::parallel::ranges(lines.len(), threads, |range| {
        let read = |i: usize| {
            let line = &lines[i];
            let mut local = evidence(text, people, lines, i, line, nested_spans, earlier);
            if scope != Reading::Baseline {
                if let Some((old, cue)) = local.tag_subject.zip(local.report) {
                    if cue.named
                        && cue.identity.is_some()
                        && old[0] == cue.subject[0]
                        && old[1] < cue.subject[1]
                        && crate::heuristic::relations::opens_possessive(text, old[1], &ENGLISH)
                    {
                        local.tag = cue.identity;
                        local.speaker = cue.identity;
                        local.tag_subject = Some(cue.subject);
                        local.fixed = true;
                    }
                }
            }
            if local.addressed.is_none() && !local.multiple_addressees {
                let first = addresses.partition_point(|m| m.span[0] < line.span[0]);
                let mut here = addresses[first..]
                    .iter()
                    .take_while(|m| m.span[1] <= line.span[1])
                    .filter(|m| {
                        line.spoken_spans
                            .iter()
                            .any(|&[a, b]| a <= m.span[0] && m.span[1] <= b)
                    });
                if let Some(&address) = here.next() {
                    if Some(address.id) != local.tag && here.all(|m| m.id == address.id) {
                        local.listener = Some(address.id);
                        local.listener_weight = 1.0;
                        local.addressed = Some(address);
                    }
                }
            }
            if local.report.is_none() {
                local.focal_subject =
                    adjacent_subject(text, document, mentions, local.before, line.span[0], false)
                        .and_then(|(m, span)| people.speaker(&m.normalized).map(|id| (id, span)));
            }
            local
        };
        Ok(range.map(read).collect::<Vec<_>>())
    })?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let anchors: Vec<_> = evidence
        .iter()
        .enumerate()
        .filter_map(|(i, local)| {
            let tagged = local.tag.or_else(|| {
                local
                    .report
                    .filter(|report| scope != Reading::Baseline && report.named)
                    .and_then(|report| report.identity)
            });
            tagged.map(|id| (i, id))
        })
        .collect();
    let mut voices = BTreeMap::new();
    for &(turn, id) in &anchors {
        let voice = voices.entry(id).or_insert(Voice {
            id,
            count: 0,
            subject: None,
        });
        voice.count += 1;
        voice.subject = voice.subject.or_else(|| evidence[turn].speaker_source(id));
    }
    let mut voices: Vec<_> = voices.into_values().collect();
    voices.sort_unstable_by_key(|voice| (std::cmp::Reverse(voice.count), voice.id));
    let scenes = scenes(&evidence, if earlier { &[] } else { &anchors });
    let turns = crate::parallel::ranges(lines.len(), threads, |range| {
        let mut earlier_frequency = earlier.then(|| vec![0u8; people.frequency.len()]);
        let mut observed = 0;
        // How often each character was named before this line ended.
        let mut observe = |i: usize, frequency: &mut Vec<u8>| {
            while let Some(mention) = people
                .names
                .get(observed)
                .filter(|m| m.span[0] < lines[i].span[1])
            {
                if mention.span[1] <= lines[i].span[1] && mention.narrated && !mention.quoted {
                    frequency[mention.id] = (frequency[mention.id] + 1).min(30);
                }
                observed += 1;
            }
        };
        if let Some(frequency) = &mut earlier_frequency {
            (0..range.start).for_each(|i| observe(i, frequency));
        }
        let mut at = scenes.partition_point(|scene| scene.turns.end <= range.start);
        let read = |i: usize| {
            let local = &evidence[i];
            if let Some(frequency) = &mut earlier_frequency {
                observe(i, frequency);
            }
            at += usize::from(scenes[at].turns.end <= i);
            let Scene { turns, speakers } = &scenes[at];
            let scene = turns.start..if earlier { i + 1 } else { turns.end };
            let cut = anchors.partition_point(|&(turn, _)| turn < i);
            let ceiling = if earlier {
                cut
            } else {
                (cut + 8).min(anchors.len())
            };
            let around = &anchors[cut.saturating_sub(8)..ceiling];
            let choices = if let Some(id) = local.tag.filter(|_| local.fixed) {
                vec![Candidate {
                    id: Some(id),
                    source: local.report.map(|cue| cue.subject),
                    score: 0.0,
                    features: [0.0; FEATURE_COUNT],
                }]
            } else if local.report.is_some_and(|report| report.names_no_one())
                || !people.cast.is_empty()
                    && lines[i]
                        .tag_span
                        .is_some_and(|tag| !earlier || tag[1] <= lines[i].span[1])
                    && local.tag.is_none()
            {
                vec![Candidate {
                    id: None,
                    source: None,
                    score: 0.0,
                    features: [0.0; FEATURE_COUNT],
                }]
            } else {
                shortlist(
                    text,
                    people,
                    lines,
                    &evidence,
                    i,
                    scene,
                    around,
                    speakers,
                    vocatives,
                    narrator_source,
                    &voices[..if earlier { 0 } else { voices.len().min(3) }],
                    earlier_frequency.as_deref().unwrap_or(&people.frequency),
                    scope,
                )
            };
            Turn {
                choices,
                listener: local.listener,
                listener_weight: local.listener_weight,
                multiple_addressees: local.multiple_addressees,
                report: local.report,
                starts_exchange: local.starts_exchange,
                new_paragraph: local.new_paragraph,
                responds: local.responds,
                continuity: local.continuity,
            }
        };
        Ok(range.map(read).collect::<Vec<_>>())
    })?;
    Ok(turns.into_iter().flatten().collect())
}

/// A stretch of dialogue without a section break, and who is known to speak most in it.
struct Scene {
    turns: std::ops::Range<usize>,
    speakers: Vec<(Identity, Vec<usize>)>,
}

fn scenes(evidence: &[Evidence], anchors: &[(usize, Identity)]) -> Vec<Scene> {
    let mut scenes = Vec::new();
    let mut start = 0;
    while start < evidence.len() {
        let end = evidence[start + 1..]
            .iter()
            .position(|local| local.starts_exchange)
            .map_or(evidence.len(), |step| start + 1 + step);
        let first = anchors.partition_point(|&(turn, _)| turn < start);
        let last = anchors.partition_point(|&(turn, _)| turn < end);
        let mut by_speaker = BTreeMap::<Identity, Vec<usize>>::new();
        for &(turn, id) in &anchors[first..last] {
            by_speaker.entry(id).or_default().push(turn);
        }
        let mut speakers: Vec<_> = by_speaker.into_iter().collect();
        speakers.sort_unstable_by_key(|(id, turns)| (std::cmp::Reverse(turns.len()), *id));
        speakers.truncate(6);
        scenes.push(Scene {
            turns: start..end,
            speakers,
        });
        start = end;
    }
    scenes
}

fn evidence(
    text: &str,
    people: &People<'_>,
    lines: &[DialogueLine],
    i: usize,
    line: &DialogueLine,
    nested_spans: &[[usize; 2]],
    earlier: bool,
) -> Evidence {
    let [left, right] = line.span;
    let previous = i.checked_sub(1).map(|j| &lines[j]);
    let next = lines.get(i + 1);
    let before = previous.map_or(0, |other| other.span[1].min(left));
    let after = if earlier {
        right
    } else {
        next.map_or(text.len(), |other| other.span[0].max(right))
    };
    let gap = &text[before..left];
    let starts_exchange = previous.is_none() || section_break(gap);
    let new_paragraph = starts_exchange || gap.contains('\n');
    let response = previous.is_some_and(|p| {
        let &[start, end] = p.spoken_spans.last().unwrap_or(&p.span);
        quote_content(&text[start..end]).ends_with('?')
    });
    let mut report = report_after(text, people, line, next, right, after)
        .or_else(|| report_before(text, people, before, left));
    if report.is_none() && line.spoken_spans.len() > 1 {
        report = report_after(
            text,
            people,
            line,
            None,
            line.spoken_spans[0][1],
            line.spoken_spans[1][0],
        );
    }
    let tag_span = line.tag_span.filter(|span| !earlier || span[1] <= right);
    let speaker = line
        .speaker
        .as_deref()
        .filter(|_| !earlier || tag_span.is_some())
        .and_then(|id| people.speaker(id));
    let original_tag = speaker.filter(|_| tag_span.is_some());
    let tag_subject = original_tag.and_then(|id| {
        let [a, b] = tag_span?;
        let from = people.names.partition_point(|m| m.span[0] < a);
        people.names[from..]
            .iter()
            .take_while(|m| m.span[0] < b)
            .find(|m| m.id == id && m.span[1] <= b)
            .map(|m| m.span)
    });
    let fixed = tag_span.zip(report).is_some_and(|(tag, cue)| {
        cue.named
            && cue.identity.is_some()
            && cue.identity == original_tag
            && cue.span[0] >= tag[0]
            && cue.span[1] <= tag[1]
    });
    let multiple_addressees = recipient_group(text, people, line);
    let listener = line
        .listener
        .as_deref()
        .filter(|_| !multiple_addressees)
        .and_then(|id| people.speaker(id));
    let addressed = listener.and_then(|id| source_listener(text, people, line, id, nested_spans));
    let listener_weight = if addressed.is_some() { 1.0 } else { 0.3 };
    let listener =
        listener.filter(|_| !earlier || listener_weight == 1.0 && tag_span == line.tag_span);
    let continuity = if new_paragraph {
        0.0
    } else if gap.trim().is_empty() {
        0.95
    } else {
        0.2
    };
    Evidence {
        speaker,
        tag: original_tag,
        tag_subject,
        fixed,
        listener,
        listener_weight,
        multiple_addressees,
        report,
        starts_exchange,
        new_paragraph,
        responds: response,
        continuity,
        before,
        after,
        focal_subject: None,
        addressed: addressed.filter(|_| listener.is_some()),
    }
}

fn recipient_group(text: &str, people: &People<'_>, line: &DialogueLine) -> bool {
    let Some([start, end]) = line.tag_span else {
        return false;
    };
    if !words(&text[start..end], start).any(|word| word.text.eq_ignore_ascii_case("to")) {
        return false;
    }
    let tail = text[end..].trim_start();
    let remaining = if let Some(rest) = tail.strip_prefix([',', '&']) {
        rest
    } else if let Some(word) = words(tail, 0)
        .next()
        .filter(|w| w.span[0] == 0 && is_word(w.text, &["and", "or"]))
    {
        &tail[word.span[1]..]
    } else {
        return false;
    };
    let target = text.len() - remaining.trim_start().len();
    if target - end > REPORT_WINDOW {
        return false;
    }
    let i = people.names.partition_point(|m| m.span[0] < target);
    people.names.get(i).is_some_and(|m| {
        m.span[0] == target
            && !m.quoted
            && m.direct
            && text[m.span[1]..]
                .trim_start()
                .chars()
                .next()
                .map_or(true, |c| {
                    c.is_ascii_punctuation() || crate::heuristic::dialogue::quotes::is_quote_mark(c)
                })
    })
}

pub(super) fn adjacent_subject<'a>(
    text: &str,
    document: &Document<'_>,
    mentions: &'a [Vec<EntityCandidate>],
    lower: usize,
    quote: usize,
    require_person_action: bool,
) -> Option<(&'a EntityCandidate, [usize; 2])> {
    let at = document
        .sentences
        .partition_point(|s| s.start < quote)
        .checked_sub(1)?;
    let sentence = &document.sentences[at];
    let end = sentence.start + sentence.text.len();
    if sentence.start < lower
        || quote.saturating_sub(sentence.start) > 140
        || !sentence.quotes.ranges().is_empty()
        || text
            .get(end..quote)?
            .chars()
            .any(|c| c == '\n' || !c.is_whitespace())
        || mentions[at].is_empty()
    {
        return None;
    }
    let subject = crate::heuristic::events::narrative_subject(sentence.text, &mentions[at])?;
    mentions[at]
        .get(subject)
        .filter(|m| {
            !m.pronoun
                && (!require_person_action
                    || words(&sentence.text[m.end..], 0)
                        .next()
                        .is_some_and(|verb| {
                            crate::heuristic::events::is_communication_verb(verb.text)
                                || is_word(
                                    verb.text,
                                    &[
                                        "stood", "sat", "knelt", "nodded", "shrugged", "frowned",
                                        "smiled", "laughed",
                                    ],
                                )
                        }))
        })
        .map(|m| (m, [sentence.start + m.start, sentence.start + m.end]))
}

fn source_listener(
    text: &str,
    people: &People<'_>,
    line: &DialogueLine,
    listener: Identity,
    nested_spans: &[[usize; 2]],
) -> Option<Occurrence> {
    let mentions = |[start, end]: [usize; 2]| {
        let from = people.names.partition_point(|m| m.span[0] < start);
        people.names[from..]
            .iter()
            .take_while(move |m| m.span[0] < end)
            .filter(move |m| m.span[1] <= end && m.direct && m.id == listener)
    };
    if let Some([start, end]) = line.tag_span {
        if let Some(mention) = mentions([start, end]).find(|m| {
            m.span[1] == end
                && text[start..m.span[0]]
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|word| word.eq_ignore_ascii_case("to"))
        }) {
            return Some(*mention);
        }
    }
    line.spoken_spans
        .iter()
        .enumerate()
        .find_map(|(i, &[start, end])| {
            let resumed = line
                .spoken_spans
                .get(i + 1)
                .and_then(|&[a, b]| quote_content(&text[a..b]).chars().next());
            mentions([start, end])
                .find(|m| {
                    if within_nested_quote(nested_spans, m.span) {
                        return false;
                    }
                    let mark = crate::heuristic::dialogue::quotes::is_quote_mark;
                    let before = text[start..m.span[0]].trim_end();
                    let after = text[m.span[1]..end].trim_start();
                    let opens =
                        before.is_empty() || before.ends_with(',') || before.ends_with(mark);
                    let closes = after.is_empty()
                        || after.starts_with([',', '!', '?', ';'])
                        || after.starts_with(mark)
                        || before.ends_with(',') && after.starts_with('.');
                    opens
                        && closes
                        && !crate::heuristic::dialogue::interrupted_subject(before, after, || {
                            resumed
                        })
                })
                .copied()
        })
}

pub(in crate::heuristic) fn within_nested_quote(
    spans: &[[usize; 2]],
    [start, end]: [usize; 2],
) -> bool {
    let first = spans.partition_point(|span| span[1] <= start);
    spans
        .get(first)
        .is_some_and(|span| span[0] <= start && end <= span[1])
}

fn section_break(gap: &str) -> bool {
    gap.len() > 740
        || gap.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("CHAPTER ")
                || line.starts_with("Chapter ")
                || line.starts_with("* * *")
                || line.starts_with("***")
        })
}

pub(super) fn quote_content(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '‘' | '’' | '“' | '”' | '«' | '»' | '「' | '」'
            )
    })
}

pub(super) fn report_before(
    text: &str,
    people: &People<'_>,
    before: usize,
    start: usize,
) -> Option<Report> {
    let start_at = ceil_char_boundary(text, start.saturating_sub(REPORT_WINDOW).max(before));
    let gap = &text[start_at..start];
    if !gap.trim_end().ends_with([',', ':']) {
        return None;
    }
    let last = gap.rfind(['!', '?', '\n', ';']).map_or(0, |i| i + 1);
    report(text, people, start_at + last, start, false, false)
}

pub(super) fn report_after(
    text: &str,
    people: &People<'_>,
    line: &DialogueLine,
    next: Option<&DialogueLine>,
    end: usize,
    after: usize,
) -> Option<Report> {
    let limit = ceil_char_boundary(text, after.min(end.saturating_add(REPORT_WINDOW)));
    let gap = &text[end..limit];
    let head = gap.trim_start();
    if gap.len() - head.len() > 8 || gap[..gap.len() - head.len()].contains('\n') {
        return None;
    }
    // A single introducing clause between adjacent quotations belongs to the latter.
    if next.is_some()
        && limit == after
        && gap.trim_end().ends_with([',', ':'])
        && !quote_content(&text[line.span[0]..end]).ends_with(',')
        && !gap.contains(['\n', '!', '?', ';'])
        && !gap.trim_end_matches([',', ':', ' ']).ends_with('.')
        && !gap.split_whitespace().any(|word| {
            word.ends_with('.')
                && !ENGLISH
                    .honorifics
                    .contains(&word.trim_end_matches('.').to_ascii_lowercase().as_str())
        })
    {
        return None;
    }
    report(text, people, end, limit, true, false)
}

#[derive(Clone, Copy)]
struct Word<'a> {
    text: &'a str,
    span: [usize; 2],
}

fn words(text: &str, at: usize) -> impl DoubleEndedIterator<Item = Word<'_>> {
    text.split(|c: char| !c.is_alphabetic() && c != '-')
        .filter(|word| !word.is_empty())
        .map(move |word| {
            let start = at + (word.as_ptr() as usize - text.as_ptr() as usize);
            Word {
                text: word,
                span: [start, start + word.len()],
            }
        })
}

fn is_word(word: &str, words: &[&str]) -> bool {
    lists(words, word)
}

pub(super) fn report(
    text: &str,
    people: &People<'_>,
    start: usize,
    end: usize,
    after_quote: bool,
    inside_frame: bool,
) -> Option<Report> {
    let gap = &text[start..end];
    let mut nearby = [None; 8];
    if after_quote {
        for (slot, word) in nearby.iter_mut().zip(words(gap, start)) {
            *slot = Some(word);
        }
    } else {
        for (slot, word) in nearby.iter_mut().rev().zip(words(gap, start).rev()) {
            *slot = Some(word);
        }
    }
    let nearby = nearby.as_slice();
    for step in 0..nearby.len() {
        let index = if after_quote {
            step
        } else {
            nearby.len() - 1 - step
        };
        let Some(verb) = nearby[index] else { continue };
        if !is_word(verb.text, people.speech_verbs) {
            continue;
        }
        let head = &text[start..verb.span[0]];
        let tail = &text[verb.span[1]..end];
        if after_quote && head.len() > 58 || !after_quote && tail.len() > 65 {
            continue;
        }
        let prev = index.checked_sub(1).and_then(|i| nearby[i]);
        let next = nearby.get(index + 1).copied().flatten();
        let subject = prev
            .and_then(|w| {
                reporting_subject(
                    text,
                    people,
                    w,
                    verb,
                    [start, end],
                    after_quote,
                    inside_frame,
                )
            })
            .or_else(|| {
                next.and_then(|w| {
                    reporting_subject(
                        text,
                        people,
                        w,
                        verb,
                        [start, end],
                        after_quote,
                        inside_frame,
                    )
                })
            })
            .or_else(|| {
                prev.filter(|w| w.text.ends_with("ly"))
                    .and_then(|_| index.checked_sub(2).and_then(|i| nearby[i]))
                    .and_then(|w| {
                        reporting_subject(
                            text,
                            people,
                            w,
                            verb,
                            [start, end],
                            after_quote,
                            inside_frame,
                        )
                    })
            });
        if let Some(mut cue) = subject {
            cue.resume = is_word(verb.text, ENGLISH.resuming_verbs)
                || verb.text.eq_ignore_ascii_case("added");
            return Some(cue);
        }
    }
    None
}

fn reporting_subject(
    text: &str,
    people: &People<'_>,
    word: Word<'_>,
    verb: Word<'_>,
    [start, end]: [usize; 2],
    after_quote: bool,
    inside_frame: bool,
) -> Option<Report> {
    let occurrence = mention_at(people, word.span).filter(|m| m.quoted == inside_frame);
    let named = occurrence.filter(|m| m.direct);
    let gender = if word.text.eq_ignore_ascii_case("he") {
        Some(Gender::Masculine)
    } else if word.text.eq_ignore_ascii_case("she") {
        Some(Gender::Feminine)
    } else {
        None
    };
    let first_person = word.text.eq_ignore_ascii_case("i");
    let pronoun = gender.is_some() || first_person;
    let anonymous = is_word(
        word.text,
        &["someone", "somebody", "everyone", "everybody", "no one"],
    );
    if named.is_none() && !pronoun && !anonymous {
        return None;
    }
    let subject = named.map_or(word.span, |m| m.span);
    let [a, b] = [subject[0].min(verb.span[0]), subject[1].max(verb.span[1])];
    if a < start || b > end {
        return None;
    }
    let between = if subject[0] < verb.span[0] {
        text.get(subject[1]..verb.span[0])?
    } else {
        text.get(verb.span[1]..subject[0])?
    };
    if !between
        .chars()
        .all(|c| c.is_whitespace() || c.is_alphabetic())
        || (after_quote
            && !text[start..a]
                .trim()
                .trim_matches([',', '—', '–'])
                .trim()
                .is_empty())
    {
        return None;
    }
    if !after_quote {
        let tail = text[b..end].trim().trim_end_matches([',', ':']).trim();
        if tail.contains(['.', '!', '?', ';']) {
            return None;
        }
    }
    let identity = named
        .and_then(|m| people.speaker(people.id(m.id)))
        .or_else(|| {
            if first_person && !inside_frame {
                people.narrator
            } else {
                occurrence.map(|m| m.id)
            }
        })
        .filter(|&id| people.may_speak(id));
    Some(Report {
        identity,
        span: [a, b],
        subject,
        pronoun: pronoun.then_some(subject),
        named: named.is_some() || first_person && identity.is_some(),
        first_person,
        gender,
        resume: false,
        anonymous,
    })
}

fn mention_at(people: &People<'_>, [start, end]: [usize; 2]) -> Option<Occurrence> {
    let cut = people.names.partition_point(|m| m.span[0] <= start);
    let from = cut.saturating_sub(4);
    people.names[from..cut]
        .iter()
        .rev()
        .copied()
        .find(|m| m.span[0] <= start && end <= m.span[1])
}

fn proximity(bytes: usize) -> f32 {
    1.0 / (1.0 + bytes as f32 / 85.0)
}

#[allow(clippy::too_many_arguments)]
fn shortlist(
    text: &str,
    people: &People<'_>,
    lines: &[DialogueLine],
    evidence: &[Evidence],
    i: usize,
    scene: std::ops::Range<usize>,
    anchors: &[(usize, Identity)],
    scene_speakers: &[(Identity, Vec<usize>)],
    vocatives: &[Option<Occurrence>],
    narrator_source: Option<[usize; 2]>,
    voices: &[Voice],
    frequency: &[u8],
    scope: Reading,
) -> Vec<Candidate> {
    let local = &evidence[i];
    let [start, end] = lines[i].span;
    let mut candidates = BTreeMap::<Identity, Compatibility>::new();
    let from = people
        .names
        .partition_point(|m| m.span[0] < start.saturating_sub(WINDOW));
    let limit = if scope == Reading::Earlier {
        end
    } else {
        end.saturating_add(WINDOW)
    };
    let to = people.names.partition_point(|m| m.span[0] < limit);
    for &m in &people.names[from..to] {
        if !people.may_speak(m.id) || scope == Reading::Earlier && m.span[1] > end {
            continue;
        }
        let [a, b] = m.span;
        if m.quoted && (a < start || b > end || !m.direct) {
            continue;
        }
        let c = candidates.entry(m.id).or_default();
        let distance = |[a, b]: [usize; 2]| start.saturating_sub(b).max(a.saturating_sub(end));
        if c.source
            .map_or(true, |span| distance(m.span) < distance(span))
        {
            c.source = Some(m.span);
        }
        if m.quoted {
            c.address |= local.listener == Some(m.id);
            c.in_quote = true;
        } else {
            let distance = if b <= start {
                start - b
            } else {
                a.saturating_sub(end)
            };
            let n = proximity(distance);
            if m.direct {
                c.name = c.name.max(n);
                if b <= start {
                    c.before = c.before.max(n);
                } else {
                    c.after = c.after.max(n);
                }
            } else {
                c.mention = c.mention.max(n);
            }
            if m.direct && (b <= start && a >= local.before || a >= end && b <= local.after) {
                c.action = c.action.max(action(text, [start, end], m, local.after));
            }
        }
    }
    if scope != Reading::Baseline {
        let floor = scene
            .start
            .checked_sub(1)
            .map_or(0, |prior| lines[prior].span[1])
            .max(start.saturating_sub(ANCHOR_DISTANCE));
        for mention in people.names[..from].iter().rev().take(NEARBY_MENTIONS) {
            if mention.span[0] < floor {
                break;
            }
            if mention.direct && !mention.quoted && people.may_speak(mention.id) {
                let c = candidates.entry(mention.id).or_default();
                c.source.get_or_insert(mention.span);
                c.name = c.name.max(proximity(start.saturating_sub(mention.span[1])));
            }
        }
    }
    if let Some((id, span)) = local.focal_subject {
        let c = candidates.entry(id).or_default();
        c.action = c.action.max(1.45);
        c.source = Some(span);
    }
    for &(turn, id) in anchors {
        let distance = lines[turn].span[0].abs_diff(start);
        if distance > ANCHOR_DISTANCE {
            continue;
        }
        let c = candidates.entry(id).or_default();
        c.source = c.source.or_else(|| evidence[turn].speaker_source(id));
        let steps = i.abs_diff(turn);
        let in_scene = scene.contains(&turn);
        c.anchor = c.anchor.max(if in_scene {
            1.5 / (1.0 + steps as f32 / 3.0)
        } else {
            0.25 * proximity(distance)
        });
        if in_scene && steps <= 10 && steps % 2 == 0 {
            c.parity = c.parity.max(0.9 / (1.0 + steps as f32 / 5.0));
        }
        if in_scene {
            let closeness = 1.0 / steps.max(1) as f32;
            if turn < i {
                c.previous_tag = c.previous_tag.max(closeness);
            } else {
                c.next_tag = c.next_tag.max(closeness);
            }
        }
    }
    for (id, turns) in scene_speakers {
        let split = turns.partition_point(|&turn| turn < i);
        let before = split.checked_sub(1).map(|at| i - turns[at]);
        let after = turns.get(split).map(|turn| turn - i);
        let c = candidates.entry(*id).or_default();
        let closest = turns[split.saturating_sub(1)..(split + 1).min(turns.len())]
            .iter()
            .min_by_key(|turn| i.abs_diff(**turn));
        c.source = c
            .source
            .or_else(|| closest.and_then(|turn| evidence[*turn].speaker_source(*id)));
        if let Some(steps) = before {
            c.previous_tag = c.previous_tag.max(1.0 / steps.max(1) as f32);
        }
        if let Some(steps) = after {
            c.next_tag = c.next_tag.max(1.0 / steps.max(1) as f32);
        }
        if let Some(steps) = before.into_iter().chain(after).min() {
            c.anchor = c.anchor.max(1.5 / (1.0 + steps as f32 / 3.0));
        }
    }
    if scope != Reading::Baseline {
        // An explicit address keeps a participant in play across a long intervening utterance.
        let start_turn = scene.start.max(i.saturating_sub(4));
        let end_turn = scene.end.min(i + 5);
        for (offset, nearby) in evidence[start_turn..end_turn].iter().enumerate() {
            let turn = start_turn + offset;
            if turn == i {
                continue;
            }
            if let Some(m) = nearby.addressed {
                let c = candidates.entry(m.id).or_default();
                c.source.get_or_insert(m.span);
                c.anchor = c.anchor.max(1.0 / (1 + turn.abs_diff(i)) as f32);
            }
        }
    }
    for neighbor in [i.checked_sub(1), Some(i + 1)]
        .into_iter()
        .flatten()
        .filter(|j| scene.contains(j) && (scope != Reading::Earlier || *j < i))
    {
        if let Some(id) = evidence[neighbor].listener {
            let c = candidates.entry(id).or_default();
            c.source = c
                .source
                .or_else(|| evidence[neighbor].addressed.map(|m| m.span));
            let weight = if neighbor < i { 1.05 } else { 0.48 };
            c.reply = c.reply.max(weight * evidence[neighbor].listener_weight);
        }
    }
    for id in [
        local.speaker,
        local.report.and_then(|r| r.identity),
        people.narrator,
    ]
    .into_iter()
    .flatten()
    .filter(|&id| people.may_speak(id))
    {
        candidates.entry(id).or_default();
    }
    for voice in voices {
        let c = candidates.entry(voice.id).or_default();
        c.source = c.source.or(voice.subject);
    }
    if scope != Reading::Baseline && !vocatives.is_empty() {
        let left = scene.start.max(i.saturating_sub(10));
        let right = scene.end.min(i + 11);
        let mut partners = BTreeMap::<Identity, (usize, usize, Occurrence)>::new();
        for (turn, address) in vocatives[left..right].iter().enumerate() {
            let turn = left + turn;
            let Some(m) = address.filter(|m| turn != i && Some(m.id) != local.listener) else {
                continue;
            };
            let distance = i.abs_diff(turn);
            let entry = partners.entry(m.id).or_insert((0, distance, m));
            entry.0 += 1;
            if distance < entry.1 {
                entry.1 = distance;
                entry.2 = m;
            }
        }
        let other = partners
            .into_iter()
            .filter(|(id, (count, distance, _))| {
                !candidates.get(id).is_some_and(|c| c.source.is_some())
                    && (*distance <= 2 || *count >= 2)
            })
            .min_by_key(|(id, (count, distance, _))| (*distance, std::cmp::Reverse(*count), *id));
        if let Some((id, (count, steps, m))) = other {
            let candidate = candidates.entry(id).or_default();
            candidate.source = Some(m.span);
            candidate.reply = (if count >= 2 { 1.7 } else { 0.65 }) / steps as f32;
        }
    }
    let mut shortlist = Vec::with_capacity(candidates.len() + 1);
    for (id, c) in candidates {
        // A person merely talked about has no evidence of participating in this exchange.
        if scope != Reading::Baseline
            && c.in_quote
            && !c.address
            && c.name == 0.0
            && c.mention == 0.0
            && c.anchor == 0.0
            && c.reply == 0.0
            && c.action == 0.0
            && Some(id) != local.speaker
            && Some(id) != local.report.and_then(|cue| cue.identity)
            && Some(id) != people.narrator
        {
            continue;
        }
        let source = local.speaker_source(id).or(c.source).or_else(|| {
            narrator_source.filter(|span| {
                people.narrator == Some(id) && (scope != Reading::Earlier || span[1] <= end)
            })
        });
        if source.is_none() && scope != Reading::Baseline && people.cast.is_empty() {
            continue;
        }
        let discount = if id >= people.nominal_start
            && Some(id) != local.report.and_then(|r| r.identity)
            && Some(id) != local.speaker
            && c.action == 0.0
            && c.reply == 0.0
            && !c.address
        {
            let strength = c.name.max(c.mention).max(c.anchor / 1.5);
            if frequency[id] <= 3 && strength < 0.06 {
                continue;
            }
            if people.profiles[id].family.iter().any(|link| {
                !people
                    .narrator
                    .is_some_and(|n| people.id(n) == link.relative)
            }) {
                4.0
            } else {
                (1.0 - strength).max(0.0)
            }
        } else {
            0.0
        };
        let gender = people.gender(id);
        let frequency = (f32::from(frequency[id])).ln_1p();
        let mut score = 0.75 * c.name + 0.55 * c.mention + c.action + c.anchor + c.reply + c.parity;
        score += frequency * 0.11;
        if local.speaker == Some(id) {
            score += if local.tag == Some(id) { 4.5 } else { 2.05 };
        }
        if local.listener == Some(id) {
            score -= if c.address { 3.7 } else { 1.6 };
        }
        if let Some(cue) = local.report {
            if let Some(g) = cue.gender {
                score += match gender {
                    Some(own) if own == g => 1.15,
                    Some(_) => -2.45,
                    None => -0.25,
                };
            }
            if cue.identity == Some(id) {
                score += if cue.named { 7.0 } else { 1.25 };
            }
        }
        let cue_gender = local.report.and_then(|r| r.gender);
        let cue_identity = local.report.and_then(|r| r.identity);
        let named = local.report.is_some_and(|r| r.named);
        let features = [
            c.name,
            c.mention,
            c.action,
            c.anchor,
            c.reply,
            c.parity,
            frequency,
            flag(local.speaker == Some(id)),
            flag(local.listener == Some(id)),
            flag(c.address),
            flag(cue_gender.is_some() && cue_gender == gender),
            flag(cue_gender.is_some() && gender.is_some() && cue_gender != gender),
            flag(cue_gender.is_some() && gender.is_none()),
            flag(cue_identity == Some(id)),
            flag(named),
            flag(local.report.is_some_and(|r| r.pronoun.is_some())),
            c.before,
            c.after,
            c.previous_tag,
            c.next_tag,
            flag(local.new_paragraph),
            flag(local.responds),
            local.continuity,
            flag(local.report.is_some_and(|r| r.resume)),
            flag(people.narrator == Some(id)),
            flag(c.in_quote),
            flag(cue_identity == Some(id) && named),
            score,
        ];
        shortlist.push(Candidate {
            id: Some(id),
            source,
            score: score - discount,
            features,
        });
    }
    rank_candidates(&mut shortlist, scope);
    shortlist.push(Candidate {
        id: None,
        source: None,
        score: 0.0,
        features: [0.0; FEATURE_COUNT],
    });
    shortlist
}

fn rank_candidates(shortlist: &mut Vec<Candidate>, scope: Reading) {
    for candidate in shortlist.iter_mut() {
        let learned = super::model::score(&candidate.features);
        candidate.score = 0.48 * candidate.score + learned + 1.0;
    }
    shortlist.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    if scope == Reading::Baseline {
        shortlist.truncate(MAX_CANDIDATES);
    } else if shortlist.len() > MAX_CANDIDATES {
        let mut kept = 0;
        shortlist.retain(|candidate| {
            let grounded = candidate.features[..6].iter().any(|&value| value > 0.0);
            let keep =
                kept < MAX_CANDIDATES || kept < MAX_CANDIDATES + EXTRA_CANDIDATES && grounded;
            kept += usize::from(keep);
            keep
        });
    }
}

fn flag(value: bool) -> f32 {
    f32::from(u8::from(value))
}

fn action(
    text: &str,
    [quote_start, quote_end]: [usize; 2],
    mention: Occurrence,
    after: usize,
) -> f32 {
    let [a, b] = mention.span;
    if b <= quote_start && quote_start - b <= 115 {
        let tail = &text[b..quote_start];
        if tail.contains(['\n', '!', '?', ';']) || !tail.trim_end().ends_with(['.', ',', ':']) {
            return 0.0;
        }
        let head_len = tail
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | ':'))
            .len();
        if tail[..head_len].contains('.') {
            return 0.0;
        }
        if let Some(verb) = words(tail, b).next() {
            if action_word(verb.text) && tail.len() >= 2 && tail.starts_with(char::is_whitespace) {
                return 1.65 * proximity(quote_start - b);
            }
        }
    } else if a >= quote_end && a - quote_end <= 8 {
        let head = &text[quote_end..a];
        if head.contains('\n') || !head.trim().is_empty() {
            return 0.0;
        }
        if let Some(verb) = words(
            &text[b..after.min(ceil_char_boundary(
                text,
                b.saturating_add(50).min(text.len()),
            ))],
            b,
        )
        .next()
        {
            if action_word(verb.text) {
                return 0.85;
            }
        }
    }
    0.0
}

fn action_word(word: &str) -> bool {
    word.len() > 3
        && (word.ends_with("ed")
            || is_word(
                word,
                &[
                    "stood", "rose", "sat", "went", "came", "turned", "began", "shook", "looked",
                    "took", "put", "held", "gave",
                ],
            ))
}

#[cfg(test)]
mod tests {
    use super::{
        rank_candidates, source_listener, Candidate, DialogueLine, Occurrence, People, Reading,
        FEATURE_COUNT, MAX_CANDIDATES,
    };
    use crate::CharacterProfile;
    use std::collections::BTreeMap;

    #[test]
    fn learned_score_can_recover_a_candidate_below_the_heuristic_cutoff() {
        let mut candidates: Vec<_> = (0..2 * MAX_CANDIDATES)
            .map(|id| {
                let mut features = [0.0; FEATURE_COUNT];
                features[2] = 1.0;
                features[27] = 1.1;
                Candidate {
                    id: Some(id),
                    source: Some([0, 1]),
                    score: 1.1,
                    features,
                }
            })
            .collect();
        let mut features = [0.0; FEATURE_COUNT];
        features[4] = 1.0;
        features[27] = 1.0;
        candidates.push(Candidate {
            id: Some(2 * MAX_CANDIDATES),
            source: Some([0, 1]),
            score: 1.0,
            features,
        });

        rank_candidates(&mut candidates, Reading::Baseline);

        assert_eq!(candidates.len(), MAX_CANDIDATES);
        assert_eq!(candidates[0].id, Some(2 * MAX_CANDIDATES));
    }

    #[test]
    fn listener_evidence_distinguishes_a_report_interrupted_subject() {
        let profiles = [CharacterProfile {
            id: "dev".into(),
            aliases: vec!["Dev".into()],
            gender: None,
            family: Vec::new(),
        }];
        let people = People {
            nominal_start: usize::MAX,
            ids: BTreeMap::from([("dev", 0)]),
            profiles: &profiles,
            names: vec![Occurrence {
                span: [3, 6],
                id: 0,
                direct: true,
                narrated: true,
                quoted: true,
            }],
            frequency: vec![1],
            cast: Default::default(),
            narrator: None,
            speech_verbs: crate::heuristic::pack::ENGLISH.speech_verbs,
        };
        for (head, tail, expected) in [
            ("“Dev,”", "“came late.”", false),
            ("“Dev!”", "“Come in.”", true),
        ] {
            let report = " Nora said, ";
            let text = format!("{head}{report}{tail}");
            let line = DialogueLine {
                span: [0, text.len()],
                spoken_spans: vec![[0, head.len()], [head.len() + report.len(), text.len()]],
                speaker: Some("nora".into()),
                listener: Some("dev".into()),
                tag_span: None,
                supplied: false,
                confidence: None,
                listener_confidence: None,
                possible_speakers: Vec::new(),
            };
            assert_eq!(
                source_listener(&text, &people, &line, 0, &[]).is_some(),
                expected
            );
        }
    }
    #[test]
    fn a_vocative_inside_a_reported_quote_does_not_confirm_the_outer_listener() {
        let text = "“I heard Nora shout ‘Dev!’ through the wall.”";
        let start = text.find("Dev").unwrap();
        let profiles = [CharacterProfile {
            id: "dev".into(),
            aliases: vec!["Dev".into()],
            gender: None,
            family: Vec::new(),
        }];
        let people = People {
            nominal_start: usize::MAX,
            ids: BTreeMap::from([("dev", 0)]),
            profiles: &profiles,
            names: vec![Occurrence {
                span: [start, start + "Dev".len()],
                id: 0,
                direct: true,
                narrated: true,
                quoted: true,
            }],
            frequency: vec![1],
            cast: Default::default(),
            narrator: None,
            speech_verbs: crate::heuristic::pack::ENGLISH.speech_verbs,
        };
        let line = DialogueLine {
            span: [0, text.len()],
            spoken_spans: vec![[0, text.len()]],
            speaker: None,
            listener: Some("dev".into()),
            tag_span: None,
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        };
        let start = text.find('‘').unwrap();
        let end = text.find('’').unwrap() + '’'.len_utf8();
        assert!(source_listener(text, &people, &line, 0, &[[start, end]]).is_none());
    }
}
