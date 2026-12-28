//! A second reading of untagged speech, with the whole exchange in view.
//!
//! Every possible speaker of a line is scored from the evidence around the line, then again beside the
//! first scores of the lines before and after it, and once more when it is known whom those lines are
//! spoken to.

use super::diction::{Diction, DICTION};
use super::focus::{Focus, Place, FOCUS};
use super::patterns::{self, Mark};
use super::speech::{Turn, FEATURE_COUNT};
use super::{Identity, Occurrence, People};
use crate::heuristic::dialogue::guesses;
use crate::heuristic::entities::{coreference::role_gender, gender, given, register::Register};
use crate::heuristic::forest;
use crate::heuristic::pack::{among, lists};
use crate::text::{
    ceil_char_boundary, first_paragraph_mark, last_paragraph_mark, marked_paragraphs,
    paragraph_break,
};
use crate::{DialogueLine, Gender, Result};
use std::collections::{BTreeMap, BTreeSet};

/// Evidence for one possible speaker before the neighbouring lines are scored.
pub(in crate::heuristic) const LOCAL: usize = 2 * FEATURE_COUNT + 51;
/// Evidence the neighbouring scores add.
pub(in crate::heuristic) const NEARBY: usize = 33;
/// Evidence the likely listeners of the neighbouring lines add.
pub(in crate::heuristic) const HEARD: usize = 2;
/// Evidence from the words that describe the speaker, as in `said the squire`.
const DESCRIBED: usize = 4;
/// Evidence from who is talked about in the lines around.
const TALKED_OF: usize = 4;
/// Evidence from the narration and the talk around a line.
pub(in crate::heuristic) const AROUND: usize = FOCUS + DESCRIBED + TALKED_OF;
/// The lines whose listeners count, by their distance.
const BESIDE: [isize; HEARD] = [-1, 1];

/// How often a speech tag's speaker is right on public fiction.
pub(super) const TAGGED: f32 = 0.97;
/// A speaker less likely than this is not named at all.
pub(crate) const WORTH_NAMING: f32 = 0.35;

/// Narration longer than this many bytes ends an exchange.
const EXCHANGE_GAP: usize = 700;
/// Lines read on each side.
const REACH: usize = 6;
const LONGEST_GAP: usize = 4_000;

#[derive(Clone)]
pub(super) struct Possible {
    pub id: Identity,
    pub local: [f32; LOCAL],
    pub around: [f32; AROUND],
}

/// The people of the text, with every name of one person under one identity.
pub(super) struct Cast<'a> {
    people: &'a People<'a>,
    /// The identity that stands for each identity.
    stands: Vec<Identity>,
    names: Vec<Occurrence>,
    /// How many times each identity is named.
    seen: Vec<usize>,
    /// Log odds that each identity is a woman, by every name of theirs.
    womanly: Vec<Option<f32>>,
    /// The words of every name each identity goes by.
    known_as: Vec<BTreeSet<String>>,
}

impl<'a> Cast<'a> {
    pub(super) fn new(
        people: &'a People<'a>,
        joins: &BTreeMap<String, String>,
        register: &Register,
    ) -> Self {
        let stands: Vec<Identity> = (0..people.profiles.len())
            .map(|id| {
                joins
                    .get(people.id(id))
                    .and_then(|kept| people.ids.get(kept.as_str()).copied())
                    .unwrap_or(id)
            })
            .collect();
        let names = people
            .names
            .iter()
            .map(|&m| Occurrence {
                id: stands[m.id],
                ..m
            })
            .collect::<Vec<_>>();
        let mut seen = vec![0; people.profiles.len()];
        for m in &names {
            seen[m.id] += 1;
        }
        let mut called: Vec<Vec<&str>> = (0..people.profiles.len())
            .map(|id| vec![people.id(id)])
            .collect();
        for (id, &stands) in stands.iter().enumerate() {
            if id != stands {
                called[stands].push(people.id(id));
            }
            let aliases = people.profiles[id].aliases.iter().map(String::as_str);
            called[stands].extend(aliases);
        }
        let womanly = called.iter().map(|names| register.womanly(names)).collect();
        let known_as = called.iter().map(|names| name_words(names)).collect();
        Self {
            people,
            stands,
            names,
            seen,
            womanly,
            known_as,
        }
    }

    fn identity(&self, id: Option<&str>) -> Option<Identity> {
        self.people.ids.get(id?).map(|&id| self.stands[id])
    }

    fn gender(&self, id: Identity) -> Option<Gender> {
        if let Some(odds) = self.womanly[id] {
            return gender::known(odds);
        }
        self.people
            .gender(id)
            .or_else(|| {
                let joined = self.stands.iter().enumerate();
                joined
                    .filter(|&(_, &stands)| stands == id)
                    .find_map(|(other, _)| self.people.gender(other))
            })
            .or_else(|| given::gender(self.people.id(id)))
    }
}

/// What a line shows whoever says it.
struct Scene {
    speaker: Option<Identity>,
    listener: Option<Identity>,
    tagged: bool,
    before: [usize; 2],
    paragraph: [usize; 2],
    narration: usize,
    new_paragraph: bool,
    addressed: Vec<Identity>,
    /// The people the line names without speaking to them.
    talked_of: Vec<Identity>,
    address: f32,
    question: bool,
    exchange: usize,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
        .filter(|w| !w.is_empty())
}

/// One when only `male` words occur, minus one when only `female` words do.
fn leaning<const M: usize, const F: usize>(
    text: &str,
    male: &[&str; M],
    female: &[&str; F],
) -> f32 {
    let (mut he, mut she) = (false, false);
    for word in words(text) {
        he |= among(male, word);
        she |= among(female, word);
    }
    flag(he) - flag(she)
}

