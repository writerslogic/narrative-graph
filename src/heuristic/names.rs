//! Drop one-word "characters" that are only ever capitalised because they start a sentence.

use crate::types::{DocumentAnalysis, MentionKind};
use std::collections::BTreeSet;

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

pub(super) fn drop_sentence_openers(text: &str, document: &mut DocumentAnalysis) {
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
    document.characters.retain(|c| !junk.contains(&c.id));
    document.mentions.retain(|m| !junk.contains(&m.id));
}

#[cfg(test)]
mod tests {
    use super::{lowercase_uses, starts_clause};

    #[test]
    fn clause_starts_and_lowercase_use() {
        let text = "Nora left. Hush now, said Ana. We must hush.";
        assert!(starts_clause(text, text.find("Hush").unwrap()));
        assert!(!starts_clause(text, text.find("Ana").unwrap()));
        assert_eq!(lowercase_uses(text, "Hush"), 1);
        assert_eq!(lowercase_uses(text, "Nora"), 0);
    }
}
