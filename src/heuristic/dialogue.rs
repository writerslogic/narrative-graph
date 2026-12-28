pub(super) mod guesses;
pub(super) mod listeners;
pub(super) mod quotes;
pub(super) mod resolver;
pub(super) mod script;
use super::claims::Claim;
use super::entities::coreference::Sentence;
use super::entities::identities::FEMALE_TITLES;
use super::entities::names::tells_apart;
use super::entities::register::Register;
use super::entities::EntityCandidate;
use super::pack::{lists, LanguagePack};
use super::relations::{normalize_relation, RelationCandidate, Stance};
use crate::text::paragraph_break;
use crate::types::{CastMember, Dialogue, DialogueLine};
use quotes::{is_quote_mark, is_speech_mark, QuoteMap};
use std::collections::{BTreeMap, BTreeSet};

mod lines;

const BASE: f32 = 0.7;
const INFERRED: f32 = 0.5;
/// Answered lines that show two people talking when nothing else does.
const MIN_EXCHANGE: usize = 4;

pub const RULE: &str = "dialogue-vocative";
pub const TURN_RULE: &str = "dialogue-turn";

const QUIET: usize = 2;
pub(super) const REPORTING_GAP_BYTES: usize = 180;

#[derive(Default, Clone)]
struct Para {
    speakers: Vec<String>,
    pronoun_tags: Vec<String>,
    // Absolute byte spans in the source.
    vocatives: Vec<(String, usize, usize)>,
    speech: Vec<[usize; 2]>,
    lines: Vec<lines::Line>,
    open_end: bool,
    resumed: bool,
    first_person: bool,
    opens_quoted: bool,
    after_narration: bool,
}

#[derive(Default)]
pub struct Turn {
    current: Para,
    conversation: Vec<Para>,
    quiet: usize,
    voices: BTreeMap<String, usize>,
    last_turn: Option<(bool, Vec<String>)>,
    narrator_votes: BTreeMap<String, usize>,
    lines: Option<Vec<DialogueLine>>,
    cast: BTreeSet<String>,
}

impl Turn {
    pub(super) fn new(record_lines: bool, cast: &[CastMember]) -> Self {
        Self {
            lines: record_lines.then(Vec::new),
            cast: cast.iter().map(|m| m.id.clone()).collect(),
            ..Self::default()
        }
    }

    pub fn observe(
        &mut self,
        sentence: &str,
        start: usize,
        mentions: &[EntityCandidate],
        quotes: &QuoteMap,
        open: bool,
        pack: &LanguagePack,
    ) {
        let straight = !open && quotes.opens_straight(sentence);
        if !open && !quotes.turn && !straight && !sentence.chars().any(is_speech_mark) {
            return;
        }
        let para = &mut self.current;
        if para.speech.is_empty() {
            para.opens_quoted = quotes.turn
                || sentence
                    .trim_start()
                    .starts_with(|c| is_speech_mark(c) || straight && c == '\'');
        }
        para.speech.push([start, start + sentence.len()]);
        para.open_end = quotes.open_at_end;
        if self.lines.is_some() {
            lines::observe(
                &mut para.lines,
                sentence,
                start,
                mentions,
                quotes,
                open,
                pack,
            );
        }
        for m in mentions {
            let first_person = lists(pack.first_person_pronouns, &m.text);
            if m.quoted {
                if !m.pronoun
                    && !pack.honorifics.contains(&m.normalized.as_str())
                    && !pack.sentence_openers.contains(&m.normalized.as_str())
                    && is_vocative(sentence, m)
                    && !interrupted(sentence, m, quotes)
                    && (self.cast.is_empty() || self.cast.contains(&m.normalized))
                {
                    para.vocatives
                        .push((m.normalized.clone(), start + m.start, start + m.end));
                }
            } else if m.pronoun && !first_person {
                // A pronoun borrowed from the preceding sentence can belong to the other turn's reporting tag.
                if tags_speech(sentence, m, quotes, pack) {
                    para.pronoun_tags.push(m.text.to_lowercase());
                }
            } else if tags_speech(sentence, m, quotes, pack)
                && !para.speakers.contains(&m.normalized)
            {
                para.speakers.push(m.normalized.clone());
                *self.voices.entry(m.normalized.clone()).or_default() += 1;
            }
        }
        for (word, at) in words(sentence) {
            if quotes.inside(at) {
                continue;
            }
            let is_pronoun = |list: &[&str]| lists(list, word);
            let probe = EntityCandidate {
                text: word.to_string(),
                normalized: word.to_lowercase(),
                start: at,
                end: at + word.len(),
                pronoun: true,
                quoted: false,
                supplied: None,
            };
            if pack.resuming_verbs.contains(&word) {
                para.resumed = true;
            }
            if word == "I" && tags_speech(sentence, &probe, quotes, pack) {
                para.first_person = true;
            }
            if !mentions.iter().any(|m| m.start == at)
                && (is_pronoun(pack.masculine_pronouns) || is_pronoun(pack.feminine_pronouns))
                && is_pronoun(pack.subject_pronouns)
                && tags_speech(sentence, &probe, quotes, pack)
            {
                para.pronoun_tags.push(word.to_lowercase());
            }
        }
    }