/// The sex of an unnamed speaker, as in “said the little old lady” and “her father replied”.
fn tag_gender<'a>(
    text: &'a str,
    spoken_spans: &[[usize; 2]],
    speech_verbs: &[&str],
) -> Option<Gender> {
    const LONGEST_TAG: usize = 80;
    let from = spoken_spans.first()?[1];
    let to = match spoken_spans.get(1) {
        Some(resumed) => resumed[0],
        None => ceil_char_boundary(text, (from + LONGEST_TAG).min(text.len())),
    };
    let tag = text.get(from..to)?;
    let tag = tag.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '”' | '’' | '\'' | ',' | '—' | '-')
    });
    let bare = |word: &'a str| word.trim_end_matches(|c: char| !c.is_alphabetic());
    let mut words = tag.split_whitespace().take(7);
    let mut word = words.next()?;
    let spoken = lists(speech_verbs, word);
    if spoken {
        word = words.next()?;
    }
    if !among(
        &["the", "a", "an", "his", "her", "my", "their", "our"],
        word,
    ) {
        return None;
    }
    for word in words.by_ref() {
        let noun = bare(word);
        if let Some(gender) = role_gender(noun) {
            return (spoken
                || noun == word && words.next().is_some_and(|w| lists(speech_verbs, bare(w))))
            .then_some(gender);
        }
        if noun != word && !word.ends_with(',')
            || among(
                &["of", "to", "in", "and", "with", "from", "the", "at", "by"],
                word,
            )
        {
            return None;
        }
    }
    None
}

fn pronouns(text: &str) -> f32 {
    leaning(
        text,
        &["he", "his", "him", "himself"],
        &["she", "her", "hers", "herself"],
    )
}

fn forms_of_address(text: &str) -> f32 {
    leaning(
        text,
        &[
            "sir", "mister", "lord", "fellow", "chap", "father", "papa", "brother", "uncle", "son",
            "boy", "lad",
        ],
        &[
            "madam", "ma'am", "ma’am", "miss", "lady", "mother", "mamma", "mama", "sister", "aunt",
            "daughter", "girl",
        ],
    )
}

fn flag(value: bool) -> f32 {
    f32::from(u8::from(value))
}

fn count(value: usize) -> f32 {
    value as f32
}

fn within(names: &[Occurrence], [start, end]: [usize; 2]) -> &[Occurrence] {
    let from = names.partition_point(|m| m.span[0] < start);
    let to = names.partition_point(|m| m.span[0] < end);
    &names[from..to.max(from)]
}

/// Whether the quoted name `m` is called out to rather than talked about.
fn called_out(text: &str, [start, end]: [usize; 2], m: &Occurrence) -> bool {
    let ahead = text[start..m.span[0]].trim_end();
    let follows = text[m.span[1]..end].chars().next();
    let closes = follows.map_or(true, |c| ",.!?;\"'”’—".contains(c));
    let opens = m.span[0] - start < 4
        || words(&ahead[ceil_char_boundary(ahead, ahead.len().saturating_sub(12))..])
            .last()
            .is_some_and(|w| ahead.ends_with(w) && among(&["dear", "oh", "ah", "my"], w));
    closes && (ahead.ends_with(',') || opens)
}

fn scenes(
    text: &str,
    lines: &[DialogueLine],
    cast: &Cast<'_>,
    threads: usize,
) -> Result<Vec<Scene>> {
    let identity = |id: &Option<String>| cast.identity(id.as_deref());
    let read = |i: usize| {
        let line = &lines[i];
        let [start, end] = line.span;
        let before = i.checked_sub(1).map_or(0, |j| lines[j].span[1]).min(start);
        let after = lines.get(i + 1).map_or(text.len(), |l| l.span[0]).max(end);
        let gap = &text[before..start];
        let opening = last_break(gap).map_or(before, |at| before + at);
        let closing = first_break(&text[end..after]).map_or(after, |at| end + at);
        let mut addressed = Vec::new();
        let mut talked_of = Vec::new();
        let mut spoken = String::new();
        for &span in &line.spoken_spans {
            spoken.push_str(&text[span[0]..span[1]]);
            spoken.push(' ');
            for m in within(&cast.names, span) {
                if !m.direct || m.span[1] > span[1] {
                    continue;
                }
                let named = if called_out(text, span, m) {
                    &mut addressed
                } else {
                    &mut talked_of
                };
                if !named.contains(&m.id) {
                    named.push(m.id);
                }
            }
        }
        Scene {
            speaker: identity(&line.speaker),
            listener: identity(&line.listener),
            tagged: line.tag_span.is_some() && line.speaker.is_some(),
            before: [before, start],
            paragraph: [opening, closing],
            narration: gap.trim().len(),
            new_paragraph: paragraph_break(gap),
            addressed,
            talked_of,
            address: forms_of_address(&spoken),
            question: spoken
                .trim_end_matches(|c: char| c.is_whitespace() || "\"'”’".contains(c))
                .ends_with('?'),
            exchange: 0,
        }
    };
    let parts = crate::parallel::ranges(lines.len(), threads, |range| {
        Ok(range.map(read).collect::<Vec<_>>())
    })?;
    let mut scenes: Vec<_> = parts.into_iter().flatten().collect();
    let mut exchange = 0;
    for scene in &mut scenes {
        exchange += usize::from(scene.narration > EXCHANGE_GAP);
        scene.exchange = exchange;
    }
    Ok(scenes)
}

/// Where the text after the last blank line of `gap` begins.
fn last_break(gap: &str) -> Option<usize> {
    if let Some(at) = last_paragraph_mark(gap) {
        return Some(at);
    }
    let mut at = None;
    let (mut start, mut blank) = (0, false);
    for (n, line) in gap.split_inclusive('\n').enumerate() {
        if n > 0 && line.trim().is_empty() && line.ends_with('\n') {
            blank = true;
        } else if blank {
            at = Some(start);
            blank = false;
        }
        start += line.len();
    }
    if blank {
        Some(gap.len())
    } else {
        at
    }
}

/// Where the first blank line of `gap` begins.
fn first_break(gap: &str) -> Option<usize> {
    if let Some(at) = first_paragraph_mark(gap) {
        return Some(at);
    }
    let mut start = 0;
    for (n, line) in gap.split_inclusive('\n').enumerate() {
        if n > 0 && line.trim().is_empty() && line.ends_with('\n') {
            return Some(start);
        }
        start += line.len();
    }
    None
}

