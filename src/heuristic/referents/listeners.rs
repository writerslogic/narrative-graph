//! Whom each line of dialogue is spoken to, weighed over the people around it.

use super::{capped, flag, log, People};
use crate::heuristic::dialogue::quotes::is_speech_mark;
use crate::heuristic::dialogue::resolver::SECOND_PERSON;
use crate::heuristic::forest::{choose, LISTENERS, LISTENERS_SECOND};
use crate::heuristic::pack::{among, lists};
use crate::types::{DialogueLine, Gender};
use crate::Result;
use std::collections::{BTreeMap, BTreeSet};

/// Evidence for one possible listener of one line.
pub(in crate::heuristic) const EVIDENCE: usize = 56;
/// Evidence an earlier look adds.
pub(in crate::heuristic) const EARLIER: usize = SAID.len() + HEARD.len();
/// The lines whose likely speakers and likely listeners count, by their distance.
const SAID: [isize; 5] = [0, -1, 1, -2, 2];
const HEARD: [isize; 4] = [-1, 1, -2, 2];
/// How far to look for people on each side, in lines and in bytes, and how many to weigh.
const LINES: usize = 6;
const REACH: usize = 2_500;
const AFTER: usize = 300;
const WEIGHED: usize = 12;

/// Words that speak to several people at once.
const GROUP: &[&str; 15] = &[
    "all",
    "both",
    "boys",
    "children",
    "everybody",
    "everyone",
    "fellows",
    "folks",
    "friends",
    "gentlemen",
    "girls",
    "ladies",
    "lads",
    "men",
    "yourselves",
];
/// Words for the person spoken to, by gender.
const TO_MEN: &[&str; 11] = &[
    "boy", "father", "lad", "lord", "man", "master", "mister", "papa", "sir", "sire", "uncle",
];
const TO_WOMEN: &[&str; 10] = &[
    "aunt", "girl", "lady", "lass", "ma'am", "madam", "madame", "mamma", "miss", "mother",
];
/// Words before a name that make it the one spoken to: “she said to Nora”, “he asked Nora”.
pub(super) const TOWARD: &[&str] = &[
    "addressed",
    "addressing",
    "answered",
    "asked",
    "asking",
    "at",
    "begged",
    "facing",
    "on",
    "to",
    "told",
    "toward",
    "towards",
    "upon",
    "with",
];
/// Words that may stand before a name one calls out.
const CALLING: &[&str; 18] = &[
    "ah", "and", "but", "dear", "dearest", "good", "hello", "hullo", "my", "no", "now", "o", "oh",
    "poor", "then", "well", "why", "yes",
];
const FIRST_PERSON: &[&str; 6] = &["i", "me", "my", "we", "us", "our"];

pub(in crate::heuristic) struct Hearer {
    /// The canonical ID.
    pub who: String,
    pub evidence: [f32; EVIDENCE + EARLIER],
    pub chance: f32,
}

/// What an earlier look found: how likely each person is to say each line, and to be spoken to in it.
pub(in crate::heuristic) struct Earlier<'a> {
    pub said: Vec<BTreeMap<&'a str, f32>>,
    pub heard: Vec<BTreeMap<&'a str, f32>>,
}

impl Earlier<'_> {
    fn evidence(&self, line: usize, who: &str) -> [f32; EARLIER] {
        let chance = |looked: &[BTreeMap<&str, f32>], step: isize| {
            line.checked_add_signed(step)
                .and_then(|line| looked.get(line))
                .map_or(-1.0, |line| line.get(who).copied().unwrap_or(0.0))
        };
        let mut found = [0.0; EARLIER];
        let (said, heard) = found.split_at_mut(SAID.len());
        said.copy_from_slice(&SAID.map(|step| chance(&self.said, step)));
        heard.copy_from_slice(&HEARD.map(|step| chance(&self.heard, step)));
        found
    }
}

