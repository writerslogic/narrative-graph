//! Physical attributes stated of a character: eye, hair and beard colour,
//! complexion, skin and age.
//!
//! IMPORTANT: a value comes from a closed vocabulary for its attribute, so
//! "her eyes were fixed on him" and "his hair was a mess" state nothing, and
//! only narration counts: what a character says of another is not evidence.

use super::coreference::genitive_head;
use super::entities::EntityCandidate;
use super::kinds::classify;
use super::pack::{LanguagePack, Slot};
use super::relations::{
    clitic_len, conditioned_before, ends_in_question, opens_possessive, pronoun_fits_phrase, Scope,
};
use crate::types::AttributeEvidence;

const COLOURS: &[&str] = &[
    "amber", "ash", "auburn", "black", "blond", "blonde", "blue", "brown", "chestnut", "copper",
    "dark", "fair", "flaxen", "ginger", "golden", "gray", "green", "grey", "hazel", "jet", "light",
    "pale", "raven", "red", "sandy", "silver", "tawny", "violet", "white", "yellow",
];
const EYES: &[&str] = &[
    "amber", "black", "blue", "brown", "dark", "gray", "green", "grey", "hazel", "light", "pale",
    "violet",
];
const HAIR: &[&str] = &[
    "braided", "coarse", "cropped", "curly", "frizzy", "graying", "greying", "grizzled", "long",
    "short", "silky", "sparse", "straight", "thick", "thin", "wavy",
];
const BEARD: &[&str] = &[
    "bushy", "full", "graying", "greying", "grizzled", "long", "neat", "pointed", "short",
    "sparse", "thick", "trim", "trimmed",
];
const COMPLEXION: &[&str] = &[
    "brown", "dark", "fair", "florid", "freckled", "light", "olive", "pale", "rosy", "ruddy",
    "sallow", "swarthy", "tanned",
];
/// Words that only qualify a value: "very pale", "steel-grey".
const MODIFIERS: &[&str] = &["bright", "deep", "rather", "steel", "very"];

/// Each attribute's nouns and the vocabulary its values come from.
const PARTS: &[(&str, &str, &[&[&str]])] = &[
    ("eyes", "eyes", &[EYES]),
    ("eye", "eyes", &[EYES]),
    ("hair", "hair", &[COLOURS, HAIR]),
    ("beard", "beard", &[COLOURS, BEARD]),
    ("moustache", "moustache", &[COLOURS, BEARD]),
    ("mustache", "moustache", &[COLOURS, BEARD]),
    ("complexion", "complexion", &[COMPLEXION]),
    ("skin", "skin", &[COMPLEXION]),
];

const COPULAS: &[&str] = &["was", "were", "is", "are"];
const POSSESSIVES: &[&str] = &["his", "her", "my"];
const NUMBERS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
];