/// The evidence for each possible speaker of each line.
fn evidence(
    text: &str,
    lines: &[DialogueLine],
    turns: &[Turn],
    cast: &Cast<'_>,
    threads: usize,
) -> Result<(Vec<Vec<Possible>>, Vec<Standing>)> {
    let text = &*marked_paragraphs(text);
    let scenes = scenes(text, lines, cast, threads)?;
    let mut tags = vec![0usize; cast.stands.len()];
    for scene in scenes.iter().filter(|s| s.tagged) {
        if let Some(id) = scene.speaker {
            tags[id] += 1;
        }
    }
    let all_tags = tags.iter().sum::<usize>().max(1);
    let narrator = cast.people.narrator.map(|id| cast.stands[id]);
    let focus = Focus::read(
        text,
        lines,
        &cast.names,
        narrator,
        cast.people.speech_verbs,
        |id| cast.gender(id),
    );
    let possible = crate::parallel::ranges(lines.len(), threads, |range| {
        Ok(range
            .map(|i| {
                line_evidence(
                    text, lines, turns, cast, &scenes, &focus, i, &tags, all_tags,
                )
            })
            .collect::<Vec<_>>())
    })?
    .into_iter()
    .flatten()
    .collect();
    let standing = scenes
        .iter()
        .map(|s| Standing {
            speaker: s.speaker,
            tagged: s.tagged,
            exchange: s.exchange,
            break_before: match s.narration {
                0..=2 => 0,
                3..=59 => 1,
                60..=249 => 2,
                250..=EXCHANGE_GAP => 3,
                _ => 4,
            } + if s.new_paragraph { 5 } else { 0 },
        })
        .collect();
    Ok((possible, standing))
}

/// What the second scoring needs to know about a line.
pub(super) struct Standing {
    pub speaker: Option<Identity>,
    pub tagged: bool,
    pub exchange: usize,
    /// How the line is set off from the one before, as an index into [`TURNS`].
    break_before: usize,
}

/// How the narration beside a line reports it: `she said`, `said her mother`, `He rose and asked:`.
#[derive(Default)]
struct Report {
    /// 1 when “he” reports the line, -1 when “she” does.
    sex: i8,
    first_person: bool,
    /// A relative of somebody else speaks: `said his mother`.
    related: bool,
    /// `said the other`, `cried another`.
    other: bool,
    /// Somebody the narration only describes speaks: `said the lad`.
    described: bool,
    /// The sentence that reports it, outside the quotation.
    clause: [usize; 2],
}

impl Report {
    fn pronoun(&self) -> bool {
        self.sex != 0 || self.first_person
    }

    fn read(&mut self, subject: &str) -> bool {
        match subject.to_ascii_lowercase().as_str() {
            "he" => self.sex = 1,
            "she" => self.sex = -1,
            "i" => self.first_person = true,
            "his" | "her" | "my" | "their" => self.related = true,
            _ => return false,
        }
        true
    }
}