/// What the line says, for telling to whom.
struct Wording {
    second: bool,
    plural: bool,
    group: bool,
    question: bool,
    length: usize,
    gender: Option<Gender>,
}

fn wording(text: &str, line: &DialogueLine) -> Wording {
    let mut found = Wording {
        second: false,
        plural: false,
        group: false,
        question: false,
        length: 0,
        gender: None,
    };
    for &[a, b] in &line.spoken_spans {
        let quote = &text[a..b];
        found.length += quote.len();
        found.question |= quote.contains('?');
        for word in quote.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’') {
            found.second |= lists(SECOND_PERSON, word);
            found.plural |= among(&["we", "us", "our"], word);
            found.group |= among(GROUP, word);
            if found.gender.is_none() {
                // “My lord”, “, sir,” and “Father!” call someone; “the lady” does not.
                let end = word.as_ptr() as usize - quote.as_ptr() as usize + word.len();
                let called = quote[end..].starts_with([',', '!', '?', '.', ';', '—'])
                    || quote[end..].starts_with(is_speech_mark);
                let before = quote[..end - word.len()].trim_end();
                let opens = before.is_empty()
                    || before.ends_with(|c: char| !c.is_alphabetic())
                    || before
                        .rsplit(|c: char| !c.is_alphabetic())
                        .next()
                        .is_some_and(|w| among(CALLING, w));
                if called && opens {
                    found.gender = if among(TO_MEN, word) {
                        Some(Gender::Masculine)
                    } else if among(TO_WOMEN, word) {
                        Some(Gender::Feminine)
                    } else {
                        None
                    };
                }
            }
        }
    }
    found
}

/// How a name in speech is called out: alone, after a pause at the end, at the start, between
/// pauses, or otherwise set off. Zero when it is only talked about.
fn calling(text: &str, [from, to]: [usize; 2], [start, end]: [usize; 2]) -> f32 {
    let pause = |c: char| matches!(c, ',' | '!' | '?' | '.' | ';' | '—' | '-') || is_speech_mark(c);
    let after = text[end..to].trim_end();
    let before = text[from..start].trim_end();
    if !after.is_empty() && !after.starts_with(pause) {
        return 0.0;
    }
    let first = !before.contains(char::is_alphabetic);
    let last = !after.contains(char::is_alphabetic);
    let word = before.rsplit(|c: char| !c.is_alphabetic()).next();
    if first && last {
        1.0
    } else if last && before.ends_with([',', '—']) {
        2.0
    } else if first && after.starts_with([',', '!']) {
        3.0
    } else if before.ends_with([',', '—']) && after.starts_with([',', '—']) {
        4.0
    } else if before.ends_with(pause) {
        5.0
    } else if word.is_some_and(|word| among(CALLING, word)) {
        6.0
    } else {
        0.0
    }
}

#[derive(Default)]
struct Around {
    last: Option<usize>,
    recent: usize,
    same_paragraph: bool,
    next: Option<usize>,
    quoted: bool,
    called: f32,
    toward: bool,
}