    pub fn finish(
        &mut self,
        ontology: &BTreeMap<String, String>,
        register: &Register,
        pack: &LanguagePack,
        last: bool,
    ) -> Vec<RelationCandidate> {
        let Some(turns) = self.close_paragraph(last) else {
            return Vec::new();
        };
        let mut output = ConversationOutput {
            relations: Vec::new(),
            lines: self.lines.as_mut(),
            ontology,
        };
        solve(&turns, register, pack, &mut output);
        output.relations
    }

    pub(super) fn line_names(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().flatten().flat_map(|line| {
            line.speaker
                .iter()
                .chain(&line.listener)
                .map(String::as_str)
        })
    }

    pub(super) fn into_dialogue(
        mut self,
        common: &BTreeSet<String>,
        register: &Register,
        pack: &LanguagePack,
        aliases: &BTreeMap<String, String>,
    ) -> Dialogue {
        let mut lines = self.lines.take().unwrap_or_default();
        let known: BTreeSet<&str> = aliases.values().map(String::as_str).collect();
        let allowed = |name: &String| {
            known.contains(name.as_str())
                || (!register.is_thing(name)
                    && !common.contains(name)
                    && !pack.sentence_openers.contains(&name.as_str())
                    && !matches!(
                        name.as_str(),
                        "anyone"
                            | "anybody"
                            | "someone"
                            | "somebody"
                            | "nobody"
                            | "everyone"
                            | "everybody"
                    ))
        };
        for line in &mut lines {
            line.speaker = line.speaker.take().filter(allowed);
            if line.speaker.is_none() {
                line.tag_span = None;
            }
            line.listener = line.listener.take().filter(|name| {
                allowed(name)
                    && (known.contains(name.as_str())
                        || register.is_established(name)
                        || is_voice(name, 1, &self, register))
            });
        }
        Dialogue::from_lines(lines)
    }

    fn close_paragraph(&mut self, last: bool) -> Option<Vec<Para>> {
        let mut para = std::mem::take(&mut self.current);
        if para
            .vocatives
            .iter()
            .map(|v| &v.0)
            .collect::<BTreeSet<_>>()
            .len()
            > 2
        {
            para.vocatives.clear();
        }
        if para.speech.is_empty() {
            self.quiet += 1;
        } else {
            para.after_narration = self.quiet > 0;
            self.quiet = 0;
            self.vote(&para);
            // An apostrophe can look like a closing quote. Require a reopened paragraph with a compatible speaker.
            let merge = self.conversation.last().is_some_and(|previous| {
                let carried = previous.open_end && para.opens_quoted;
                (carried || para.resumed)
                    && para.speakers.iter().all(|s| previous.speakers.contains(s))
            });
            match self.conversation.last_mut() {
                Some(previous) if merge => {
                    previous.speakers.extend(para.speakers);
                    previous.speakers.dedup();
                    previous.pronoun_tags.extend(para.pronoun_tags);
                    previous.vocatives.extend(para.vocatives);
                    previous.speech.extend(para.speech);
                    previous.lines.extend(para.lines);
                    previous.open_end = para.open_end;
                    previous.first_person |= para.first_person;
                }
                _ => self.conversation.push(para),
            }
        }
        if self.quiet >= QUIET || last {
            self.last_turn = None;
            return Some(std::mem::take(&mut self.conversation));
        }
        None
    }

    fn vote(&mut self, para: &Para) {
        // “Toni! Toni! Toni!” calls once.
        let names: BTreeSet<&String> = para.vocatives.iter().map(|(n, _, _)| n).collect();
        let names: Vec<String> = names.into_iter().cloned().collect();
        if let Some((last_first_person, last_names)) = self.last_turn.take() {
            let votes = match (last_first_person, para.first_person) {
                (false, true) => last_names,
                (true, false) => names.clone(),
                _ => vec![],
            };
            for name in votes {
                *self.narrator_votes.entry(name).or_default() += 1;
            }
        }
        self.last_turn = Some((para.first_person, names));
    }
}

struct ConversationOutput<'a> {
    relations: Vec<RelationCandidate>,
    lines: Option<&'a mut Vec<DialogueLine>>,
    ontology: &'a BTreeMap<String, String>,
}

impl ConversationOutput<'_> {
    fn record_lines(&mut self, turn: &Para, speaker: Option<&str>, listener: Option<&str>) {
        if let Some(lines) = &mut self.lines {
            lines.extend(
                turn.lines
                    .iter()
                    .map(|line| line.attributed(speaker, listener, &turn.vocatives)),
            );
        }
    }
}