fn reported_by(text: &str, spoken: &[[usize; 2]], paragraph: [usize; 2], verbs: &[&str]) -> Report {
    let verb = |word: &&str| verbs.contains(&word.to_ascii_lowercase().as_str());
    let split = |part: &str| -> Vec<String> {
        part.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut report = Report::default();
    for (n, span) in spoken.iter().enumerate() {
        let close = spoken.get(n + 1).map_or(paragraph[1], |next| next[0]);
        let after = &text[span[1]..close.max(span[1])];
        let stop = after
            .find(['.', '!', '?', ';', '“', '"'])
            .unwrap_or(after.len());
        let words = split(&after[..stop]);
        let words: Vec<&str> = words.iter().map(String::as_str).take(4).collect();
        let subject = match words[..] {
            [first, second, ..] if verb(&first) => Some(second),
            [first, second, ..] if verb(&second) => Some(first),
            [first, second, third, ..] if second.ends_with("ly") && verb(&third) => Some(first),
            _ => None,
        };
        if let Some(subject) = subject {
            report.clause = [span[1], span[1] + stop];
            report.read(subject);
            let described = words
                .iter()
                .position(|w| matches!(*w, "the" | "a" | "an" | "The" | "A" | "An"));
            report.described = described.is_some();
            report.other = words.iter().any(|w| matches!(*w, "other" | "another"));
            return report;
        }
    }
    let Some(&[start, _]) = spoken.first() else {
        return report;
    };
    let before = &text[paragraph[0].min(start)..start];
    let lead = before.trim_end();
    if !lead.ends_with([',', ':', '—', '–', '-']) {
        return report;
    }
    let from = lead.rfind(['.', '!', '?', '”', '"']).map_or(0, |at| {
        at + lead[at..].chars().next().map_or(0, char::len_utf8)
    });
    let words = split(&lead[from..]);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let Some(at) = words.iter().rposition(verb) else {
        return report;
    };
    report.clause = [paragraph[0] + from, start];
    let nearest = at.checked_sub(1).and_then(|j| words.get(j)).copied();
    // “She kissed Edna, and whispered” shares the subject that opens the sentence.
    if !nearest.is_some_and(|word| report.read(word)) {
        let opener = words.iter().take(at).find(|w| {
            !matches!(
                w.to_ascii_lowercase().as_str(),
                "then" | "but" | "and" | "so"
            )
        });
        if let Some(opener) = opener.filter(|w| {
            !matches!(
                w.to_ascii_lowercase().as_str(),
                "his" | "her" | "my" | "their"
            )
        }) {
            report.read(opener);
        }
    }
    report
}

/// The words of the names and descriptions of one person.
fn name_words(names: &[&str]) -> BTreeSet<String> {
    let mut known: BTreeSet<String> = names
        .iter()
        .flat_map(|name| name.split(|c: char| !c.is_alphabetic() && c != '-'))
        .filter(|w| w.len() > 1 && !among(&["the", "an", "of", "and"], w))
        .map(str::to_lowercase)
        .collect();
    for (short, long) in [("dr", "doctor"), ("prof", "professor")] {
        if known.contains(short) {
            known.insert(long.to_owned());
        }
    }
    known
}

/// The words that describe the speaker in a speech tag, the noun last: `the old squire`, `his wife`.
fn described_speaker(text: &str, [start, end]: [usize; 2], verbs: &[&str]) -> Vec<String> {
    const LONGEST: usize = 4;
    let clause = &text[start..end.max(start)];
    let mut at = 0;
    let mut phrase = Vec::new();
    let mut open = false;
    while let Some(skip) = clause[at..].find(char::is_alphabetic) {
        if open && clause[at..at + skip].contains(|c: char| !c.is_whitespace()) {
            break;
        }
        let from = at + skip;
        let to = clause[from..]
            .find(|c: char| !c.is_alphabetic() && c != '-')
            .map_or(clause.len(), |length| from + length);
        let word = &clause[from..to];
        at = to;
        if !open {
            open = among(
                &[
                    "the", "a", "an", "his", "her", "my", "their", "our", "another",
                ],
                word,
            );
            continue;
        }
        if lists(verbs, word)
            || word.ends_with("ly")
            || among(
                &[
                    "and", "or", "of", "in", "on", "at", "to", "who", "with", "from", "for", "as",
                    "after", "when", "while", "without", "by", "went", "had", "was",
                ],
                word,
            )
            || phrase.len() == LONGEST
        {
            break;
        }
        phrase.push(word.to_lowercase());
    }
    phrase
}

fn opens_sentence(text: &str, at: usize) -> bool {
    let head = text[..at].trim_end();
    head.is_empty()
        || head.ends_with(['.', '!', '?', '”', '"', '’', '—'])
        || paragraph_break(&text[head.len()..at])
}

/// Whether the clause names somebody only as the owner of what follows: `Edna’s sister`.
fn owns(text: &str, names: &[Occurrence], id: Identity) -> bool {
    names.iter().any(|m| {
        m.id == id && (text[m.span[1]..].starts_with("’s ") || text[m.span[1]..].starts_with("'s "))
    })
}

#[allow(clippy::too_many_arguments)]
fn line_evidence(
    text: &str,
    lines: &[DialogueLine],
    turns: &[Turn],
    cast: &Cast<'_>,
    scenes: &[Scene],
    focus: &Focus,
    i: usize,
    tags: &[usize],
    all_tags: usize,
) -> Vec<Possible> {
    let scene = &scenes[i];
    let previous = i.checked_sub(1).map(|j| &scenes[j]);
    let next = scenes.get(i + 1);
    let [start, end] = lines[i].span;
    let mut found: Vec<(Identity, Option<[f32; FEATURE_COUNT]>)> = Vec::new();
    for choice in &turns[i].choices {
        let Some(id) = choice.id.map(|id| cast.stands[id]) else {
            continue;
        };
        if let Some((_, Some(known))) = found.iter_mut().find(|(other, _)| *other == id) {
            for (known, &value) in known.iter_mut().zip(&choice.features) {
                *known = known.max(value);
            }
        } else {
            found.push((id, Some(choice.features)));
        }
    }
    let nearby = [i.checked_sub(1), i.checked_sub(2), Some(i + 1), Some(i + 2)];
    for id in std::iter::once(scene.speaker).chain(
        nearby
            .into_iter()
            .flatten()
            .map(|j| scenes.get(j).and_then(|s| s.speaker)),
    ) {
        if let Some(id) = id.filter(|id| found.iter().all(|(other, _)| other != id)) {
            found.push((id, None));
        }
    }
    if let Some(gender) = tag_gender(text, &lines[i].spoken_spans, cast.people.speech_verbs) {
        found.retain(|&(id, _)| cast.gender(id).map_or(true, |own| own == gender));
    }
    let mut best = [0.0f32; FEATURE_COUNT];
    for features in found.iter().filter_map(|(_, f)| f.as_ref()) {
        for (top, &value) in best.iter_mut().zip(features) {
            *top = top.max(value);
        }
    }

    let names = &cast.names;
    let lead = within(names, [scene.paragraph[0], start]);
    let tail = within(names, [end, scene.paragraph[1]]);
    let gap = within(
        names,
        [
            scene.before[0].max(start.saturating_sub(LONGEST_GAP)),
            start,
        ],
    );
    let mut beat = String::new();
    beat.push_str(&text[scene.paragraph[0]..start]);
    let mut middle: Vec<&Occurrence> = Vec::new();
    for pair in lines[i].spoken_spans.windows(2) {
        let between = [pair[0][1], pair[1][0].max(pair[0][1])];
        beat.push(' ');
        beat.push_str(&text[between[0]..between[1]]);
        middle.extend(within(names, between));
    }
    beat.push(' ');
    beat.push_str(&text[end..scene.paragraph[1]]);
    let beat = pronouns(&beat);
    let gap_start =
        ceil_char_boundary(text, scene.before[0].max(start.saturating_sub(LONGEST_GAP)));
    let before = pronouns(&text[gap_start..start]);
    let own: Vec<&Occurrence> = lead
        .iter()
        .chain(middle.iter().copied())
        .chain(tail)
        .collect();
    let others = |all: &mut dyn Iterator<Item = Identity>, id: Identity| {
        count(
            all.filter(|&other| other != id)
                .collect::<BTreeSet<_>>()
                .len(),
        )
    };
    let mut close = BTreeMap::<Identity, usize>::new();
    for m in within(names, [start.saturating_sub(3_000), end + 1_500]) {
        *close.entry(m.id).or_default() += 1;
    }
    let all_close = close.values().sum::<usize>().max(1);
    let report = reported_by(
        text,
        &lines[i].spoken_spans,
        scene.paragraph,
        cast.people.speech_verbs,
    );
    // The names that open a sentence before the line, latest first.
    let mut subjects: Vec<Identity> = Vec::new();
    for m in gap.iter().rev().filter(|m| opens_sentence(text, m.span[0])) {
        if !subjects.contains(&m.id) {
            subjects.push(m.id);
        }
    }
    let said = f32::from(report.sex);
    let fits = |id: Identity| {
        report.sex == 0
            || cast
                .gender(id)
                .map_or(true, |own| (own == Gender::Masculine) == (report.sex > 0))
    };
    let mut recent: Vec<Identity> = Vec::new();
    for m in gap.iter().rev().filter(|m| fits(m.id)) {
        if !recent.contains(&m.id) {
            recent.push(m.id);
        }
    }
    let place = |row: &[Identity], id: Identity| {
        count(
            row.iter()
                .position(|&other| other == id)
                .map_or(9, |at| at.min(8)),
        )
    };

    let ids: Vec<Identity> = found.iter().map(|&(id, _)| id).collect();
    let place_of_line = Place {
        span: [start, end],
        paragraph: scene.paragraph,
        after: scene.before[0],
        said: report.sex,
        clause: report.clause,
    };
    let beside = &scenes[i.saturating_sub(REACH)..(i + REACH + 1).min(scenes.len())];
    let noun = described_speaker(text, report.clause, cast.people.speech_verbs);
    let answers = |id: Identity| noun.last().is_some_and(|w| cast.known_as[id].contains(w));
    let answering = found.iter().filter(|&&(id, _)| answers(id)).count();
    let noun_sex = match noun.last().and_then(|w| role_gender(w)) {
        Some(Gender::Masculine) => 1.0,
        Some(Gender::Feminine) => -1.0,
        _ => 0.0,
    };
    let followed = focus.weigh(&place_of_line, &ids, |id| cast.gender(id));

    found
        .iter()
        .zip(followed)
        .map(|(&(id, ref features), focus)| {
            // From 1 for a man to -1 for a woman, nearer 0 the less the text settles it.
            let sex = match (cast.womanly[id], cast.gender(id)) {
                (Some(odds), _) => -(odds / 2.0).tanh(),
                (None, Some(Gender::Masculine)) => 1.0,
                (None, Some(Gender::Feminine)) => -1.0,
                (None, None) => 0.0,
            };
            let is = |other: Option<Identity>| flag(other == Some(id));
            let calls =
                |scene: Option<&Scene>| flag(scene.is_some_and(|s| s.addressed.contains(&id)));
            let here = close.get(&id).copied().unwrap_or(0);
            let mut local = [0.0f32; LOCAL];
            if let Some(features) = features {
                local[..FEATURE_COUNT].copy_from_slice(features);
            }
            for at in 0..FEATURE_COUNT {
                local[FEATURE_COUNT + at] = local[at] - best[at];
            }
            local[2 * FEATURE_COUNT..].copy_from_slice(&[
                flag(features.is_some()),
                count(found.len()),
                is(scene.speaker),
                flag(scene.speaker.is_none()),
                sex,
                is(lead.first().map(|m| m.id)),
                is(tail.first().map(|m| m.id)),
                is(middle.first().map(|m| m.id)),
                flag(own.iter().any(|m| m.id == id)),
                flag(own.iter().any(|m| m.id == id && m.direct)),
                others(&mut own.iter().map(|m| m.id), id),
                is(gap.last().map(|m| m.id)),
                is(gap.first().map(|m| m.id)),
                flag(gap.iter().any(|m| m.id == id && m.direct)),
                others(&mut gap.iter().map(|m| m.id), id),
                beat * sex,
                before * sex,
                beat,
                calls(Some(scene)),
                flag(scene.addressed.iter().any(|&other| other != id)),
                scene.address * sex,
                calls(previous),
                calls(next),
                previous.map_or(0.0, |s| s.address * sex),
                next.map_or(0.0, |s| s.address * sex),
                flag(previous.is_some_and(|s| s.question)),
                flag(scene.question),
                count(here),
                count(here) / count(all_close),
                count(tags[id]) / count(all_tags),
                flag(scene.new_paragraph),
                count(scene.narration.min(1_500)),
                next.map_or(1.0, |s| flag(s.new_paragraph)),
                next.map_or(1_500.0, |s| count(s.narration.min(1_500))),
                count((end - start).min(1_500)),
                is(previous.and_then(|s| s.listener)),
                is(next.and_then(|s| s.listener)),
                is(scene.listener),
                said * sex,
                said,
                flag(report.first_person),
                flag(report.related),
                flag(report.other),
                flag(report.described),
                flag(report.pronoun() && within(names, report.clause).iter().any(|m| m.id == id)),
                flag(
                    !report.pronoun()
                        && within(names, report.clause).first().map(|m| m.id) == Some(id),
                ),
                place(&subjects, id),
                place(&recent, id),
                count(cast.seen[id]) / count(cast.names.len()),
                flag(cast.people.id(id).contains(' ')),
                flag(owns(text, within(names, report.clause), id)),
            ]);
            let described = [
                flag(answers(id)),
                flag(answering > usize::from(answers(id))),
                count(
                    noun.iter()
                        .filter(|w| cast.known_as[id].contains(*w))
                        .count(),
                ),
                noun_sex * sex,
            ];
            let talked_of = [
                flag(scene.talked_of.contains(&id)),
                flag(previous.is_some_and(|s| s.talked_of.contains(&id))),
                flag(next.is_some_and(|s| s.talked_of.contains(&id))),
                count(beside.iter().filter(|s| s.talked_of.contains(&id)).count()),
            ];
            let mut around = [0.0; AROUND];
            around[..FOCUS].copy_from_slice(&focus);
            around[FOCUS..][..DESCRIBED].copy_from_slice(&described);
            around[FOCUS + DESCRIBED..].copy_from_slice(&talked_of);
            Possible { id, local, around }
        })
        .collect()
}

/// A tagged line is certain.
fn settle(possible: &[Vec<Possible>], standing: &[Standing], scores: &mut [Vec<f32>]) {
    for ((row, line), scores) in possible.iter().zip(standing).zip(scores) {
        if line.tagged {
            for (score, p) in scores.iter_mut().zip(row) {
                *score = flag(Some(p.id) == line.speaker);
            }
        }
    }
}

/// How often a line keeps the last speaker, returns to the speaker before that, or brings in anyone
/// else. The first five rows continue a paragraph and the rest open one, each by how much narration
/// stands before the line.
const TURNS: [[f32; 3]; 10] = [
    [0.211, 0.526, 0.263],
    [0.861, 0.056, 0.083],
    [0.786, 0.085, 0.128],
    [0.703, 0.135, 0.162],
    [0.385, 0.231, 0.385],
    [0.004, 0.787, 0.209],
    [0.111, 0.603, 0.286],
    [0.286, 0.420, 0.294],
    [0.373, 0.283, 0.344],
    [0.286, 0.192, 0.522],
];
/// Speakers followed at each line.
const FOLLOWED: usize = 7;
/// How far the first scores are trusted against the habits of turn-taking.
const TRUST: f32 = 0.8;

/// The chance of each possible speaker when whole conversations are followed turn by turn: every
/// sequence of speakers is weighed at once, so a tagged line settles turns far before and after it.
fn follow(possible: &[Vec<Possible>], standing: &[Standing], scores: &[Vec<f32>]) -> Vec<Vec<f32>> {
    struct Line {
        /// Positions in the line's own list, and one more place for anyone not on it.
        at: Vec<usize>,
        who: Vec<Option<Identity>>,
        weight: Vec<f32>,
        habits: [f32; 3],
    }
    let lines: Vec<Line> = possible
        .iter()
        .zip(scores)
        .zip(standing)
        .map(|((row, scores), standing)| {
            let mut at: Vec<usize> = (0..row.len()).collect();
            at.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
            at.truncate(FOLLOWED);
            let unlisted = if standing.tagged {
                0.001
            } else {
                (1.0 - scores.iter().sum::<f32>()).max(0.02)
            };
            let [same, back, other] = TURNS[standing.break_before];
            Line {
                who: at.iter().map(|&k| Some(row[k].id)).chain([None]).collect(),
                weight: at
                    .iter()
                    .map(|&k| scores[k])
                    .chain([unlisted])
                    .map(|p| p.max(0.0001).powf(TRUST))
                    .collect(),
                habits: [same, back, other / at.len().saturating_sub(1).max(1) as f32],
                at,
            }
        })
        .collect();
    let same = |a: Option<Identity>, b: Option<Identity>| a.is_some() && a == b;
    let nobody = [None];
    let before = |i: usize| i.checked_sub(2).map_or(&nobody[..], |j| &lines[j].who[..]);
    let habit = |i: usize, older: Option<Identity>, last: Option<Identity>, next: usize| {
        let who = lines[i].who[next];
        lines[i].habits[if same(last, who) {
            0
        } else if same(older, who) {
            1
        } else {
            2
        }]
    };
    let rescale = |values: &mut [f32]| {
        let sum = values.iter().sum::<f32>();
        if sum > 0.0 {
            values.iter_mut().for_each(|v| *v /= sum);
        }
    };
    // Each table holds a chance for every pair of last and present speaker, row by row.
    let mut ahead: Vec<Vec<f32>> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let mut table = if i == 0 {
            line.weight.clone()
        } else {
            let last = &lines[i - 1].who;
            let older = before(i);
            let mut table = Vec::with_capacity(last.len() * line.who.len());
            for (l, &spoke) in last.iter().enumerate() {
                for (t, weight) in line.weight.iter().enumerate() {
                    let reached: f32 = older
                        .iter()
                        .enumerate()
                        .map(|(h, &older)| {
                            ahead[i - 1][h * last.len() + l] * habit(i, older, spoke, t)
                        })
                        .sum();
                    table.push(reached * weight);
                }
            }
            table
        };
        rescale(&mut table);
        ahead.push(table);
    }
    let mut chances: Vec<Vec<f32>> = scores.iter().map(|s| vec![0.0; s.len()]).collect();
    let mut behind = ahead.last().map_or_else(Vec::new, |t| vec![1.0; t.len()]);
    for (i, line) in lines.iter().enumerate().rev() {
        let width = line.who.len();
        let mut sums = vec![0.0f32; width];
        for (at, (a, b)) in ahead[i].iter().zip(&behind).enumerate() {
            sums[at % width] += a * b;
        }
        rescale(&mut sums);
        for (&at, &chance) in line.at.iter().zip(&sums) {
            chances[i][at] = chance;
        }
        if i == 0 {
            break;
        }
        let last = &lines[i - 1].who;
        let mut table = Vec::with_capacity(before(i).len() * last.len());
        for &older in before(i) {
            for (l, &spoke) in last.iter().enumerate() {
                table.push(
                    (0..width)
                        .map(|t| habit(i, older, spoke, t) * behind[l * width + t] * line.weight[t])
                        .sum(),
                );
            }
        }
        rescale(&mut table);
        behind = table;
    }
    chances
}

