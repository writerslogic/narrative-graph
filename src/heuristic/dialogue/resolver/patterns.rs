//! Habits of wording between a line and whoever may say it, learned from labelled fiction.
//!
//! Every short run of words around a line, with the possible speaker marked in it (“X nodded.”
//! before it, “said X” further on), who speaks beside it, whom it calls, and the rare words it
//! shares with a person's other lines each add to or take from that person's chance. What each is
//! worth stands in a small table, one byte for every value of a 16-bit hash.

use crate::text::ceil_char_boundary;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// A person named or meant somewhere in the text.
pub(in crate::heuristic) struct Mark<'a> {
    pub span: [usize; 2],
    pub who: &'a str,
    pub pronoun: bool,
}

/// A line of dialogue and who may say it.
pub(super) struct Line<'a> {
    pub spoken: &'a [[usize; 2]],
    pub tagged: bool,
    pub possible: Vec<&'a str>,
    /// Whoever is thought to say it, and how surely.
    pub said: Option<(&'a str, f32)>,
}

/// Lines this sure show how a person speaks.
const SURE: f32 = 0.9;
/// The words read before a line and after it.
const BEFORE: usize = 70;
const AFTER: usize = 50;
/// The lines beside a line whose speakers count.
const BESIDE: [isize; 4] = [-2, -1, 1, 2];
/// Mentions of one person read on each side.
const MENTIONS: usize = 3;
/// A sentence of narration tells about a person within this many bytes of the name.
const TOLD: usize = 160;
const WHOLE: usize = 9;
/// Rare words and forms of address are looked for in this many lines on each side.
const NEAR: usize = 80;

/// The table: how far to trust the chance so far, what nobody on the list weighs, the size of one
/// step, and the steps.
static TABLE: &[u8] = include_bytes!("../../forest/patterns.bin");
const HEAD: usize = 12;

type Code = u64;

const fn code(word: &str) -> Code {
    let bytes = word.as_bytes();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut i = 0;
    while i < bytes.len() {
        hash = (hash ^ bytes[i] as u64).wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    hash
}

const EDGE: Code = code("^");
const LINE: Code = code("$");
const BREAK: Code = code("¶");
const NONE: Code = code("");
const OTHER: Code = code("O");
const STOPS: [Code; 3] = [code("."), code("!"), code("?")];

fn slot(parts: &[Code]) -> u16 {
    let mut hash = 0x9e37_79b9_7f4a_7c15_u64;
    for part in parts {
        hash = (hash.rotate_left(23) ^ part).wrapping_mul(0xff51_afd7_ed55_8ccd);
        hash ^= hash >> 32;
    }
    (hash >> 48) as u16
}

/// A word of the narration, or a person in it.
#[derive(Clone, Copy)]
struct Token<'a> {
    code: Code,
    who: Option<&'a str>,
}

fn usual(word: &str) -> bool {
    static COMMON: OnceLock<BTreeSet<&str>> = OnceLock::new();
    COMMON
        .get_or_init(|| include_str!("patterns/common.txt").lines().collect())
        .contains(word)
}

/// A common word stands for itself, any other for its shape.
fn word_code(word: &str) -> Code {
    let lower = word.to_lowercase().replace('’', "'");
    if usual(&lower) {
        return code(&lower);
    }
    if word.starts_with(char::is_uppercase) {
        return code("Cap");
    }
    ["ed", "ing", "ly", "s"]
        .into_iter()
        .find(|end| lower.ends_with(end))
        .map_or(code("~"), |end| code(end).rotate_left(1))
}

fn joins(c: char) -> bool {
    matches!(c, '\'' | '’')
}

/// The next word at or after `at`: letters, with an apostrophe between them.
fn next_word(text: &str, at: usize) -> Option<[usize; 2]> {
    let start = at + text[at..].find(char::is_alphabetic)?;
    let mut end = text.len();
    let mut chars = text[start..].char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !(c.is_alphabetic()
            || joins(c) && chars.peek().is_some_and(|&(_, next)| next.is_alphabetic()))
        {
            end = start + i;
            break;
        }
    }
    Some([start, end])
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let [start, end] = next_word(text, at)?;
        at = end;
        Some(&text[start..end])
    })
}