pub(super) fn infer_narrator(sentences: &[Sentence<'_>], pack: &LanguagePack) -> Option<String> {
    let mut turn = Turn::default();
    for sentence in sentences {
        if sentence.paragraph_start {
            turn.close_paragraph(false);
        }
        turn.observe(
            sentence.text,
            sentence.start,
            sentence.named(),
            &sentence.quotes,
            sentence.opened,
            pack,
        );
    }
    turn.close_paragraph(true);
    // Somebody the narration names more often than the talk does is not the one telling it.
    turn.narrator().filter(|name| {
        let uses = |quoted: bool| {
            sentences
                .iter()
                .flat_map(|s| &s.named)
                .filter(|m| m.quoted == quoted && m.normalized == *name)
                .count()
        };
        uses(false) <= uses(true)
    })
}

fn solve(
    turns: &[Para],
    register: &Register,
    pack: &LanguagePack,
    out: &mut ConversationOutput<'_>,
) {
    let mut anchors: Vec<Option<String>> = turns
        .iter()
        .map(|t| match t.speakers.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        })
        .collect();
    let tagged: Vec<bool> = anchors.iter().map(Option::is_some).collect();
    // Either person may speak first after a paragraph of narration.
    let mut breaks: Vec<bool> = turns
        .iter()
        .map(|t| t.speakers.len() > 1 || t.after_narration)
        .collect();
    for i in 1..turns.len() {
        let addressed = turns[i - 1]
            .vocatives
            .iter()
            .map(|(n, _, _)| n)
            .find(|n| Some(*n) != anchors[i - 1].as_ref());
        if let Some(name) = addressed {
            match &anchors[i] {
                None => anchors[i] = Some(name.clone()),
                Some(own) if own != name => breaks[i] = true,
                Some(_) => {}
            }
        }
    }

    let mut start = 0;
    let mut sides: [Option<String>; 2] = [None, None];
    let mut sides_tagged = [false, false];
    for i in 0..=turns.len() {
        let conflict = i < turns.len()
            && (breaks[i]
                || anchors[i].as_ref().is_some_and(|name| {
                    sides[i % 2].as_ref().is_some_and(|side| side != name)
                        || sides[1 - i % 2].as_ref() == Some(name)
                }));
        if i == turns.len() || conflict {
            // Each side needs its own tag before an alternation can propagate speakers.
            let pair = match &sides {
                [Some(a), Some(b)] if sides_tagged == [true, true] => Some([a.clone(), b.clone()]),
                _ => None,
            };
            stretch(
                &turns[start..i],
                start,
                &tagged[start..i],
                pair,
                register,
                pack,
                out,
            );
            start = i;
            sides = [None, None];
            sides_tagged = [false, false];
        }
        if let Some(name) = anchors.get(i).and_then(Option::as_ref) {
            sides[i % 2].get_or_insert_with(|| name.clone());
            sides_tagged[i % 2] |= tagged[i];
        }
    }
}

/// Whether two IDs are equal or one is only the end of the other: “Darnay” is not somebody whom
/// Charles Darnay talks to. Young Jerry and Jerry are two people, and so are Miss Bingley and
/// Bingley.
fn names_one(a: &str, b: &str) -> bool {
    let shortens = |id: &str, full: &str| {
        full.strip_suffix(id)
            .and_then(|lead| lead.strip_suffix('_'))
            .is_some_and(|lead| {
                !lead.contains('_') && !tells_apart(lead) && !FEMALE_TITLES.contains(&lead)
            })
    };
    a == b || shortens(a, b) || shortens(b, a)
}

fn stretch(
    turns: &[Para],
    offset: usize,
    tagged: &[bool],
    pair: Option<[String; 2]>,
    register: &Register,
    pack: &LanguagePack,
    out: &mut ConversationOutput<'_>,
) {
    let side = |j: usize| (offset + j) % 2;
    let Some(pair) = pair.filter(|pair| {
        if names_one(&pair[0], &pair[1]) {
            return false;
        }
        !turns.iter().enumerate().any(|(j, t)| {
            t.pronoun_tags.iter().any(|p| {
                register.excludes(p, &pair[side(j)], pack)
                    || !register.allows(p, &pair[side(j)], pack)
                        && register.allows(p, &pair[1 - side(j)], pack)
            })
        })
    }) else {
        solve_tagged(turns, tagged, out);
        return;
    };

    for (j, turn) in turns.iter().enumerate() {
        let speaker = &pair[side(j)];
        let other = &pair[1 - side(j)];
        out.record_lines(turn, Some(speaker), Some(other));
        let addressed: Vec<&(String, usize, usize)> = turn
            .vocatives
            .iter()
            .filter(|(n, _, _)| !names_one(n, speaker))
            .collect();
        if addressed.is_empty() {
            for &span in &turn.speech {
                out.relations.push(candidate(
                    speaker,
                    other,
                    span,
                    TURN_RULE,
                    INFERRED,
                    out.ontology,
                ));
            }
        }
        let (rule, base) = if tagged[j] {
            (RULE, BASE)
        } else {
            (TURN_RULE, INFERRED)
        };
        let mut seen: Vec<&str> = Vec::new();
        for (name, start, end) in addressed {
            out.relations.push(candidate(
                speaker,
                name,
                [*start, *end],
                rule,
                base,
                out.ontology,
            ));
            if !seen.contains(&name.as_str()) {
                seen.push(name);
                for &span in &turn.speech {
                    out.relations.push(candidate(
                        speaker,
                        name,
                        span,
                        TURN_RULE,
                        INFERRED,
                        out.ontology,
                    ));
                }
            }
        }
    }
}