/// What the scores of the neighbouring lines say about each possible speaker of line `i`.
fn nearby(
    possible: &[Vec<Possible>],
    standing: &[Standing],
    scores: &[Vec<f32>],
    followed: &[f32],
    i: usize,
) -> Vec<[f32; NEARBY]> {
    const SPAN: usize = 2 * REACH;
    let distance = |slot: usize| {
        if slot < REACH {
            REACH - slot
        } else {
            slot + 1 - REACH
        }
    };
    let lines: [Option<usize>; SPAN] = std::array::from_fn(|slot| {
        let at = if slot < REACH {
            i.checked_sub(distance(slot))
        } else {
            Some(i + distance(slot))
        };
        at.filter(|&j| j < possible.len())
    });
    let mut followed_order = followed.to_vec();
    followed_order.sort_unstable_by(|a, b| b.total_cmp(a));
    let leader = followed_order.first().copied().unwrap_or(0.0);
    let runner = followed_order.get(1).copied().unwrap_or(0.0);
    let top: [f32; SPAN] =
        lines.map(|j| j.map_or(0.0, |j| scores[j].iter().copied().fold(0.0, f32::max)));
    let same: [bool; SPAN] =
        lines.map(|j| j.is_some_and(|j| standing[j].exchange == standing[i].exchange));
    let tagged = |slot: usize| flag(lines[slot].is_some_and(|j| standing[j].tagged));
    let own = &scores[i];
    let mut ordered = own.clone();
    ordered.sort_unstable_by(|a, b| b.total_cmp(a));
    let first = ordered.first().copied().unwrap_or(0.0);
    let second = ordered.get(1).copied().unwrap_or(0.0);
    possible[i]
        .iter()
        .zip(own.iter().zip(followed))
        .map(|(p, (&score, &follow))| {
            let there: [f32; SPAN] = lines.map(|j| match j {
                Some(j) if !possible[j].is_empty() => possible[j]
                    .iter()
                    .position(|other| other.id == p.id)
                    .map_or(0.0, |at| scores[j][at]),
                _ => -1.0,
            });
            let sum = |slots: std::ops::Range<usize>, weigh: &dyn Fn(usize) -> f32| {
                slots
                    .filter(|&slot| same[slot])
                    .map(|slot| there[slot].max(0.0) * weigh(slot))
                    .sum::<f32>()
            };
            let turn = |odd: usize| {
                sum(0..SPAN, &|slot| {
                    if distance(slot) % 2 == odd {
                        1.0 / count(distance(slot))
                    } else {
                        0.0
                    }
                })
            };
            let rival = |slot: usize| top[slot] - there[slot].max(0.0);
            let mut out = [0.0; NEARBY];
            out[..SPAN].copy_from_slice(&there);
            out[SPAN..].copy_from_slice(&[
                score,
                score - if score == first { second } else { first },
                first,
                second,
                turn(0),
                turn(1),
                sum(0..REACH, &|_| 1.0),
                sum(REACH..SPAN, &|_| 1.0),
                rival(REACH - 1),
                rival(REACH),
                rival(REACH - 2),
                rival(REACH + 1),
                tagged(REACH - 1),
                tagged(REACH),
                tagged(REACH - 2),
                tagged(REACH + 1),
                flag(same[REACH - 1]),
                flag(same[REACH]),
                follow,
                follow - if follow == leader { runner } else { leader },
                leader,
            ]);
            out
        })
        .collect()
}

