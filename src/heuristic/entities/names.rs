//! Drop one-word "characters" that are only ever capitalised because they start a sentence.

use crate::types::{CharacterMention, DocumentAnalysis, MentionKind};
use std::collections::{BTreeMap, BTreeSet};

fn starts_clause(text: &str, at: usize) -> bool {
    text[..at]
        .trim_end_matches(|c: char| {
            c.is_whitespace() || "\"'\u{201C}\u{2018}([\u{2014}-".contains(c)
        })
        .chars()
        .last()
        .map_or(true, |c| {
            matches!(c, '.' | '!' | '?' | ':' | ';' | '\u{2026}' | '\n')
        })
        || text[..at].ends_with(['"', '\u{201C}', '\u{2018}', '\u{2014}', '\n'])
}

fn lowercase_uses(text: &str, word: &str) -> usize {
    let lower = word.to_lowercase();
    text.match_indices(&lower)
        .filter(|&(i, _)| {
            let before = text[..i].chars().last();
            let after = text[i + lower.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
        .count()
}

/// A word that is more often lowercase than this character is mentioned is not part of a name.
fn common_prefix(text: &str, word: &str, mentions: usize) -> bool {
    lowercase_uses(text, word) >= 2 * mentions.max(1)
}

/// Pairs `[variant, name]`: `Poor Jane` or `Had Elizabeth` beside `Jane` or `Elizabeth`,
/// where the first word is an ordinary lowercase word and the rest is another character.
pub(crate) fn prefixed_variants(text: &str, document: &DocumentAnalysis) -> Vec<[String; 2]> {
    let mut pairs = Vec::new();
    for character in &document.characters {
        let [alias] = character.aliases.as_slice() else {
            continue;
        };
        let Some((first, rest)) = alias.split_once(' ') else {
            continue;
        };
        // Only mentions written with the lead word count; later bare names may be resolved to it.
        let mentions = document
            .mentions
            .iter()
            .filter(|m| m.id == character.id && text[m.span[0]..m.span[1]].starts_with(first))
            .count();
        if !common_prefix(text, first, mentions) {
            continue;
        }
        let target = document
            .characters
            .iter()
            .find(|c| c.id != character.id && c.aliases.iter().any(|a| a == rest));
        if let Some(target) = target {
            pairs.push([character.id.clone(), target.id.clone()]);
        }
    }
    pairs
}

/// The character `ids` whose first word is an ordinary word that opened a sentence ("Except Jake",
/// "Cold-hearted Elinor"): the text writes it in lowercase and hardly ever capitalises it elsewhere.
pub(crate) fn sentence_openers<'a>(
    text: &str,
    mentions: &[CharacterMention],
    ids: impl Iterator<Item = &'a str>,
) -> BTreeSet<&'a str> {
    let mut first: BTreeMap<&str, (&'a str, &str)> = BTreeMap::new();
    for id in ids {
        if let Some((word, _)) = id.split_once('_') {
            first.insert(id, (id, word.split('-').next().unwrap_or(word)));
        }
    }
    let mut spans: BTreeMap<&str, Vec<[usize; 2]>> = BTreeMap::new();
    for mention in mentions {
        if let Some((_, word)) = first.get(mention.id.as_str()) {
            let spelled = text.get(mention.span[0]..mention.span[1]).unwrap_or("");
            if spelled.to_lowercase().starts_with(word) {
                spans.entry(&mention.id).or_default().push(mention.span);
            }
        }
    }
    let mut ordinary: BTreeMap<&str, bool> = BTreeMap::new();
    first
        .values()
        .filter(|(id, word)| {
            spans
                .get(id)
                .is_some_and(|spans| spans.iter().all(|s| starts_clause(text, s[0])))
                && *ordinary.entry(word).or_insert_with(|| {
                    let lower = lowercase_uses(text, word);
                    lower > 0 && 10 * capitalised_inside_clauses(text, word) <= lower
                })
        })
        .map(|(id, _)| *id)
        .collect()
}

fn capitalised_inside_clauses(text: &str, word: &str) -> usize {
    let mut letters = word.chars();
    let Some(initial) = letters.next() else {
        return 0;
    };
    let capitalised: String = initial.to_uppercase().chain(letters).collect();
    text.match_indices(&capitalised)
        .filter(|&(i, _)| {
            let before = text[..i].chars().last();
            let after = text[i + capitalised.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric)
                && !after.is_some_and(char::is_alphanumeric)
                && !starts_clause(text, i)
        })
        .count()
}

pub(crate) fn drop_sentence_openers(text: &str, document: &mut DocumentAnalysis) {
    let mut junk = BTreeSet::new();
    for character in &document.characters {
        let [alias] = character.aliases.as_slice() else {
            continue;
        };
        if alias.split_whitespace().count() != 1 {
            continue;
        }
        let spans: Vec<_> = document
            .mentions
            .iter()
            .filter(|m| m.id == character.id && m.kind == MentionKind::Name)
            .map(|m| m.span)
            .collect();
        // A real name is not also a common word written as often in lowercase.
        let common = lowercase_uses(text, alias) >= spans.len();
        if !spans.is_empty() && common && spans.iter().all(|s| starts_clause(text, s[0])) {
            junk.insert(character.id.clone());
        }
    }
    crate::heuristic::entities::ids::rewrite_ids(document, &BTreeMap::new(), &junk);
}

#[cfg(test)]
mod tests {
    use super::{lowercase_uses, sentence_openers, starts_clause};
    use crate::types::{CharacterMention, MentionKind};

    #[test]
    fn clause_starts_and_lowercase_use() {
        let text = "Nora left. Hush now, said Ana. We must hush.";
        assert!(starts_clause(text, text.find("Hush").unwrap()));
        assert!(!starts_clause(text, text.find("Ana").unwrap()));
        assert_eq!(lowercase_uses(text, "Hush"), 1);
        assert_eq!(lowercase_uses(text, "Nora"), 0);
    }

    #[test]
    fn an_ordinary_word_before_a_name_is_an_opener_unless_it_names_someone() {
        let text =
            "Except Jake, all left. None except Ana. Rose Voss rose. I saw Rose. Edward Voss left.";
        let mentions = [
            ("Except Jake", "except_jake"),
            ("Rose Voss", "rose_voss"),
            ("Edward Voss", "edward_voss"),
        ]
        .map(|(name, id)| {
            let at = text.find(name).unwrap();
            CharacterMention {
                id: id.into(),
                span: [at, at + name.len()],
                kind: MentionKind::Name,
            }
        });
        let ids = ["except_jake", "rose_voss", "edward_voss"];
        let openers = sentence_openers(text, &mentions, ids.into_iter());
        assert_eq!(openers.into_iter().collect::<Vec<_>>(), ["except_jake"]);
    }
}