fn solve_tagged(turns: &[Para], tagged: &[bool], out: &mut ConversationOutput<'_>) {
    for (turn, &tagged) in turns.iter().zip(tagged) {
        let speaker = tagged.then(|| turn.speakers[0].as_str());
        out.record_lines(turn, speaker, None);
        let Some(speaker) = speaker else { continue };
        for (name, start, end) in &turn.vocatives {
            if name != speaker {
                out.relations.push(candidate(
                    speaker,
                    name,
                    [*start, *end],
                    RULE,
                    BASE,
                    out.ontology,
                ));
            }
        }
    }
}

/// The quoted spans that hold each of a series of ascending positions.
pub(super) struct OpenQuotations<'a> {
    pieces: std::iter::Peekable<std::vec::IntoIter<([usize; 2], &'a DialogueLine)>>,
    open: Vec<([usize; 2], &'a DialogueLine)>,
}

impl<'a> OpenQuotations<'a> {
    pub(super) fn new(lines: &'a [DialogueLine]) -> Self {
        let mut pieces: Vec<_> = lines
            .iter()
            .flat_map(|line| line.spoken_spans.iter().map(move |&span| (span, line)))
            .collect();
        pieces.sort_unstable_by_key(|(span, _)| *span);
        Self {
            pieces: pieces.into_iter().peekable(),
            open: Vec::new(),
        }
    }

    /// Spans open at `start`, in order of where they begin. `start` must not decrease.
    pub(super) fn at(&mut self, start: usize) -> &[([usize; 2], &'a DialogueLine)] {
        self.open.retain(|(span, _)| span[1] > start);
        while let Some(piece) = self.pieces.next_if(|(span, _)| span[0] <= start) {
            if piece.0[1] > start {
                self.open.push(piece);
            }
        }
        &self.open
    }
}

/// Record who speaks to whom in each sentence of a settled line whose listener answers in the
/// line before or after it. One short exchange may be misread, so a pair that nothing else shows
/// talking needs `MIN_EXCHANGE` such lines.
pub(super) fn relate_turns(
    sentences: &[Sentence<'_>],
    lines: &[DialogueLine],
    ontology: &BTreeMap<String, String>,
    spoken: &mut Vec<RelationCandidate>,
) {
    fn pair<'a>(a: &'a str, b: &'a str) -> [&'a str; 2] {
        if a < b {
            [a, b]
        } else {
            [b, a]
        }
    }
    let mut exchanges: BTreeMap<[&str; 2], usize> = BTreeMap::new();
    let mut turns = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let (Some(speaker), Some(listener)) = (line.speaker.as_deref(), line.listener.as_deref())
        else {
            continue;
        };
        let answers = |other: Option<&DialogueLine>| {
            other.is_some_and(|other| other.speaker.as_deref() == Some(listener))
        };
        if line.is_surely_attributed()
            && speaker != listener
            && (answers(lines.get(i + 1)) || answers(i.checked_sub(1).map(|i| &lines[i])))
        {
            *exchanges.entry(pair(speaker, listener)).or_default() += 1;
            turns.push((line, speaker, listener));
        }
    }
    let supported: BTreeSet<[&str; 2]> = exchanges
        .into_iter()
        .filter(|(people, lines)| {
            *lines >= MIN_EXCHANGE
                || spoken
                    .iter()
                    .any(|r| pair(&r.subject, &r.object) == *people)
        })
        .map(|(people, _)| people)
        .collect();
    let mut known: BTreeSet<([usize; 2], String, String)> = spoken
        .iter()
        .map(|r| (r.span, r.subject.clone(), r.object.clone()))
        .collect();
    for (line, speaker, listener) in turns {
        if !supported.contains(&pair(speaker, listener)) {
            continue;
        }
        for &[start, end] in &line.spoken_spans {
            let first = sentences.partition_point(|s| s.start + s.text.len() <= start);
            for sentence in sentences[first..].iter().take_while(|s| s.start < end) {
                let span = [sentence.start, sentence.start + sentence.text.len()];
                if known.insert((span, speaker.to_string(), listener.to_string())) {
                    spoken.push(candidate(
                        speaker, listener, span, TURN_RULE, INFERRED, ontology,
                    ));
                }
            }
        }
    }
}

fn candidate(
    speaker: &str,
    listener: &str,
    span: [usize; 2],
    rule: &str,
    base: f32,
    ontology: &BTreeMap<String, String>,
) -> RelationCandidate {
    RelationCandidate {
        subject: speaker.to_string(),
        relation: normalize_relation("speaks_to", ontology),
        object: listener.to_string(),
        rule: rule.into(),
        span,
        base,
        gap: 0,
        stance: Stance::Asserted,
        single_filler: false,
        role: None,
        state: None,
        ends_state: false,
        symmetric: false,
        claim: Claim::default(),
        source: None,
    }
}

impl Turn {
    pub fn narrator(&self) -> Option<String> {
        let mut ranked: Vec<(&String, &usize)> = self.narrator_votes.iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(a.1));
        match ranked.as_slice() {
            [(name, &n), rest @ ..] if n >= 3 && rest.first().map_or(true, |r| n >= r.1 * 2) => {
                Some((*name).clone())
            }
            _ => None,
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = (&str, usize)> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(move |w| (w, w.as_ptr() as usize - text.as_ptr() as usize))
}

/// Source-fragment grouping used when resolving a document.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuoteMerging {
    /// Group using the original reporting-verb rule.
    Frozen,
    /// Use the strict reporting-gap probe.
    V4e,
    /// Require punctuation that supports resumption.
    Continuation,
    /// Recover omitted fragments using locally grounded reporting clauses.
    #[default]
    Reconstructed,
    /// Recover fragments and constrain later revisions of speaker choices.
    Guarded,
}

impl QuoteMerging {
    pub(super) fn reconstructs(self) -> bool {
        matches!(self, Self::Reconstructed | Self::Guarded)
    }
}

pub(super) fn merge_interrupted(
    text: &str,
    mut lines: Vec<DialogueLine>,
    pack: &LanguagePack,
    merging: QuoteMerging,
) -> Vec<DialogueLine> {
    lines.sort_by_key(|line| line.span);
    if merging.reconstructs() {
        return lines;
    }
    let mut merged: Vec<DialogueLine> = Vec::with_capacity(lines.len());
    for line in lines {
        match merged.last_mut() {
            Some(previous) if resumes(text, previous, &line, pack, merging) => {
                previous.span[1] = previous.span[1].max(line.span[1]);
                previous.spoken_spans.extend(line.spoken_spans);
                if previous.speaker.is_none() {
                    previous.speaker = line.speaker;
                    previous.tag_span = line.tag_span;
                } else if previous.tag_span.is_none() && previous.speaker == line.speaker {
                    previous.tag_span = line.tag_span;
                }
                if previous.listener.is_none() {
                    previous.listener = line.listener;
                }
            }
            _ => merged.push(line),
        }
    }
    merged
}

pub(super) fn resumes(
    text: &str,
    previous: &DialogueLine,
    next: &DialogueLine,
    pack: &LanguagePack,
    merging: QuoteMerging,
) -> bool {
    let agree = match (&previous.speaker, &next.speaker) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let (Some(&[open, end]), Some(&[start, close])) =
        (previous.spoken_spans.last(), next.spoken_spans.first())
    else {
        return false;
    };
    let Some(gap) = text.get(end..start) else {
        return false;
    };
    if !agree || paragraph_break(gap) {
        return false;
    }
    let report = |word: &str| lists(pack.speech_verbs, word);
    if merging == QuoteMerging::V4e {
        let trim = |c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\'' | '‘' | '’' | '“' | '”' | '«' | '»' | '「' | '」'
                )
        };
        let left = text[open..end].trim_matches(trim);
        let right = text[start..close].trim_matches(trim);
        let comma = gap.trim_end().ends_with([',', ';']);
        let lower = right.starts_with(char::is_lowercase);
        return gap.len() <= REPORTING_GAP_BYTES
            && !gap.contains('\n')
            && (left.ends_with(',') && (comma || lower)
                || lower && comma && left.ends_with(['!', '?']))
            && gap
                .split(|c: char| !c.is_alphabetic() && c != '-')
                .any(report);
    }
    if merging == QuoteMerging::Continuation {
        let report = gap.trim_start();
        let narration = report.trim_end();
        if narration.len() > REPORTING_GAP_BYTES {
            return false;
        }
        let trim = |c: char| c.is_whitespace() || is_quote_mark(c);
        let left = text[open..end].trim_end_matches(trim);
        let right = text[start..close].trim_start_matches(trim);
        let outside_comma = report.strip_prefix(',');
        let comma =
            left.ends_with(',') || (outside_comma.is_some() && !left.ends_with(['.', '?', '!']));
        let suspended = left.ends_with(['—', '…']) || left.ends_with("...");
        let paused = comma || suspended;
        let resumes_clause =
            comma && right.starts_with(char::is_lowercase) && !narration.ends_with(['.', '?', '!']);
        let framed_clause =
            narration.ends_with([',', ';']) && (paused || left.ends_with(['?', '!']));
        let single_clause = (resumes_clause || framed_clause)
            && (!narration.contains(['.', '?', '!'])
                || super::segment::split_sentences(narration, pack).len() == 1);
        let report = outside_comma.unwrap_or(report);
        if !(single_clause
            || (paused
                && next.tag_span.is_none()
                && compact_report(
                    report,
                    start - report.len(),
                    previous.tag_span,
                    pack,
                    suspended,
                )))
        {
            return false;
        }
    }
    let narration = gap
        .trim_start_matches(|c: char| {
            c.is_whitespace()
                || is_quote_mark(c)
                || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '—' | '-')
        })
        .trim_end_matches(|c: char| c.is_whitespace() || is_quote_mark(c));
    words(narration).any(|(word, _)| report(word))
}