fn is_mark(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | ';' | ':' | ',' | '—' | '…' | '-')
}

/// The narration from `start` to `end` as words, marks, paragraph breaks and people.
fn read<'a>(text: &str, [start, end]: [usize; 2], marks: &[Mark<'a>]) -> Vec<Token<'a>> {
    let mut out = Vec::new();
    let mut people = within(marks, [start, end]).iter().peekable();
    let mut at = start;
    let plain = |code| Token { code, who: None };
    while at < end {
        while people.next_if(|m| m.span[0] < at).is_some() {}
        if let Some(m) = people.next_if(|m| m.span[0] == at) {
            let form = text[m.span[0]..m.span[1]].to_lowercase();
            let form = match (form.as_str(), m.pronoun) {
                ("i" | "my" | "me", _) => "X.I",
                ("his" | "her" | "their", _) => "X.his",
                ("him" | "them", _) => "X.him",
                (_, true) => "X.he",
                _ => "X.N",
            };
            out.push(Token {
                code: code(form),
                who: Some(m.who),
            });
            at = m.span[1].max(at + 1);
            continue;
        }
        let Some(c) = text[at..end].chars().next() else {
            break;
        };
        let rest = &text[at..end];
        if c == '\n' {
            let run = rest
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len());
            if rest[..run].matches('\n').count() > 1 {
                out.push(plain(BREAK));
            }
            at += run.max(1);
        } else if c.is_alphabetic() {
            let [from, to] = next_word(rest, 0).unwrap_or([0, c.len_utf8()]);
            // A name that starts inside the word is read as the person.
            let to = people.peek().map_or(at + to, |m| (at + to).min(m.span[0]));
            out.push(plain(word_code(&text[at + from..to])));
            at = to;
        } else if is_mark(c) {
            let run = rest.find(|c| !is_mark(c)).unwrap_or(rest.len());
            out.push(plain(code(c.encode_utf8(&mut [0; 4]))));
            at += run;
        } else {
            at += c.len_utf8();
        }
    }
    out
}

fn within<'m, 'a>(marks: &'m [Mark<'a>], [start, end]: [usize; 2]) -> &'m [Mark<'a>] {
    let from = marks.partition_point(|m| m.span[0] < start);
    let to = marks.partition_point(|m| m.span[0] < end);
    &marks[from..to.max(from)]
}

/// Cut `tokens` to those next to the line: the last ones before it, or the first ones after it.
fn beside<'t, 'a>(tokens: &'t [Token<'a>], before: bool) -> &'t [Token<'a>] {
    let (most, breaks) = if before { (BEFORE, 2) } else { (AFTER, 1) };
    let mut seen = 0;
    let mut keep = |token: &&Token<'_>| {
        seen += usize::from(token.code == BREAK);
        seen <= breaks
    };
    if before {
        let n = tokens.iter().rev().take(most).take_while(&mut keep).count();
        &tokens[tokens.len() - n..]
    } else {
        let n = tokens.iter().take(most).take_while(&mut keep).count();
        &tokens[..n]
    }
}

