use super::links::{shape, MAX_OBSERVATIONS};
use crate::{heuristic::pack::ENGLISH, prose::word_char, Context, Result};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Occurrences {
    pub(super) names: Vec<([usize; 2], Option<usize>)>,
    pub(super) pronouns: Vec<[usize; 2]>,
    pub(super) truncated: bool,
}

pub(super) struct Literals(Vec<(Vec<char>, Option<usize>)>);

// Keep one key per source scalar. The uppercase step joins variants such as σ and ς
// without letting expansions such as ß -> SS consume a different number of scalars.
fn fold(c: char) -> char {
    if c.is_ascii() || matches!(c, 'İ' | 'ı') {
        return c.to_ascii_uppercase();
    }
    let lower = c.to_lowercase().next().unwrap_or(c);
    let mut upper = lower.to_uppercase();
    let first = upper.next().unwrap_or(lower);
    if upper.next().is_some() {
        lower
    } else {
        first
    }
}

fn needs_boundary(c: char) -> bool {
    (c.is_alphanumeric() || c == '_')
        && !matches!(
            u32::from(c),
            0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF | 0x3040..=0x30FF
                | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
                | 0xFF66..=0xFF9F | 0x20000..=0x2FA1F
        )
}

fn pronoun_len(text: &str, word: &mut String) -> Option<usize> {
    word.clear();
    for c in text.chars().take_while(|&c| word_char(c)) {
        if !c.is_ascii_alphabetic() || word.len() == "themselves".len() {
            return None;
        }
        word.push(c.to_ascii_lowercase());
    }
    shape(word, &ENGLISH).map(|_| word.len())
}

impl Literals {
    pub(super) fn new(names: &[&str]) -> Self {
        let mut keys = BTreeMap::<Vec<char>, Option<usize>>::new();
        for (i, name) in names.iter().enumerate() {
            keys.entry(name.chars().map(fold).collect())
                .and_modify(|id| *id = None)
                .or_insert(Some(i));
        }
        Self(keys.into_iter().collect())
    }

    fn longest(&self, text: &str) -> Option<(usize, Option<usize>)> {
        let mut candidates = self.0.as_slice();
        let mut best = None;
        for (depth, (offset, c)) in text.char_indices().enumerate() {
            // Each prefix occupies one sorted range, with its exact match first.
            let key = fold(c);
            let lo = candidates.partition_point(|(name, _)| name[depth] < key);
            let hi = candidates.partition_point(|(name, _)| name[depth] <= key);
            candidates = &candidates[lo..hi];
            let Some(((name, id), longer)) = candidates.split_first() else {
                break;
            };
            if name.len() == depth + 1 {
                let end = offset + c.len_utf8();
                if !needs_boundary(c) || !text[end..].chars().next().is_some_and(word_char) {
                    best = Some((end, *id));
                }
                candidates = longer;
                if candidates.is_empty() {
                    break;
                }
            }
        }
        best
    }

    pub(super) fn scan(&self, text: &str, context: &Context) -> Result<Occurrences> {
        let mut found = Occurrences::default();
        let mut word = String::new();
        let mut through = 0;
        for (i, (start, c)) in text.char_indices().enumerate() {
            if i % 1024 == 0 {
                context.proceed()?;
            }
            if start < through
                || (needs_boundary(c) && text[..start].chars().next_back().is_some_and(word_char))
            {
                continue;
            }
            let rest = &text[start..];
            if let Some((len, id)) = self.longest(rest) {
                if found.names.len() == MAX_OBSERVATIONS {
                    found.truncated = true;
                    break;
                }
                through = start + len;
                found.names.push(([start, through], id));
            } else if c.is_ascii_alphabetic() {
                if let Some(len) = pronoun_len(rest, &mut word) {
                    through = start + len;
                    found.pronouns.push([start, through]);
                }
            }
            if found.names.len() + found.pronouns.len() > MAX_OBSERVATIONS {
                found.pronouns.pop();
                found.truncated = true;
            }
        }
        context.proceed()?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_valid_literals_keep_original_spans_and_fold_collisions() {
        let cast = Literals::new(&[
            "Ann",
            "Lee",
            "Ann Lee",
            "Smith Jr.",
            "李雷",
            "Σ",
            "ς",
            "Alice",
        ]);
        let text = "İ Alice 😀 ANN Lee, Ann Leeway. Smith Jr.说李雷走了。Σ σ ς Alİce.";
        let found = cast.scan(text, &Context::default()).unwrap();
        let names: Vec<_> = found
            .names
            .iter()
            .map(|&([a, b], id)| (&text[a..b], id))
            .collect();
        assert_eq!(
            names,
            [
                ("Alice", Some(7)),
                ("ANN Lee", Some(2)),
                ("Ann", Some(0)),
                ("Smith Jr.", Some(3)),
                ("李雷", Some(4)),
                ("Σ", None),
                ("σ", None),
                ("ς", None),
            ]
        );
    }

    #[test]
    fn pronouns_are_whole_words_outside_names() {
        let cast = Literals::new(&["Her Majesty", "He"]);
        let text = "Her Majesty, HE, SHE's herself. he_ her2 she\u{301} other 李they. \
                    Hers, his, HIMSELF, their, them, theirs, themselves!";
        let found = cast.scan(text, &Context::default()).unwrap();
        assert_eq!(found.names.len(), 2);
        let words: Vec<_> = found.pronouns.iter().map(|&[a, b]| &text[a..b]).collect();
        assert_eq!(
            words,
            [
                "SHE",
                "herself",
                "Hers",
                "his",
                "HIMSELF",
                "their",
                "them",
                "theirs",
                "themselves"
            ]
        );
    }

    #[test]
    fn names_take_priority_even_after_a_full_budget_of_pronouns() {
        let cast = Literals::new(&["Ann", "Ann Lee"]);
        let context = Context::default();
        for n in [MAX_OBSERVATIONS - 1, MAX_OBSERVATIONS, MAX_OBSERVATIONS + 1] {
            let text = "Ann Lee ".repeat(n);
            let found = cast.scan(&text, &context).unwrap();
            assert_eq!(found.names.len(), n.min(MAX_OBSERVATIONS));
            assert_eq!(found.truncated, n > MAX_OBSERVATIONS);
            let found = cast.scan(&format!("She {text}"), &context).unwrap();
            assert_eq!(found.pronouns.len(), usize::from(n < MAX_OBSERVATIONS));
            assert_eq!(found.truncated, n >= MAX_OBSERVATIONS);
        }
        let text = "he ".repeat(MAX_OBSERVATIONS) + "Ann";
        let found = cast.scan(&text, &context).unwrap();
        assert_eq!(found.names.len(), 1);
        assert_eq!(found.pronouns.len(), MAX_OBSERVATIONS - 1);
        assert_eq!(found.pronouns[0], [0, 2]);
        assert!(found.truncated);
    }
}