fn compact_report(
    gap: &str,
    offset: usize,
    tag: Option<[usize; 2]>,
    pack: &LanguagePack,
    suspended: bool,
) -> bool {
    let Some(clause) = gap.trim().strip_suffix('.') else {
        return false;
    };
    if let Some([a, b]) = tag.filter(|&[a, b]| a >= offset && b <= offset + gap.len()) {
        let modifier = |part: &str| {
            part.is_empty()
                || (suspended && part.ends_with("ly") && part.chars().all(char::is_alphabetic))
        };
        if modifier(gap[..a - offset].trim())
            && gap[b - offset..]
                .trim_end()
                .strip_suffix('.')
                .is_some_and(|tail| modifier(tail.trim()))
        {
            return true;
        }
    }
    let mut words = clause.split_whitespace();
    let (Some(first), Some(second)) = (words.next(), words.next()) else {
        return false;
    };
    let third = words.next();
    if words.next().is_some()
        || ![Some(first), Some(second), third]
            .into_iter()
            .flatten()
            .all(|word| word.chars().all(char::is_alphabetic))
    {
        return false;
    }
    let subject = |word: &str| word.eq_ignore_ascii_case("i") || lists(pack.subject_pronouns, word);
    let report = |word: &str| lists(pack.speech_verbs, word);
    let adjacent = subject(first) && report(second) || report(first) && subject(second);
    match third {
        None => adjacent,
        Some(word) => {
            adjacent && word.ends_with("ly")
                || subject(first) && second.ends_with("ly") && report(word)
        }
    }
}