/// The weighed speakers of a text, kept until it is known whom each line is spoken to.
pub(in crate::heuristic) struct Reading {
    /// The line of each span, in the order of `possible`.
    at: BTreeMap<[usize; 2], usize>,
    names: Vec<String>,
    possible: Vec<Vec<Possible>>,
    pub(super) standing: Vec<Standing>,
    /// Lines whose tag leaves the speaker open, as in “said someone”.
    unnamed: Vec<bool>,
    first: Vec<Vec<f32>>,
    followed: Vec<Vec<f32>>,
    /// The chances of the second look.
    pub(super) second: Vec<Vec<f32>>,
    diction: Diction,
}

impl Reading {
    pub(super) fn new(
        text: &str,
        lines: &[DialogueLine],
        turns: &[Turn],
        cast: &Cast<'_>,
        threads: usize,
    ) -> Result<Self> {
        let (possible, standing) = evidence(text, lines, turns, cast, threads)?;
        let mut first = scored(&possible, threads, &forest::SPEAKERS_FIRST, |i, out| {
            out.extend(possible[i].iter().map(|p| {
                let mut all = [0.0; LOCAL + AROUND];
                all[..LOCAL].copy_from_slice(&p.local);
                all[LOCAL..].copy_from_slice(&p.around);
                all
            }));
        })?;
        settle(&possible, &standing, &mut first);
        let followed = follow(&possible, &standing, &first);
        let diction = Diction::new(lines.iter().map(|line| {
            line.spoken_spans
                .iter()
                .map(|&[start, end]| &text[start..end])
                .collect()
        }));
        let mut reading = Self {
            at: lines.iter().enumerate().map(|(i, l)| (l.span, i)).collect(),
            names: (0..cast.people.profiles.len())
                .map(|id| cast.people.id(id).to_string())
                .collect(),
            possible,
            standing,
            unnamed: turns
                .iter()
                .map(|turn| turn.report.is_some_and(|report| report.names_no_one()))
                .collect(),
            first,
            followed,
            second: Vec::new(),
            diction,
        };
        reading.second = reading.chances(None, threads)?;
        Ok(reading)
    }