/// The runs of words that hold `who` on one side of the line.
fn runs(tokens: &[Token<'_>], before: bool, side: Code, who: &str, out: &mut Vec<u16>) {
    let named: Vec<usize> = (0..tokens.len())
        .filter(|&i| tokens[i].who.is_some())
        .collect();
    let [Some(&first), Some(&last)] = [named.first(), named.last()] else {
        return;
    };
    let mine: Vec<usize> = named
        .iter()
        .copied()
        .filter(|&i| tokens[i].who == Some(who))
        .collect();
    if mine.is_empty() {
        out.push(slot(&[side, code("absent")]));
        return;
    }
    let alone = mine.len() == named.len();
    let ends = if before { [EDGE, LINE] } else { [LINE, EDGE] };
    let seen: Vec<Code> = std::iter::once(ends[0])
        .chain(tokens.iter().map(|token| match token.who {
            Some(other) if other != who => OTHER,
            _ => token.code,
        }))
        .chain([ends[1]])
        .collect();
    let near = if before {
        &mine[mine.len().saturating_sub(MENTIONS)..]
    } else {
        &mine[..mine.len().min(MENTIONS)]
    };
    for &i in near {
        let at = i + 1;
        let between = if before { &seen[at..] } else { &seen[..at] };
        let breaks = between.iter().filter(|&&c| c == BREAK).count();
        let stops = between.iter().filter(|c| STOPS.contains(c)).count().min(3) as Code;
        let opens = seen[..at]
            .iter()
            .rev()
            .position(|&c| STOPS.contains(&c) || [BREAK, EDGE, LINE].contains(&c))
            .unwrap_or(3)
            .min(3) as Code;
        let order = match () {
            () if alone => 0,
            () if i == first => 1,
            () if i == last => 2,
            () => 3,
        };
        let ahead = |n: usize| seen.get(at + n).copied().unwrap_or(NONE);
        let back = |n: usize| at.checked_sub(n).map_or(NONE, |at| seen[at]);
        let side = side.wrapping_add(breaks as Code + 1);
        let x = seen[at];
        out.extend([
            slot(&[side, 1, order]),
            slot(&[side, 2, x, order, stops]),
            slot(&[side, 3, opens, stops, order]),
            slot(&[side, 4, x, ahead(1)]),
            slot(&[side, 5, x, ahead(1), ahead(2)]),
            slot(&[side, 6, x, ahead(1), ahead(2), ahead(3)]),
            slot(&[side, 7, back(1), x]),
            slot(&[side, 8, back(2), back(1), x]),
            slot(&[side, 9, back(1), x, ahead(1)]),
            slot(&[side, 10, stops, x, ahead(1)]),
        ]);
        let whole = if before {
            &seen[at..]
        } else {
            &seen[..(at + 4).min(seen.len())]
        };
        if whole.len() <= WHOLE {
            let mut parts = vec![side, 11];
            parts.extend(whole);
            out.push(slot(&parts));
        }
    }
}

/// What a line calls whoever hears it, as in “my dear fellow” and “Mr. Hale”.
fn forms_of_address(quote: &str) -> BTreeSet<String> {
    const LEADS: &[&str] = &[
        "my", "old", "dear", "good", "poor", "little", "young", "mr", "mrs", "miss", "dr", "sir",
        "uncle", "aunt", "captain", "colonel", "mister",
    ];
    const KIN: &[&str] = &[
        "sir",
        "madam",
        "ma'am",
        "miss",
        "mister",
        "father",
        "mother",
        "papa",
        "mamma",
        "mama",
        "dad",
        "daddy",
        "mum",
        "mummy",
        "mom",
        "pa",
        "ma",
        "uncle",
        "aunt",
        "auntie",
        "aunty",
        "grandfather",
        "grandmother",
        "grandpa",
        "grandma",
        "granny",
        "brother",
        "sister",
        "son",
        "daughter",
        "child",
        "boy",
        "girl",
        "lad",
        "lass",
        "dear",
        "dearest",
        "darling",
        "sweetheart",
        "honey",
        "love",
        "friend",
        "fellow",
        "chap",
        "man",
        "captain",
        "colonel",
        "major",
        "general",
        "doctor",
        "doc",
        "professor",
        "judge",
        "squire",
        "master",
        "mistress",
        "lord",
        "lady",
        "highness",
        "majesty",
        "boss",
        "comrade",
        "parson",
        "sergeant",
        "lieutenant",
        "inspector",
    ];
    let mut found = BTreeSet::new();
    let mut start = 0;
    let ends = quote
        .match_indices(|c: char| is_mark(c))
        .chain([(quote.len(), "")]);
    for (end, mark) in ends {
        let piece = quote[start.min(end)..end].trim();
        let titled = mark == "."
            && words(piece)
                .last()
                .is_some_and(|w| ["Mr", "Mrs", "Dr"].contains(&w));
        if titled {
            continue;
        }
        let opens = quote[..start.min(end)].trim().is_empty();
        start = end + mark.len();
        let piece: Vec<&str> = words(piece).collect();
        if piece.is_empty() || piece.len() > 5 {
            continue;
        }
        let small: Vec<String> = piece
            .iter()
            .map(|w| w.to_lowercase().replace('’', "'"))
            .collect();
        let leads = small[..small.len() - 1]
            .iter()
            .take(3)
            .take_while(|w| LEADS.contains(&w.as_str()))
            .count();
        let capital = |word: &str| word.starts_with(char::is_uppercase);
        let called = match &piece[leads..] {
            [name] | [name, _] if KIN.contains(&small[leads].as_str()) => {
                piece.len() == leads + 1 || capital(name) || capital(piece[leads + 1])
            }
            [name] => capital(name) && !(opens && leads == 0),
            [name, last] => capital(name) && capital(last) && !(opens && leads == 0),
            _ => false,
        };
        if called {
            found.insert(small.join(" "));
        }
    }
    found
}

fn rare_words(text: &str) -> BTreeSet<String> {
    words(text)
        .map(|w| w.to_lowercase().replace('’', "'"))
        .filter(|w| w.len() >= 4 && !usual(w))
        .collect()
}

/// What each line shows about everyone who may say it, as places in the table.
pub(super) fn evidence(text: &str, lines: &[Line<'_>], marks: &[Mark<'_>]) -> Vec<Vec<Vec<u16>>> {
    let mut quotes: Vec<[usize; 2]> = lines.iter().flat_map(|l| l.spoken).copied().collect();
    quotes.sort_unstable();
    let ends = |i: usize| {
        let from = i.checked_sub(1).map_or(0, |i| quotes[i][1]);
        let to = quotes.get(i).map_or(text.len(), |q| q[0]);
        [from, to.max(from)]
    };
    let at = |span: &[usize; 2]| quotes.partition_point(|q| q < span);
    let trimmed = |[start, end]: [usize; 2]| {
        text[start..end].trim_matches(|c: char| c.is_whitespace() || "“”\"‘’'_".contains(c))
    };
    let spoken: Vec<String> = lines
        .iter()
        .map(|l| {
            let parts: Vec<&str> = l.spoken.iter().map(|&s| trimmed(s)).collect();
            parts.join(" ")
        })
        .collect();
    let calls: Vec<BTreeSet<String>> = spoken.iter().map(|q| forms_of_address(q)).collect();
    let rare: Vec<BTreeSet<String>> = spoken.iter().map(|q| rare_words(q)).collect();
    let holding = |sets: &[BTreeSet<String>]| {
        let mut held: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (k, set) in sets.iter().enumerate() {
            for word in set {
                held.entry(word.clone()).or_default().push(k);
            }
        }
        held
    };
    let (says, addresses) = (holding(&rare), holding(&calls));
    // Lines near line `i` that hold one of its words.
    let alike = |set: &BTreeSet<String>, held: &BTreeMap<String, Vec<usize>>, i: usize| {
        let near = i.saturating_sub(NEAR)..=i + NEAR;
        let lines = set.iter().filter_map(|word| held.get(word)).flatten();
        let lines = lines.copied().filter(|k| *k != i && near.contains(k));
        lines.collect::<BTreeSet<usize>>()
    };
    let mut told: BTreeMap<String, Vec<(usize, &str)>> = BTreeMap::new();
    for i in 0..=quotes.len() {
        let [from, to] = ends(i);
        for m in within(marks, [from, to]) {
            let start = ceil_char_boundary(text, m.span[0].saturating_sub(TOLD).max(from));
            let end = ceil_char_boundary(text, (m.span[1] + TOLD).min(to.max(m.span[1])));
            let stops = |c: char| matches!(c, '.' | '!' | '?' | '\n');
            let left = text[start..m.span[0]].rsplit(stops).next().unwrap_or("");
            let right = text[m.span[1]..end].split(stops).next().unwrap_or("");
            for word in rare_words(left).into_iter().chain(rare_words(right)) {
                told.entry(word).or_default().push((i, m.who));
            }
        }
    }
    let sure = |k: usize| lines[k].said.filter(|s| s.1 >= SURE).map(|s| s.0);
    (0..lines.len())
        .map(|i| {
            let line = &lines[i];
            let (Some(first), Some(last)) = (line.spoken.first(), line.spoken.last()) else {
                return vec![Vec::new(); line.possible.len()];
            };
            if line.tagged {
                return vec![Vec::new(); line.possible.len()];
            }
            let near = |step: isize| i.checked_add_signed(step).and_then(|j| lines.get(j));
            let (head, tail) = (at(first), at(last) + 1);
            let before = read(text, ends(head), marks);
            let after = read(text, ends(tail), marks);
            let amid = match line.spoken.len() {
                1 => Vec::new(),
                _ => read(text, ends(head + 1), marks),
            };
            let opening = words(&spoken[i]).next().map_or(NONE, word_code);
            let prior = head.checked_sub(1).map_or(NONE, |q| {
                match trimmed(quotes[q]).chars().next_back() {
                    Some(c @ ('?' | '!' | '—' | '-' | '…')) => code(c.encode_utf8(&mut [0; 4])),
                    _ => code("."),
                }
            });
            let asked = if prior == code("?") { prior } else { NONE };
            let near_told = head.saturating_sub(NEAR)..=head + NEAR;
            let told_here: BTreeSet<(&str, &str)> = rare[i]
                .iter()
                .filter_map(|word| Some((word.as_str(), told.get(word)?)))
                .flat_map(|(word, places)| places.iter().map(move |&(at, who)| (word, at, who)))
                .filter(|(_, at, _)| near_told.contains(at))
                .map(|(word, _, who)| (word, who))
                .collect();
            let said_here = alike(&rare[i], &says, i);
            let shares = |who: &str| {
                let said = said_here.iter().filter(|&&k| sure(k) == Some(who)).count();
                said + 2 * told_here.iter().filter(|told| told.1 == who).count()
            };
            let shared: Vec<usize> = line.possible.iter().map(|who| shares(who)).collect();
            let most = shared.iter().copied().max().unwrap_or(0);
            let alike: Vec<usize> = alike(&calls[i], &addresses, i)
                .into_iter()
                .filter(|&k| sure(k).is_some())
                .collect();
            let score = |(who, &shared_here): (&&str, &usize)| {
                let who = *who;
                let mut out = Vec::with_capacity(96);
                runs(beside(&before, true), true, code("B"), who, &mut out);
                runs(beside(&after, false), false, code("A"), who, &mut out);
                runs(beside(&amid, false), false, code("I"), who, &mut out);
                let turns = BESIDE.map(|step| match near(step).and_then(|l| l.said) {
                    None => 0,
                    Some((said, _)) => 1 + Code::from(said == who),
                });
                let talk = turns.iter().fold(1, |all, &turn| all * 3 + turn);
                out.extend([
                    slot(&[20, talk]),
                    slot(&[21, talk, prior]),
                    slot(&[22, opening, turns[1]]),
                    slot(&[23, opening, turns[1], asked]),
                ]);
                for step in -2..=2 {
                    let Some(other) = near(step) else { continue };
                    for &[start, end] in other.spoken {
                        for m in within(marks, [start, end]) {
                            if m.pronoun || m.who != who || m.span[1] > end {
                                continue;
                            }
                            let quotes = |c: char| " “\"‘'’”".contains(c);
                            let ahead = text[start..m.span[0]].trim_matches(quotes);
                            let behind = text[m.span[1]..end].trim_matches(quotes);
                            let called = ahead.chars().next_back().map_or(true, is_mark)
                                && behind.chars().next().map_or(true, is_mark);
                            let step = (step + 2) as Code;
                            out.push(slot(&[24, step, Code::from(called)]));
                            out.push(slot(&[25, step, Code::from(called), talk]));
                        }
                    }
                }
                if !calls[i].is_empty() {
                    let mine = alike.iter().filter(|&&k| sure(k) == Some(who)).count();
                    let others = alike.len() - mine;
                    // Someone else calls people so right beside a line of this person's.
                    let answered = alike
                        .iter()
                        .filter(|&&k| sure(k) != Some(who))
                        .flat_map(|&k| [k.checked_sub(1), Some(k + 1)])
                        .flatten()
                        .filter(|&k| k != i && k < lines.len() && sure(k) == Some(who))
                        .count();
                    let few = |n: usize| n.min(2) as Code;
                    out.push(slot(&[26, few(mine), few(others)]));
                    out.push(slot(&[27, few(answered), few(mine)]));
                }
                let ties = shared.iter().filter(|&&n| n == most).count();
                let place = match () {
                    () if most == 0 => 0,
                    () if shared_here < most => 1,
                    () if ties > 1 => 2,
                    () => 3,
                };
                out.push(slot(&[28, place, most.min(4) as Code]));
                out.sort_unstable();
                out.dedup();
                out
            };
            line.possible.iter().zip(&shared).map(score).collect()
        })
        .collect()
}

/// Weigh each line's chances again by its patterns.
pub(super) fn weigh(chances: &mut [f32], patterns: &[Vec<u16>], table: &[u8]) {
    const LEAST: f32 = 1e-4;
    if table.len() <= HEAD {
        return;
    }
    let (head, steps) = table.split_at(HEAD);
    let number = |i: usize| f32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    let (trust, nobody, step) = (number(0), number(4), number(8));
    let left = 1.0 - chances.iter().sum::<f32>();
    let against = trust * left.max(LEAST).ln() + nobody;
    for (chance, patterns) in chances.iter_mut().zip(patterns) {
        let sum: i32 = patterns
            .iter()
            .map(|&at| i32::from(steps[usize::from(at)] as i8))
            .sum();
        *chance = trust * chance.max(LEAST).ln() + step * sum as f32 - against;
    }
    crate::heuristic::forest::choose(chances);
}

pub(super) fn table() -> &'static [u8] {
    TABLE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clues of the second line of a short scene between two people of these names.
    fn clues(first: &str, second: &str) -> Vec<Vec<u16>> {
        let text = format!(
            "{first} shut the door. “Is it late?” {second} nodded at {first}. “Very late, sir.”"
        );
        let span = |of: &str| {
            let start = text.find(of).unwrap();
            [start, start + of.len()]
        };
        let spoken = [[span("“Is it late?”")], [span("“Very late, sir.”")]];
        let mut marks: Vec<Mark<'_>> = [first, second]
            .iter()
            .flat_map(|&who| {
                text.match_indices(who).map(move |(start, name)| Mark {
                    span: [start, start + name.len()],
                    who,
                    pronoun: false,
                })
            })
            .collect();
        marks.sort_by_key(|m| m.span);
        let lines = spoken.each_ref().map(|spoken| Line {
            spoken,
            tagged: false,
            possible: vec![first, second],
            said: None,
        });
        evidence(&text, &lines, &marks).swap_remove(1)
    }

    #[test]
    fn clues_rest_on_the_wording_and_not_on_the_name() {
        let clues_of = clues("Anna", "Rowland");
        assert_eq!(clues_of, clues("Bertram", "Zoe"));
        assert_ne!(clues_of[0], clues_of[1]);
    }

    #[test]
    fn a_clue_moves_the_chance_of_whoever_shows_it() {
        let clues = clues("Anna", "Rowland");
        let own = clues[1].iter().find(|at| !clues[0].contains(at)).unwrap();
        let mut table: Vec<u8> = [1.0_f32, 0.0, 0.1]
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        table.resize(HEAD + (1 << 16), 0);
        let before = [0.4, 0.4];
        let mut chances = before;
        weigh(&mut chances, &clues, &table);
        assert!(chances
            .iter()
            .zip(before)
            .all(|(a, b)| (a - b).abs() < 1e-5));
        table[HEAD + usize::from(*own)] = 10;
        weigh(&mut chances, &clues, &table);
        assert!(chances[1] > 0.5 && chances[0] < 0.4, "{chances:?}");
        assert_eq!(super::table().len(), table.len());
    }
}