pub fn is_rule(rule: &str) -> bool {
    rule == RULE || rule == TURN_RULE
}

pub fn is_voice(name: &str, tags: usize, turn: &Turn, register: &Register) -> bool {
    !register.is_thing(name)
        && (register.is_person(name) || turn.voices.get(name).is_some_and(|&n| n >= tags))
}

fn is_vocative(sentence: &str, m: &EntityCandidate) -> bool {
    let before = sentence[..m.start].trim_end().chars().next_back();
    let after = sentence[m.end..].trim_start().chars().next();
    let opens = match before {
        None => true,
        Some(c) => c == ',' || is_quote_mark(c),
    };
    let closes = after.is_some_and(|c| matches!(c, ',' | '!' | '?' | ';') || is_quote_mark(c));
    opens && closes
}

fn tags_speech(
    sentence: &str,
    m: &EntityCandidate,
    quotes: &QuoteMap,
    pack: &LanguagePack,
) -> bool {
    speech_tag_span(sentence, [m.start, m.end], quotes, pack).is_some()
}

pub(super) fn names_quoted_speaker(
    sentence: &str,
    subject: [usize; 2],
    quotes: &QuoteMap,
    pack: &LanguagePack,
) -> bool {
    let tag = speech_tag_span(sentence, subject, quotes, pack).or_else(|| {
        let tail = &sentence[subject[1]..];
        let mut words = words(tail);
        let (adverb, a) = words.next()?;
        let (verb, b) = words.next()?;
        (adverb.ends_with("ly")
            && tail[..a].chars().all(char::is_whitespace)
            && tail[a + adverb.len()..b].chars().all(char::is_whitespace)
            && lists(pack.speech_verbs, verb))
        .then_some([subject[0], subject[1] + b + verb.len()])
    });
    tag.and_then(|tag| lines::attaches_to(sentence, quotes.ranges(), tag))
        .is_some()
}

pub(super) fn names_addressed_participant(
    sentence: &str,
    m: &EntityCandidate,
    quotes: &QuoteMap,
) -> bool {
    if !m.quoted || m.pronoun || !is_vocative(sentence, m) || interrupted(sentence, m, quotes) {
        return false;
    }
    let Some((open, close)) = quotes.range_at(m.start) else {
        return false;
    };
    let before = &sentence[open..m.start];
    let Some(after) = sentence.get(m.end..close) else {
        return false;
    };
    let you = |word: &str| word.eq_ignore_ascii_case("you") || word.eq_ignore_ascii_case("your");
    (after.trim_start().starts_with(',') && words(after).next().is_some_and(|(word, _)| you(word)))
        || (before.trim_end().ends_with(',') && words(before).any(|(word, _)| you(word)))
}