type Vocabulary = &'static [&'static [&'static str]];

pub(super) fn extract(
    text: &str,
    offset: usize,
    mentions: &[EntityCandidate],
    pack: &LanguagePack,
    scope: &Scope<'_>,
) -> Vec<AttributeEvidence> {
    let person = |m: &EntityCandidate| Slot::Person.admits(classify(text, m, scope.register, pack));
    let mut found = Vec::new();
    for m in mentions {
        if !person(m)
            || scope.quotes.inside(m.start)
            || genitive_head(text, m.start, pack).is_some()
            || conditioned_before(text, m.start, pack)
        {
            continue;
        }
        let lower = m.text.to_lowercase();
        let possessor = if m.pronoun {
            POSSESSIVES.contains(&lower.as_str()).then_some(m.end)
        } else {
            opens_possessive(text, m.end, pack)
                .then(|| clitic_len(&text.as_bytes()[m.end..], pack))
                .flatten()
                .map(|len| m.end + len)
        };
        let stated = match possessor {
            Some(at) => possessed(text, at),
            None if pronoun_fits_phrase(text, m, pack, true)
                && !opens_possessive(text, m.end, pack) =>
            {
                had(text, m.end).or_else(|| aged(text, m.end))
            }
            None => None,
        };
        let Some((attribute, value, end)) = stated else {
            continue;
        };
        if !scope.quotes.contains_span(text, m.start, end) || ends_in_question(text, end) {
            continue;
        }
        found.push(AttributeEvidence {
            subject: m.normalized.clone(),
            attribute: attribute.to_string(),
            value: words(&text[value[0]..value[1]]),
            value_span: [offset + value[0], offset + value[1]],
            span: [offset + m.start, offset + end],
        });
    }
    found
}

/// After a possessor: "eyes were grey" or "grey eyes".
fn possessed(text: &str, at: usize) -> Option<(&'static str, [usize; 2], usize)> {
    let (start, end) = next_word(text, at)?;
    if let Some((attribute, vocabulary)) = part(&text[start..end]) {
        let (_, copula_end) = next_word(text, end)
            .filter(|&(s, e)| COPULAS.iter().any(|c| text[s..e].eq_ignore_ascii_case(c)))?;
        let value = value_after(text, copula_end, vocabulary)?;
        return Some((attribute, value, value[1]));
    }
    let (value, part_end, attribute) = value_then_part(text, at)?;
    Some((attribute, value, part_end))
}

/// After a subject: "had grey eyes", "has a pale complexion".
fn had(text: &str, at: usize) -> Option<(&'static str, [usize; 2], usize)> {
    let (s, e) = next_word(text, at)?;
    if !["had", "has"]
        .iter()
        .any(|w| text[s..e].eq_ignore_ascii_case(w))
    {
        return None;
    }
    let mut from = e;
    if let Some((s, e)) = next_word(text, e) {
        if ["a", "an"].contains(&&text[s..e]) {
            from = e;
        }
    }
    let (value, part_end, attribute) = value_then_part(text, from)?;
    Some((attribute, value, part_end))
}

/// After a subject: "was thirty years old", ", aged forty".
fn aged(text: &str, at: usize) -> Option<(&'static str, [usize; 2], usize)> {
    let (value_at, years) = if text[at..].starts_with(',') {
        let (s, e) = next_word(text, at + 1)?;
        (text[s..e].eq_ignore_ascii_case("aged").then_some(e)?, false)
    } else {
        let (s, e) = next_word(text, at)?;
        (
            ["was", "is"]
                .iter()
                .any(|w| text[s..e].eq_ignore_ascii_case(w))
                .then_some(e)?,
            true,
        )
    };
    let start = skip_space(text, value_at);
    let len = text[start..]
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(text.len() - start);
    let number = text[start..start + len].to_lowercase();
    let valid = number.parse::<u8>().is_ok_and(|n| (1..=120).contains(&n))
        || !number.is_empty() && number.split('-').all(|piece| NUMBERS.contains(&piece));
    if !valid || start == value_at {
        return None;
    }
    let value = [start, start + len];
    let mut end = value[1];
    if years {
        for word in ["years", "old"] {
            let (s, e) = next_word(text, end)?;
            if !text[s..e].eq_ignore_ascii_case(word) {
                return None;
            }
            end = e;
        }
    }
    Some(("age", value, end))
}

/// Value words, then the attribute noun they describe: "short dark hair",
/// "long, wavy hair".
fn value_then_part(text: &str, at: usize) -> Option<([usize; 2], usize, &'static str)> {
    let mut words = Vec::new();
    let mut cursor = at;
    while words.len() < 4 {
        let (s, e) = next_word(text, cursor)?;
        if let Some((attribute, vocabulary)) = part(&text[s..e]) {
            let fits = words
                .iter()
                .all(|&(ws, we)| in_vocabulary(&text[ws..we], vocabulary))
                && core(text, &words, vocabulary);
            let value = [words.first()?.0, words.last()?.1];
            return fits.then_some((value, e, attribute));
        }
        words.push((s, e));
        cursor = e + usize::from(text[e..].starts_with(','));
    }
    None
}

/// Value words after a copula, joined by "and": "grey", "long and dark".
fn value_after(text: &str, at: usize, vocabulary: Vocabulary) -> Option<[usize; 2]> {
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut cursor = at;
    while let Some((s, e)) = next_word(text, cursor) {
        let word = &text[s..e];
        if word.eq_ignore_ascii_case("and") && !words.is_empty() {
            match next_word(text, e) {
                Some((ns, ne)) if in_vocabulary(&text[ns..ne], vocabulary) => {
                    cursor = e;
                    continue;
                }
                _ => break,
            }
        }
        if !in_vocabulary(word, vocabulary) || words.len() == 4 {
            break;
        }
        words.push((s, e));
        cursor = e;
    }
    if !core(text, &words, vocabulary) {
        return None;
    }
    Some([words.first()?.0, words.last()?.1])
}

fn part(word: &str) -> Option<(&'static str, Vocabulary)> {
    PARTS
        .iter()
        .find(|(noun, _, _)| word.eq_ignore_ascii_case(noun))
        .map(|&(_, attribute, vocabulary)| (attribute, vocabulary))
}

fn in_vocabulary(word: &str, vocabulary: Vocabulary) -> bool {
    word.to_lowercase().split('-').all(|piece| {
        MODIFIERS.contains(&piece) || vocabulary.iter().any(|list| list.contains(&piece))
    })
}

/// Whether some word is a value rather than only a modifier.
fn core(text: &str, words: &[(usize, usize)], vocabulary: Vocabulary) -> bool {
    words.iter().any(|&(s, e)| {
        text[s..e]
            .to_lowercase()
            .split('-')
            .any(|piece| vocabulary.iter().any(|list| list.contains(&piece)))
    })
}

fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

/// The alphabetic word after `at`, past at least one whitespace character.
fn next_word(text: &str, at: usize) -> Option<(usize, usize)> {
    let start = skip_space(text, at);
    if start == at {
        return None;
    }
    let len = text[start..]
        .find(|c: char| !(c.is_alphabetic() || c == '-'))
        .unwrap_or(text.len() - start);
    (len > 0).then_some((start, start + len))
}

fn words(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