impl People<'_> {
    /// Weigh everyone each line may be spoken to. `addressed` holds the lines whose listener the
    /// text states, and `earlier` what is known from weighing the lines before.
    pub fn listeners(
        &self,
        text: &str,
        lines: &[DialogueLine],
        addressed: &BTreeSet<[usize; 2]>,
        earlier: Option<&Earlier<'_>>,
        threads: usize,
    ) -> Result<Vec<Vec<Hearer>>> {
        let parties = self.parties(lines);
        let forest = match earlier {
            None => &LISTENERS,
            Some(_) => &LISTENERS_SECOND,
        };
        let parts = crate::parallel::ranges(lines.len(), threads, |range| {
            let mut found: Vec<Vec<Hearer>> = range
                .map(|i| {
                    let stated = addressed.contains(&lines[i].span);
                    let mut found = self.hearers(text, lines, &parties, i, stated);
                    if let Some(earlier) = earlier {
                        for hearer in &mut found {
                            hearer.evidence[EVIDENCE..]
                                .copy_from_slice(&earlier.evidence(i, &hearer.who));
                        }
                    }
                    found
                })
                .collect();
            let rows: Vec<_> = found.iter().flatten().map(|p| p.evidence).collect();
            let mut scores = &mut forest.scores(&rows)[..];
            for line in &mut found {
                let (own, rest) = scores.split_at_mut(line.len());
                choose(own);
                for (hearer, &mut chance) in line.iter_mut().zip(own) {
                    hearer.chance = chance;
                }
                scores = rest;
            }
            Ok(found)
        })?;
        Ok(parts.into_iter().flatten().collect())
    }

    fn paragraph_at(&self, at: usize) -> usize {
        let sentences = &self.setting.document.sentences;
        let i = sentences.partition_point(|s| s.start <= at);
        self.paragraphs[i.saturating_sub(1)]
    }

    fn hearers(
        &self,
        text: &str,
        lines: &[DialogueLine],
        parties: &[[Option<usize>; 2]],
        i: usize,
        stated: bool,
    ) -> Vec<Hearer> {
        let line = &lines[i];
        let [start, end] = line.span;
        let [speaker, listener] = parties[i];
        let paragraph = self.paragraph_at(start);
        let sure = |j: usize| lines[j].confidence.unwrap_or(0.5);
        let narrator = self.known.get("narrator").copied();

        let mut around = BTreeMap::<usize, Around>::new();
        let mut order = Vec::new();
        let from = self
            .occurrences
            .partition_point(|o| o.start + REACH < start);
        let to = self
            .occurrences
            .partition_point(|o| o.start < end.saturating_add(AFTER));
        let mut someone_called = None;
        let mut someone_toward = None;
        for (at, o) in self.occurrences[from..to].iter().enumerate() {
            let described = self.people[o.who].described;
            let inside = line
                .spoken_spans
                .iter()
                .copied()
                .find(|&[a, b]| a <= o.start && o.end <= b);
            let near = !o.quoted && self.paragraphs[o.sentence] == paragraph;
            let toward = near && o.toward;
            let called = inside.map_or(0.0, |span| calling(text, span, [o.start, o.end]));
            if described {
                continue;
            }
            let seen = around.entry(o.who).or_default();
            seen.quoted |= inside.is_some();
            if called > 0.0 && (seen.called == 0.0 || called < seen.called) {
                seen.called = called;
            }
            seen.toward |= toward;
            if called > 0.0 && Some(o.who) != speaker {
                someone_called = Some(o.who);
            }
            if toward && Some(o.who) != speaker {
                someone_toward = Some(o.who);
            }
            if o.end <= start {
                seen.last = Some(from + at);
                seen.recent += usize::from(start - o.start <= 1_000);
                seen.same_paragraph |= self.paragraphs[o.sentence] == paragraph;
            } else if inside.is_none() && o.start >= end {
                seen.next.get_or_insert(o.start - end);
            }
        }
        // Those who speak near the line come first, then those mentioned last.
        let mut add = |who: usize| {
            if Some(who) != speaker && !order.contains(&who) && order.len() < WEIGHED {
                order.push(who);
            }
        };
        listener.into_iter().for_each(&mut add);
        let reach = |j: usize| lines[j].span[0].abs_diff(start) <= REACH;
        for step in 1..=LINES {
            for j in [
                i.checked_sub(step),
                Some(i + step).filter(|&j| j < lines.len()),
            ]
            .into_iter()
            .flatten()
            .filter(|&j| reach(j))
            {
                parties[j][0].into_iter().for_each(&mut add);
            }
        }
        let mut mentioned: Vec<(usize, usize)> = around
            .iter()
            .map(|(&who, seen)| {
                let distance = seen
                    .last
                    .map(|o| start - self.occurrences[o].end)
                    .or(seen.next)
                    .unwrap_or(0);
                (distance, who)
            })
            .collect();
        mentioned.sort_unstable();
        for &(_, who) in &mentioned {
            add(who);
        }
        narrator.into_iter().for_each(&mut add);

        let words = wording(text, line);
        let gap = |j: Option<usize>| {
            j.filter(|&j| j < lines.len()).map(|j| {
                let [a, b] = [lines[j].span, line.span];
                let between = if j < i {
                    b[0].saturating_sub(a[1])
                } else {
                    a[0].saturating_sub(b[1])
                };
                (
                    log(between),
                    self.paragraph_at(lines[j].span[0]) == paragraph,
                )
            })
        };
        let [before, after] = [gap(i.checked_sub(1)), gap(Some(i + 1))];
        let near = i.saturating_sub(LINES)..(i + LINES + 1).min(lines.len());
        let others: BTreeSet<usize> = near
            .clone()
            .filter(|&j| reach(j) && sure(j) >= 0.5)
            .filter_map(|j| parties[j][0])
            .filter(|&who| Some(who) != speaker)
            .collect();
        let role = |j: Option<usize>, who: usize| {
            let Some(j) = j.filter(|&j| j < lines.len() && reach(j)) else {
                return 0.0;
            };
            match parties[j][0] {
                Some(other) if other == who => sure(j),
                Some(_) => -sure(j),
                None => 0.0,
            }
        };
        let narration_from = start.saturating_sub(600);
        let first_person = self.setting.document.sentences[..]
            [self.sentences_between(narration_from, end.saturating_add(AFTER))]
        .iter()
        .flat_map(|s| {
            s.text
                .split(|c: char| !c.is_alphabetic())
                .filter(|word| among(FIRST_PERSON, word))
                .filter(|word| {
                    !s.quotes
                        .inside(word.as_ptr() as usize - s.text.as_ptr() as usize)
                })
        })
        .count();
        let total = self.occurrences.len().max(1);

        order
            .iter()
            .enumerate()
            .map(|(rank, &who)| {
                let person = &self.people[who];
                let none = Around::default();
                let seen = around.get(&who).unwrap_or(&none);
                let last = seen.last.map(|o| &self.occurrences[o]);
                let spoke = |js: &mut dyn Iterator<Item = usize>| {
                    js.take(LINES)
                        .filter(|&j| reach(j))
                        .enumerate()
                        .find(|&(_, j)| parties[j][0] == Some(who))
                        .map_or([LINES as f32 + 1.0, 14.0, 0.0], |(steps, j)| {
                            [steps as f32, log(lines[j].span[0].abs_diff(start)), sure(j)]
                        })
                };
                let earlier = spoke(&mut (0..i).rev());
                let later = spoke(&mut (i + 1..lines.len()));
                let heard = |j: Option<usize>| {
                    let Some(j) = j.filter(|&j| j < lines.len() && reach(j)) else {
                        return 0.0;
                    };
                    let same = flag(parties[j][0] == speaker && speaker.is_some());
                    match parties[j][1] {
                        Some(to) if to == who => 1.0 + same,
                        Some(_) => -1.0 - same,
                        None => 0.0,
                    }
                };
                let called = match someone_called {
                    _ if seen.called > 0.0 => seen.called,
                    Some(_) => -1.0,
                    None => 0.0,
                };
                let toward = match someone_toward {
                    _ if seen.toward => 1.0,
                    Some(_) => -1.0,
                    None => 0.0,
                };
                let mut evidence = [0.0; EVIDENCE + EARLIER];
                evidence[..EVIDENCE].copy_from_slice(&[
                    flag(listener == Some(who)),
                    flag(listener.is_some()),
                    flag(stated) * if listener == Some(who) { 1.0 } else { -1.0 },
                    role(i.checked_sub(1), who),
                    role(i.checked_sub(2), who),
                    role(i.checked_sub(3), who),
                    role(Some(i + 1), who),
                    role(Some(i + 2), who),
                    role(Some(i + 3), who),
                    earlier[0],
                    earlier[1],
                    earlier[2],
                    later[0],
                    later[1],
                    later[2],
                    near.clone()
                        .filter(|&j| reach(j) && parties[j][0] == Some(who))
                        .count() as f32,
                    heard(i.checked_sub(1)),
                    heard(Some(i + 1)),
                    speaker.map_or(0.0, |s| role(i.checked_sub(1), s)),
                    speaker.map_or(0.0, |s| role(Some(i + 1), s)),
                    last.map_or(15.0, |o| log(start - o.end)),
                    rank as f32,
                    mentioned
                        .iter()
                        .position(|&(_, other)| other == who)
                        .map_or(-1.0, |at| at as f32),
                    seen.recent as f32,
                    flag(seen.same_paragraph),
                    last.map_or(-1.0, |o| flag(o.quoted)),
                    last.map_or(-1.0, |o| flag(o.nominal)),
                    last.map_or(-1.0, |o| capped(o.depth, 10)),
                    seen.next.map_or(-1.0, log),
                    flag(seen.quoted),
                    called,
                    toward,
                    match (words.gender, person.named.or(person.shown)) {
                        (Some(a), Some(b)) if a == b => 1.0,
                        (Some(_), Some(_)) => -1.0,
                        _ => 0.0,
                    },
                    flag(words.gender.is_some()),
                    log(person.mentions),
                    person.mentions as f32 / total as f32,
                    flag(narrator == Some(who)),
                    flag(narrator.is_some()),
                    capped(first_person, 10),
                    flag(speaker.is_some() && speaker == narrator),
                    speaker.map_or(0.0, |_| sure(i)),
                    flag(line.tag_span.is_some()),
                    before.map_or(20.0, |(gap, _)| gap),
                    after.map_or(20.0, |(gap, _)| gap),
                    before.map_or(-1.0, |(_, same)| flag(same)),
                    after.map_or(-1.0, |(_, same)| flag(same)),
                    others.len() as f32,
                    flag(others.len() == 1 && others.contains(&who)),
                    flag(words.second),
                    flag(words.plural),
                    flag(words.group),
                    flag(words.question),
                    log(words.length),
                    order.len() as f32,
                    mentioned.len() as f32,
                    match person.shown.or(person.named) {
                        Some(Gender::Masculine) => 1.0,
                        Some(Gender::Feminine) => -1.0,
                        _ => 0.0,
                    },
                ]);
                Hearer {
                    who: person.name.clone(),
                    evidence,
                    chance: 0.0,
                }
            })
            .collect()
    }

    fn sentences_between(&self, from: usize, to: usize) -> std::ops::Range<usize> {
        let sentences = &self.setting.document.sentences;
        let first = sentences
            .partition_point(|s| s.start <= from)
            .saturating_sub(1);
        first..sentences.partition_point(|s| s.start < to).max(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_look_counts_the_lines_around_by_their_distance() {
        let looked = |lines: [(&'static str, f32); 2]| lines.map(|line| BTreeMap::from([line]));
        let earlier = Earlier {
            said: looked([("ann", 0.9), ("ben", 0.8)]).into(),
            heard: looked([("ben", 0.7), ("ann", 0.6)]).into(),
        };
        // The line itself, one before, one after, two before, two after; then the same without itself.
        assert_eq!(
            earlier.evidence(0, "ann"),
            [0.9, -1.0, 0.0, -1.0, -1.0, -1.0, 0.6, -1.0, -1.0]
        );
        assert_eq!(
            earlier.evidence(1, "ben"),
            [0.8, 0.0, -1.0, -1.0, -1.0, 0.7, -1.0, -1.0, -1.0]
        );
    }
}