/// The narration up to the verb of a tag that qualifies the name after it: `” said the burly`,
/// `” said old`. The verb has to follow the quotation, because `asked about old` has another subject.
fn qualified_name<'a>(head: &'a str, pack: &LanguagePack) -> Option<&'a str> {
    const ALONE: [&str; 9] = [
        "old", "poor", "young", "little", "big", "dear", "good", "honest", "worthy",
    ];
    let mut rest = head;
    let mut nearest = None;
    for _ in 0..4 {
        let start = rest
            .rfind(|c: char| !c.is_alphabetic() && c != '-')
            .map_or(0, |at| {
                at + rest[at..].chars().next().map_or(0, char::len_utf8)
            });
        let word = &rest[start..];
        if word.is_empty() || !word.starts_with(char::is_lowercase) {
            return None;
        }
        if lists(pack.speech_verbs, word) {
            let qualified = nearest.is_some_and(|w| ALONE.contains(&w) || w == "the");
            let after_quote = rest[..start]
                .trim_end()
                .ends_with(['”', '"', '’', '\'', '»']);
            return (qualified && after_quote).then_some(rest);
        }
        nearest = Some(word);
        rest = rest[..start].trim_end();
    }
    None
}

fn speech_tag_span(
    sentence: &str,
    [start, end]: [usize; 2],
    quotes: &QuoteMap,
    pack: &LanguagePack,
) -> Option<[usize; 2]> {
    let is_verb = |w: &str| pack.speech_verbs.contains(&w.to_lowercase().as_str());
    let head = sentence[..start].trim_end();
    // French inversion: “dit-il”, “s'écria-t-elle”.
    let head = if pack.inverted_tags {
        let joined = head.strip_suffix('-').unwrap_or(head);
        joined.strip_suffix("-t").unwrap_or(joined)
    } else if pack.is_english() {
        qualified_name(head, pack).unwrap_or(head)
    } else {
        // An enclitic pronoun follows its verb: “respondeu-lhe Helena”.
        match head.rsplit_once('-') {
            Some((verb, clitic))
                if !clitic.is_empty() && clitic.chars().all(char::is_alphabetic) =>
            {
                verb
            }
            _ => head,
        }
    };
    let previous = head
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    if !previous.is_empty() && is_verb(previous) {
        let mut at = head.len() - previous.len();
        // The tag “s'écria” includes its elided pronoun.
        if pack.inverted_tags {
            let elided = sentence[..at]
                .strip_suffix(['\'', '\u{2019}'])
                .and_then(|h| h.strip_suffix('s'));
            at = elided.map_or(at, str::len);
        }
        if !quotes.inside(at) {
            return Some([at, end]);
        }
    }
    let tail = &sentence[end..];
    let offset = end + (tail.len() - tail.trim_start().len());
    let next = tail
        .trim_start()
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    (!next.is_empty() && is_verb(next) && !quotes.inside(offset))
        .then_some([start, offset + next.len()])
}

fn interrupted(sentence: &str, m: &EntityCandidate, quotes: &QuoteMap) -> bool {
    let Some((open, close)) = quotes.range_at(m.start) else {
        return false;
    };
    if m.end > close {
        return false;
    }
    interrupted_subject(&sentence[open..m.start], &sentence[m.end..close], || {
        let rest = &sentence[close..];
        let next = rest.find(is_quote_mark)?;
        rest[next..].chars().skip(1).find(|c| !c.is_whitespace())
    })
}

pub(super) fn interrupted_subject(
    before: &str,
    after: &str,
    resumed: impl FnOnce() -> Option<char>,
) -> bool {
    let alone = |s: &str| {
        s.chars()
            .all(|c| c.is_whitespace() || c == ',' || is_quote_mark(c))
    };
    alone(before) && alone(after) && resumed().is_some_and(char::is_lowercase)
}

#[cfg(test)]
mod tests {
    use super::{
        merge_interrupted, names_one, relate_turns, QuoteMerging, MIN_EXCHANGE, REPORTING_GAP_BYTES,
    };
    use crate::heuristic::{entities::coreference::Document, pack::ENGLISH, Context, WordTable};
    use crate::types::DialogueLine;

    fn line(text: &str, spoken: &[&str], speaker: Option<&str>) -> DialogueLine {
        let spans: Vec<[usize; 2]> = spoken
            .iter()
            .map(|s| {
                let at = text.find(s).expect("spoken text");
                [at, at + s.len()]
            })
            .collect();
        DialogueLine {
            speaker: speaker.map(str::to_string),
            listener: None,
            span: [spans[0][0], spans.last().expect("span")[1]],
            spoken_spans: spans,
            tag_span: None,
            supplied: false,
            confidence: None,
            listener_confidence: None,
            possible_speakers: Vec::new(),
        }
    }

