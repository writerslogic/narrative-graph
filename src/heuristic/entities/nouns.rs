//! Common nouns in a language that capitalizes every noun.
//!
//! Capitalization marks a name only where the language reserves it for names, so a pack with
//! `common_nouns` rules out capitalized words that other evidence shows to be nouns.

use super::super::pack::{eq_ci, lists, LanguagePack};

/// Inflection endings that leave a noun's lexicon form behind, as in Hauses, Händen's base excepted.
const ENDINGS: &[&str] = &["", "s", "es", "e", "n", "en", "er", "ern"];

/// Derivational suffixes of nouns, each also in its inflected forms.
const SUFFIXES: &[&str] = &["ung", "heit", "keit", "schaft", "tion", "ität", "ismus"];

/// Characters that end a clause after a noun.
const CLAUSE_ENDS: &[char] = &[
    ',', '.', ';', ':', '!', '?', ')', '\u{2013}', '\u{2014}', '\u{201C}', '\u{201D}', '\u{2018}',
    '\u{2019}', '\u{00BB}', '\u{00AB}', '"',
];

/// Whether `word`, a capitalized word at `start` of `text`, is a common noun and not a name.
/// `genitive` is the name before it in the same run, which a genitive noun can follow: “Annas Bruder”
/// or “Lukas’ Bruder”.
pub(super) fn is_common_noun(
    text: &str,
    start: usize,
    word: &str,
    genitive: Option<&str>,
    pack: &LanguagePack,
) -> bool {
    if pack.common_nouns.is_empty() {
        return false;
    }
    let end = start + word.len();
    // “Frau Weber” and “Herr Doktor Weber” name someone; “die Frau lächelte” does not.
    if lists(pack.honorifics, word) && next_is_capitalized(&text[end..]) {
        return false;
    }
    match genitive {
        Some(previous) => {
            previous.ends_with(['s', 'ß', 'x', 'z', '\'', '\u{2019}']) && has_noun_form(word, pack)
        }
        None => has_noun_form(word, pack) || follows_determiner(text, start, end, pack),
    }
}

fn next_is_capitalized(after: &str) -> bool {
    after
        .strip_prefix(' ')
        .and_then(|rest| rest.chars().next())
        .is_some_and(char::is_uppercase)
}

pub(super) fn has_noun_form(word: &str, pack: &LanguagePack) -> bool {
    ENDINGS.iter().any(|ending| {
        let Some(base) = word.strip_suffix(ending) else {
            return false;
        };
        base.chars().count() >= 3
            && (lists(pack.common_nouns, base) || is_kin(base, pack) || has_suffix(base))
    })
}

fn is_kin(word: &str, pack: &LanguagePack) -> bool {
    pack.possessive_nouns
        .iter()
        .chain(pack.plural_nouns)
        .any(|(noun, ..)| eq_ci(word, noun))
}

fn has_suffix(word: &str) -> bool {
    let lower = word.to_lowercase();
    SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
}

/// An adjective in attributive position: “der alte Mann”.
fn is_attributive(word: &str) -> bool {
    word.chars().count() >= 4
        && word.starts_with(char::is_lowercase)
        && ["e", "en", "er", "es", "em"]
            .iter()
            .any(|ending| word.ends_with(ending))
}

/// Whether a determiner, with at most two adjectives, directly precedes the word.
fn follows_determiner(text: &str, start: usize, end: usize, pack: &LanguagePack) -> bool {
    let mut previous = text[..start].split_whitespace().rev();
    let mut adjectives = 0;
    while let Some(token) = previous.next() {
        let word = token.trim_start_matches(|c: char| !c.is_alphabetic());
        if !word.chars().all(char::is_alphabetic) {
            return false;
        }
        if lists(pack.determiners, word) {
            // After a comma the determiner may be a relative pronoun: “der Mann, den Anna liebte”.
            // It is an article when the noun closes its phrase: “Max, der Bäcker, kam”.
            return !previous.next().is_some_and(|before| before.ends_with(','))
                || text[end..]
                    .trim_start_matches([' ', '\n'])
                    .chars()
                    .next()
                    .map_or(true, |c| CLAUSE_ENDS.contains(&c));
        }
        if adjectives == 2 || !is_attributive(word) {
            return false;
        }
        adjectives += 1;
    }
    false
}
