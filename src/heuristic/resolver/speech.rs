use super::{Identity, Occurrence, People};
use crate::heuristic::coreference::Document;
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::ENGLISH;
use crate::{DialogueLine, Gender};
use std::collections::BTreeMap;

const WINDOW: usize = 1_350;
pub(super) const MAX_CANDIDATES: usize = 10;
const REPORT_WINDOW: usize = 180;
const ANCHOR_DISTANCE: usize = 5_000;
pub(super) const FEATURE_COUNT: usize = 28;

#[derive(Clone, Copy)]
pub(super) struct Report {
    pub identity: Option<Identity>,
    pub span: [usize; 2],
    pub pronoun: Option<[usize; 2]>,
    pub named: bool,
    pub resume: bool,
    first_person: bool,
    gender: Option<Gender>,
    anonymous: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Candidate {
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

struct Evidence {
    speaker: Option<Identity>,
    tag: Option<Identity>,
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
    focal_subject: Option<Identity>,
}

#[derive(Clone, Copy, Default)]
struct Compatibility {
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

pub(super) fn introduces_single_quote(tail: &str) -> bool {
    let Some(verb) = words(tail, 0).next() else {
        return false;
    };
    tail[..verb.span[0]].chars().all(char::is_whitespace)
        && is_word(verb.text, ENGLISH.speech_verbs)
        && tail[verb.span[1]..]
            .trim_start_matches([',', ':', ' ', '\t'])
            .starts_with('‘')
}

#[derive(Default)]
pub(super) struct RecoveredQuotes {
    pub standalone: Vec<DialogueLine>,
    pub embedded: Vec<DialogueLine>,
    pub nested_spans: Vec<[usize; 2]>,
}

pub(super) fn recover_quoted_reports(
    text: &str,
    people: &People<'_>,
    existing: &[DialogueLine],
) -> RecoveredQuotes {
    let mut open = None;
    let mut recovered = RecoveredQuotes::default();
    for (at, mark) in text.char_indices() {
        let tail = &text[at + mark.len_utf8()..];
        if mark == '‘' {
            open = Some(at);
        } else if mark == '’' && !tail.starts_with(char::is_alphabetic) {
            let Some(start) = open else { continue };
            let end = at + mark.len_utf8();
            if text[..at].ends_with(['s', 'S'])
                && text[end..].starts_with(char::is_whitespace)
                && text[end..].trim_start().starts_with(char::is_lowercase)
            {
                continue;
            }
            open = None;
            if end - start > 12_000 || text[start..end].contains("\n\n") {
                continue;
            }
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
            let a = subrange(text, floor.max(start.saturating_sub(REPORT_WINDOW)));
            let b = subrange(text, ceiling.min(end.saturating_add(REPORT_WINDOW)));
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
                    };
                    if container.is_some() {
                        recovered.embedded.push(line);
                    } else {
                        recovered.standalone.push(line);
                    }
                }
            }
        }
    }
    for &[start, end] in existing.iter().flat_map(|line| &line.spoken_spans) {
        plain_nested_quotes(&text[start..end], start, &mut recovered.nested_spans);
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

fn plain_nested_quotes(body: &str, offset: usize, ranges: &mut Vec<[usize; 2]>) {
    let mut open = None;
    for (at, _) in body.match_indices('\'') {
        let before = &body[..at];
        let after = &body[at + 1..];
        if after.starts_with(char::is_alphanumeric) {
            if open.is_none()
                && before.ends_with(|c: char| c.is_whitespace() || matches!(c, ',' | ':'))
            {
                let head = before[subrange(before, at.saturating_sub(REPORT_WINDOW))..].trim_end();
                let punctuated = head.ends_with([',', ':']);
                let clause = head
                    .trim_end_matches([',', ':'])
                    .rsplit(|c| {
                        matches!(c, '.' | '!' | '?' | ';' | '\n')
                            || crate::heuristic::quotes::is_quote_mark(c)
                    })
                    .next()
                    .unwrap_or("");
                if words(clause, 0)
                    .rev()
                    .take(if punctuated { 4 } else { 1 })
                    .any(|w| {
                        is_word(w.text, ENGLISH.speech_verbs)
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

pub(super) fn reading(
    text: &str,
    people: &People<'_>,
    lines: &[DialogueLine],
    document: &Document<'_>,
    mentions: &[Vec<EntityCandidate>],
    nested_spans: &[[usize; 2]],
) -> Vec<Turn> {
    let evidence: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let mut local = evidence(text, people, lines, i, line, nested_spans);
            if local.report.is_none() {
                local.focal_subject =
                    adjacent_subject(text, document, mentions, local.before, line.span[0])
                        .and_then(|subject| people.speaker(&subject.normalized));
            }
            local
        })
        .collect();
    let anchors: Vec<_> = evidence
        .iter()
        .enumerate()
        .filter_map(|(i, local)| local.tag.map(|id| (i, id)))
        .collect();
    let mut voices = BTreeMap::new();
    for &(_, id) in &anchors {
        *voices.entry(id).or_insert(0) += 1;
    }
    let mut voices: Vec<_> = voices.into_iter().collect();
    voices.sort_unstable_by_key(|&(id, count)| (std::cmp::Reverse(count), id));
    let mut last_break = 0;
    let mut next_break = 0;
    let mut scene_speakers = Vec::new();
    evidence
        .iter()
        .enumerate()
        .map(|(i, local)| {
            if local.starts_exchange {
                last_break = i;
            }
            if next_break <= i {
                next_break = evidence[i + 1..]
                    .iter()
                    .position(|local| local.starts_exchange)
                    .map_or(lines.len(), |step| i + 1 + step);
                let start = anchors.partition_point(|&(turn, _)| turn < last_break);
                let end = anchors.partition_point(|&(turn, _)| turn < next_break);
                let mut by_speaker = BTreeMap::<Identity, Vec<usize>>::new();
                for &(turn, id) in &anchors[start..end] {
                    by_speaker.entry(id).or_default().push(turn);
                }
                scene_speakers = by_speaker.into_iter().collect();
                scene_speakers
                    .sort_unstable_by_key(|(id, turns)| (std::cmp::Reverse(turns.len()), *id));
                scene_speakers.truncate(6);
            }
            let scene = last_break..next_break;
            let cut = anchors.partition_point(|&(turn, _)| turn < i);
            let around = &anchors[cut.saturating_sub(8)..(cut + 8).min(anchors.len())];
            let choices = if let Some(id) = local.tag.filter(|_| local.fixed) {
                vec![Candidate {
                    id: Some(id),
                    score: 0.0,
                    features: [0.0; FEATURE_COUNT],
                }]
            } else if local
                .report
                .is_some_and(|report| report.anonymous || report.named && report.identity.is_none())
                || !people.cast.is_empty() && lines[i].tag_span.is_some() && local.tag.is_none()
            {
                vec![Candidate {
                    id: None,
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
                    &scene_speakers,
                    &voices[..voices.len().min(3)],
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
        })
        .collect()
}

fn evidence(
    text: &str,
    people: &People<'_>,
    lines: &[DialogueLine],
    i: usize,
    line: &DialogueLine,
    nested_spans: &[[usize; 2]],
) -> Evidence {
    let [left, right] = line.span;
    let previous = i.checked_sub(1).map(|j| &lines[j]);
    let next = lines.get(i + 1);
    let before = previous.map_or(0, |other| other.span[1].min(left));
    let after = next.map_or(text.len(), |other| other.span[0].max(right));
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
    let speaker = line.speaker.as_deref().and_then(|id| people.speaker(id));
    let original_tag = speaker.filter(|_| line.tag_span.is_some());
    let fixed = line.tag_span.zip(report).is_some_and(|(tag, cue)| {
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
    let listener_weight =
        if listener.is_some_and(|id| source_listener(text, people, line, id, nested_spans)) {
            1.0
        } else {
            0.3
        };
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
                    c.is_ascii_punctuation() || crate::heuristic::quotes::is_quote_mark(c)
                })
    })
}

pub(super) fn adjacent_subject<'a>(
    text: &str,
    document: &Document<'_>,
    mentions: &'a [Vec<EntityCandidate>],
    lower: usize,
    quote: usize,
) -> Option<&'a EntityCandidate> {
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
    mentions[at].get(subject).filter(|mention| !mention.pronoun)
}

fn source_listener(
    text: &str,
    people: &People<'_>,
    line: &DialogueLine,
    listener: Identity,
    nested_spans: &[[usize; 2]],
) -> bool {
    let mentions = |[start, end]: [usize; 2]| {
        let from = people.names.partition_point(|m| m.span[0] < start);
        people.names[from..]
            .iter()
            .take_while(move |m| m.span[0] < end)
            .filter(move |m| m.span[1] <= end && m.direct && m.id == listener)
    };
    if let Some([start, end]) = line.tag_span {
        if mentions([start, end]).any(|m| {
            m.span[1] == end
                && text[start..m.span[0]]
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|word| word.eq_ignore_ascii_case("to"))
        }) {
            return true;
        }
    }
    line.spoken_spans
        .iter()
        .enumerate()
        .any(|(i, &[start, end])| {
            let resumed = line
                .spoken_spans
                .get(i + 1)
                .and_then(|&[a, b]| quote_content(&text[a..b]).chars().next());
            mentions([start, end]).any(|m| {
                if within_nested_quote(nested_spans, m.span) {
                    return false;
                }
                let mark = crate::heuristic::quotes::is_quote_mark;
                let before = text[start..m.span[0]].trim_end();
                let after = text[m.span[1]..end].trim_start();
                let opens = before.is_empty() || before.ends_with(',') || before.ends_with(mark);
                let closes = after.is_empty()
                    || after.starts_with([',', '!', '?', ';'])
                    || after.starts_with(mark)
                    || before.ends_with(',') && after.starts_with('.');
                opens
                    && closes
                    && !crate::heuristic::dialogue::interrupted_subject(before, after, || resumed)
            })
        })
}

pub(super) fn within_nested_quote(spans: &[[usize; 2]], [start, end]: [usize; 2]) -> bool {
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

fn quote_content(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '‘' | '’' | '“' | '”' | '«' | '»' | '「' | '」'
            )
    })
}

fn subrange(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

fn report_before(text: &str, people: &People<'_>, before: usize, start: usize) -> Option<Report> {
    let start_at = subrange(text, start.saturating_sub(REPORT_WINDOW).max(before));
    let gap = &text[start_at..start];
    if !gap.trim_end().ends_with([',', ':']) {
        return None;
    }
    let last = gap.rfind(['!', '?', '\n', ';']).map_or(0, |i| i + 1);
    report(text, people, start_at + last, start, false, false)
}

fn report_after(
    text: &str,
    people: &People<'_>,
    line: &DialogueLine,
    next: Option<&DialogueLine>,
    end: usize,
    after: usize,
) -> Option<Report> {
    let limit = subrange(text, after.min(end.saturating_add(REPORT_WINDOW)));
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
    words
        .iter()
        .any(|candidate| word.eq_ignore_ascii_case(candidate))
}

fn report(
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
        if !is_word(verb.text, ENGLISH.speech_verbs) {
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
    let occurrence = mention_at(people, word.span);
    let named = occurrence.filter(|m| m.direct && m.quoted == inside_frame);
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
        .filter(|&id| people.speaker(people.id(id)).is_some());
    Some(Report {
        identity,
        span: [a, b],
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
    voices: &[(Identity, usize)],
) -> Vec<Candidate> {
    let local = &evidence[i];
    let [start, end] = lines[i].span;
    let mut candidates = BTreeMap::<Identity, Compatibility>::new();
    let from = people
        .names
        .partition_point(|m| m.span[0] < start.saturating_sub(WINDOW));
    let to = people
        .names
        .partition_point(|m| m.span[0] < end.saturating_add(WINDOW));
    for &m in &people.names[from..to] {
        if people.speaker(people.id(m.id)).is_none() {
            continue;
        }
        let [a, b] = m.span;
        if m.quoted && (a < start || b > end || !m.direct) {
            continue;
        }
        let c = candidates.entry(m.id).or_default();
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
    if let Some(id) = local.focal_subject {
        let cue = &mut candidates.entry(id).or_default().action;
        *cue = cue.max(1.45);
    }
    for &(turn, id) in anchors {
        let distance = lines[turn].span[0].abs_diff(start);
        if distance > ANCHOR_DISTANCE {
            continue;
        }
        let c = candidates.entry(id).or_default();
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
    for neighbor in [i.checked_sub(1), Some(i + 1)]
        .into_iter()
        .flatten()
        .filter(|j| scene.contains(j))
    {
        if let Some(id) = evidence[neighbor].listener {
            let c = candidates.entry(id).or_default();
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
    .chain(voices.iter().map(|&(id, _)| id))
    .filter(|&id| people.speaker(people.id(id)).is_some())
    {
        candidates.entry(id).or_default();
    }
    let mut shortlist = Vec::with_capacity(candidates.len().min(MAX_CANDIDATES) + 1);
    for (id, c) in candidates {
        let gender = people.gender(id);
        let frequency = (f32::from(people.frequency[id])).ln_1p();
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
            score,
            features,
        });
    }
    shortlist.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    shortlist.truncate(2 * MAX_CANDIDATES);
    for candidate in &mut shortlist {
        let learned = super::model::score(&candidate.features);
        candidate.score = 0.48 * candidate.score + learned + 1.0;
    }
    shortlist.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    shortlist.truncate(MAX_CANDIDATES);
    shortlist.push(Candidate {
        id: None,
        score: 0.0,
        features: [0.0; FEATURE_COUNT],
    });
    shortlist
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
            &text[b..after.min(subrange(text, b.saturating_add(50).min(text.len())))],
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
    use super::{source_listener, DialogueLine, Occurrence, People};
    use crate::CharacterProfile;
    use std::collections::BTreeMap;

    #[test]
    fn listener_evidence_distinguishes_a_report_interrupted_subject() {
        let profiles = [CharacterProfile {
            id: "dev".into(),
            aliases: vec!["Dev".into()],
            gender: None,
            family: Vec::new(),
        }];
        let people = People {
            ids: BTreeMap::from([("dev", 0)]),
            profiles: &profiles,
            names: vec![Occurrence {
                span: [3, 6],
                id: 0,
                direct: true,
                quoted: true,
            }],
            frequency: vec![1],
            cast: Default::default(),
            narrator: None,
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
            };
            assert_eq!(source_listener(&text, &people, &line, 0, &[]), expected);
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
            ids: BTreeMap::from([("dev", 0)]),
            profiles: &profiles,
            names: vec![Occurrence {
                span: [start, start + "Dev".len()],
                id: 0,
                direct: true,
                quoted: true,
            }],
            frequency: vec![1],
            cast: Default::default(),
            narrator: None,
        };
        let line = DialogueLine {
            span: [0, text.len()],
            spoken_spans: vec![[0, text.len()]],
            speaker: None,
            listener: Some("dev".into()),
            tag_span: None,
        };
        let start = text.find('‘').unwrap();
        let end = text.find('’').unwrap() + '’'.len_utf8();
        assert!(!source_listener(text, &people, &line, 0, &[[start, end]]));
    }
}