    /// Everyone who may say each line, with their evidence.
    pub(super) fn possible(&self) -> impl Iterator<Item = Vec<(&str, &[f32; LOCAL])>> {
        self.possible.iter().map(|row| {
            row.iter()
                .map(|p| (self.names[p.id].as_str(), &p.local))
                .collect()
        })
    }

    /// The chance that each possible speaker says each line. `heard` holds the chance that a line is
    /// spoken to someone.
    fn chances(
        &self,
        heard: Option<&[BTreeMap<&str, f32>]>,
        threads: usize,
    ) -> Result<Vec<Vec<f32>>> {
        let Self {
            possible,
            standing,
            first,
            ..
        } = self;
        let forest = match heard {
            None => &forest::SPEAKERS_SECOND,
            Some(_) => &forest::SPEAKERS_THIRD,
        };
        let before = if heard.is_some() { &self.second } else { first };
        let habits = self
            .diction
            .learn(possible.iter().zip(before).map(|(row, chances)| {
                row.iter()
                    .map(|p| p.id)
                    .zip(chances.iter().copied())
                    .collect()
            }));
        let mut second =
            scored(possible, threads, forest, |i, out| {
                if standing[i].tagged {
                    return;
                }
                let near = nearby(possible, standing, first, &self.followed[i], i);
                let beside = BESIDE.map(|step| heard?.get(i.checked_add_signed(step)?));
                let people: Vec<_> = possible[i].iter().map(|p| p.id).collect();
                let diction = habits.weigh(i, &people);
                out.extend(possible[i].iter().zip(near).zip(diction).map(
                    |((p, near), diction)| {
                        let mut all = [0.0; LOCAL + NEARBY + HEARD + DICTION + AROUND];
                        all[..LOCAL].copy_from_slice(&p.local);
                        all[LOCAL..LOCAL + NEARBY].copy_from_slice(&near);
                        all[LOCAL + NEARBY..][..HEARD].copy_from_slice(&beside.map(|line| {
                            line.map_or(-1.0, |line| {
                                line.get(self.names[p.id].as_str()).copied().unwrap_or(0.0)
                            })
                        }));
                        let (habits, around) = all[LOCAL + NEARBY + HEARD..].split_at_mut(DICTION);
                        habits.copy_from_slice(&diction);
                        around.copy_from_slice(&p.around);
                        all
                    },
                ));
            })?;
        for ((second, first), line) in second.iter_mut().zip(first).zip(standing) {
            if line.tagged {
                second.clone_from(first);
            }
        }
        Ok(second)
    }