    #[test]
    fn a_surname_and_its_full_name_are_one_person_but_a_son_is_not_his_father() {
        assert!(names_one("darnay", "charles_darnay") && names_one("charles_darnay", "darnay"));
        assert!(!names_one("jerry", "young_jerry") && !names_one("nay", "darnay"));
        assert!(names_one("bingley", "mr_bingley") && !names_one("bingley", "miss_bingley"));
        assert!(!names_one("defarge", "madame_defarge"));
        assert!(!names_one("mr_vane", "john_vane") && !names_one("vane", "sir_john_vane"));
    }

    #[test]
    fn a_short_exchange_alone_does_not_relate_two_people() {
        let turns = ["“One.”", "“Two.”", "“Three.”", "“Four.”", "“Five.”"];
        let related = |count: usize| {
            let text = turns[..count].join("\n\n");
            let lines: Vec<DialogueLine> = turns[..count]
                .iter()
                .enumerate()
                .map(|(i, turn)| {
                    let [speaker, listener] = if i % 2 == 0 {
                        ["ivo", "petra"]
                    } else {
                        ["petra", "ivo"]
                    };
                    DialogueLine {
                        listener: Some(listener.to_string()),
                        ..line(&text, &[turn], Some(speaker))
                    }
                })
                .collect();
            let opts = crate::Options::default();
            let words = WordTable::new(&text);
            let document = Document::read(&words, &opts, &ENGLISH, &Context::default(), false);
            let mut spoken = Vec::new();
            let sentences = &document.expect("document").sentences;
            relate_turns(sentences, &lines, &opts.ontology, &mut spoken);
            spoken.len()
        };
        assert_eq!(related(MIN_EXCHANGE - 1), 0);
        assert_eq!(related(MIN_EXCHANGE), MIN_EXCHANGE);
        assert_eq!(related(MIN_EXCHANGE + 1), MIN_EXCHANGE + 1);
    }

    #[test]
    fn a_reported_interruption_joins_one_quotation() {
        let text = "\"Oh no!\" cried Nora, \"the lamp is out!\" She sat. \"We found a boat,\" said he. \"It leaks.\"";
        let lines = vec![
            line(text, &["\"Oh no!\""], Some("nora")),
            line(text, &["\"the lamp is out!\""], None),
            line(text, &["\"We found a boat,\""], None),
            line(text, &["\"It leaks.\""], Some("dev")),
        ];
        let merged = merge_interrupted(text, lines, &ENGLISH, QuoteMerging::Frozen);
        assert_eq!(merged.len(), 2, "{merged:?}");
        assert_eq!(merged[0].spoken_spans.len(), 2);
        assert_eq!(merged[0].speaker.as_deref(), Some("nora"));
        assert_eq!(merged[1].speaker.as_deref(), Some("dev"));
        assert_eq!(merged[1].span[1], text.len());
    }

    #[test]
    fn disagreeing_speakers_and_paragraph_breaks_keep_lines_apart() {
        let text = "\"Yes,\" said Elena; \"no,\" said Marco.\n\n\"Well,\" said Marco.\n \n\"Go,\" she said.";
        let lines = vec![
            line(text, &["\"Yes,\""], Some("elena")),
            line(text, &["\"no,\""], Some("marco")),
            line(text, &["\"Well,\""], Some("marco")),
            line(text, &["\"Go,\""], None),
        ];
        assert_eq!(
            merge_interrupted(text, lines, &ENGLISH, QuoteMerging::Frozen).len(),
            4
        );
    }

    #[test]
    fn reporting_gap_is_bounded() {
        for size in [
            REPORTING_GAP_BYTES - 1,
            REPORTING_GAP_BYTES,
            REPORTING_GAP_BYTES + 1,
        ] {
            let left = "“Wait,”";
            let right = "“Stay here.”";
            let gap = format!("she{}said.", " ".repeat(size - "shesaid.".len()));
            let text = format!("{left} {gap} {right}");
            let lines = vec![
                line(&text, &[left], Some("nora")),
                line(&text, &[right], None),
            ];
            let merged = merge_interrupted(&text, lines, &ENGLISH, QuoteMerging::Continuation);
            assert_eq!(
                merged.len(),
                if size <= REPORTING_GAP_BYTES { 1 } else { 2 }
            );
        }
    }

    use super::Turn;

    #[test]
    fn a_narrator_needs_three_votes_and_twice_the_runner_up() {
        let narrator = |votes: &[(&str, usize)]| {
            Turn {
                narrator_votes: votes.iter().map(|(n, c)| (n.to_string(), *c)).collect(),
                ..Turn::default()
            }
            .narrator()
        };
        assert_eq!(narrator(&[("jane", 2)]), None);
        assert_eq!(narrator(&[("jane", 3)]).as_deref(), Some("jane"));
        assert_eq!(
            narrator(&[("jane", 4), ("rose", 2)]).as_deref(),
            Some("jane")
        );
        assert_eq!(narrator(&[("jane", 4), ("rose", 3)]), None);
    }
}