    /// Name the likeliest speaker of each line that no tag names.
    pub(super) fn name_speakers(&self, lines: &mut [DialogueLine], chances: &[Vec<f32>]) {
        for line in lines {
            let Some(&i) = self.at.get(&line.span) else {
                continue;
            };
            if self.standing[i].tagged {
                line.confidence = Some(TAGGED);
                continue;
            }
            line.possible_speakers.clear();
            if !self.unnamed[i] {
                let named = self.possible[i].iter().map(|p| self.names[p.id].as_str());
                line.possible_speakers = guesses::likeliest(named.zip(chances[i].iter().copied()));
            }
            let best = self.possible[i]
                .iter()
                .zip(&chances[i])
                .max_by(|a, b| a.1.total_cmp(b.1))
                .filter(|&(_, &chance)| chance >= WORTH_NAMING && !self.unnamed[i]);
            line.speaker = best.map(|(p, _)| self.names[p.id].clone());
            line.confidence = best.map(|(_, chance)| guesses::rounded(*chance));
            if line.listener == line.speaker {
                line.listener = None;
            }
        }
    }

    /// Weigh the speakers of untagged lines once more by the wording around each line.
    fn weigh_wording(
        &self,
        text: &str,
        lines: &[DialogueLine],
        marks: &[Mark<'_>],
        mut chances: Vec<Vec<f32>>,
    ) -> Vec<Vec<f32>> {
        let mut spoken: Vec<&[[usize; 2]]> = vec![&[]; self.possible.len()];
        for line in lines {
            if let Some(&i) = self.at.get(&line.span) {
                spoken[i] = &line.spoken_spans;
            }
        }
        let found = {
            let rows: Vec<_> = (0..self.possible.len())
                .map(|i| {
                    let possible = self.possible[i].iter().map(|p| self.names[p.id].as_str());
                    let best = possible.clone().zip(chances[i].iter().copied());
                    patterns::Line {
                        spoken: spoken[i],
                        tagged: self.standing[i].tagged,
                        possible: possible.collect(),
                        said: best
                            .max_by(|a, b| a.1.total_cmp(&b.1))
                            .filter(|&(_, chance)| chance >= WORTH_NAMING && !self.unnamed[i]),
                    }
                })
                .collect();
            patterns::evidence(text, &rows, marks)
        };
        for (i, found) in found.iter().enumerate() {
            if !self.standing[i].tagged {
                patterns::weigh(&mut chances[i], found, patterns::table());
            }
        }
        chances
    }

    /// Weigh the speakers again, knowing whom the lines around each are spoken to: the one spoken to
    /// is likely to answer. `hearers` gives the chance of each possible listener of each line. Returns
    /// the chance of each possible speaker of each line.
    pub(in crate::heuristic) fn reconsider(
        &self,
        text: &str,
        lines: &mut [DialogueLine],
        marks: Option<&[Mark<'_>]>,
        hearers: &[BTreeMap<&str, f32>],
        trace: Option<&mut [super::Rereading]>,
        threads: usize,
    ) -> Result<Vec<BTreeMap<&str, f32>>> {
        let mut heard = vec![BTreeMap::new(); self.possible.len()];
        for (line, hearers) in lines.iter().zip(hearers) {
            if let Some(&i) = self.at.get(&line.span) {
                heard[i].clone_from(hearers);
            }
        }
        let chances = self.chances(Some(&heard), threads)?;
        let chances = match marks {
            Some(marks) => self.weigh_wording(text, lines, marks, chances),
            None => chances,
        };
        for (line, chances) in trace.into_iter().flatten().zip(&chances) {
            for (possible, &chance) in line.possible.iter_mut().zip(chances) {
                possible.2 = chance;
            }
        }
        self.name_speakers(lines, &chances);
        let said = |line: &DialogueLine| {
            let Some(&i) = self.at.get(&line.span) else {
                return BTreeMap::new();
            };
            let names = self.possible[i].iter().map(|p| self.names[p.id].as_str());
            names.zip(chances[i].iter().copied()).collect()
        };
        Ok(lines.iter().map(said).collect())
    }
}

/// Score the rows that `evidence` gives for each line.
fn scored<const N: usize>(
    possible: &[Vec<Possible>],
    threads: usize,
    forest: &forest::Forest,
    evidence: impl Fn(usize, &mut Vec<[f32; N]>) + Sync,
) -> Result<Vec<Vec<f32>>> {
    let parts = crate::parallel::ranges(possible.len(), threads, |range| {
        let mut rows = Vec::new();
        let mut ends = Vec::with_capacity(range.len());
        for i in range {
            evidence(i, &mut rows);
            ends.push(rows.len());
        }
        let mut scores = forest.scores(&rows);
        let mut start = 0;
        Ok(ends
            .into_iter()
            .map(|end| {
                let row = &mut scores[std::mem::replace(&mut start, end)..end];
                forest::choose(row);
                row.to_vec()
            })
            .collect::<Vec<_>>())
    })?;
    Ok(parts.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unnamed_speaker_shows_a_sex_only_when_the_tag_is_about_them() {
        let sex = |tag: &str| {
            let text = format!("“Come in,”{tag}");
            let end = text.len() - tag.len();
            tag_gender(
                &text,
                &[[0, end]],
                crate::heuristic::pack::ENGLISH.speech_verbs,
            )
        };
        assert_eq!(
            sex(" said the little old lady, smiling."),
            Some(Gender::Feminine)
        );
        assert_eq!(sex(" the old man replied."), Some(Gender::Masculine));
        assert_eq!(sex(" returned her father."), Some(Gender::Masculine));
        for tag in [
            " said the voice of the lady.",
            " said the lady's maid.",
            " said Nora to the old man.",
            " The old man looked up.",
            "",
        ] {
            assert_eq!(sex(tag), None, "{tag}");
        }
    }
}
