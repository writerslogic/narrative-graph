//! Document-wide counts of how each word is written, built on first use and shared by every pass.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Default)]
struct Uses {
    /// Written with a lowercase first letter.
    lowercase: usize,
    capitalized: usize,
    /// Written entirely in lowercase with no digit against either end.
    plain: usize,
}

pub(super) struct WordTable<'a> {
    text: &'a str,
    uses: OnceCell<HashMap<Cow<'a, str>, Uses>>,
}

impl<'a> WordTable<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            uses: OnceCell::new(),
        }
    }

    pub fn text(&self) -> &'a str {
        self.text
    }

    fn uses(&self, lower: &str) -> Uses {
        self.uses
            .get_or_init(|| count(self.text))
            .get(lower)
            .copied()
            .unwrap_or_default()
    }

    /// The names that are ordinary words, written in lowercase at least as often as capitalized.
    pub fn common<'n>(&self, names: impl Iterator<Item = &'n str>) -> BTreeSet<String> {
        names
            .filter(|name| name.chars().all(char::is_alphabetic))
            .filter(|name| {
                let uses = self.uses(name);
                uses.lowercase >= uses.capitalized
            })
            .map(str::to_string)
            .collect()
    }

    /// Standalone uses of `word` written entirely in lowercase.
    pub fn lowercase_uses(&self, word: &str) -> usize {
        let lower = word.to_lowercase();
        if !lower.is_empty() && lower.chars().all(char::is_alphabetic) {
            return self.uses(&lower).plain;
        }
        // The table holds only letters, so it can rule out `mrs.` or `o'hara` but not count them.
        let absent = lower
            .split(|c: char| !c.is_alphabetic())
            .any(|part| part.starts_with(char::is_lowercase) && self.uses(part).lowercase == 0);
        if absent {
            0
        } else {
            standalone_matches(self.text, &lower)
        }
    }
}

fn count(text: &str) -> HashMap<Cow<'_, str>, Uses> {
    let mut table: HashMap<Cow<'_, str>, Uses> = HashMap::new();
    let mut before = None;
    let mut rest = text;
    loop {
        let end = rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len());
        let (word, tail) = rest.split_at(end);
        let after = tail.chars().next();
        if let Some(first) = word.chars().next() {
            let key = if word.bytes().all(|b| b.is_ascii_lowercase()) {
                Cow::Borrowed(word)
            } else {
                Cow::Owned(word.to_lowercase())
            };
            let plain = key == word
                && !before.is_some_and(char::is_alphanumeric)
                && !after.is_some_and(char::is_alphanumeric);
            let uses = table.entry(key).or_default();
            if first.is_lowercase() {
                uses.lowercase += 1;
            } else {
                uses.capitalized += 1;
            }
            uses.plain += usize::from(plain);
        }
        let Some(c) = after else {
            return table;
        };
        before = Some(c);
        rest = &tail[c.len_utf8()..];
    }
}

fn standalone_matches(text: &str, lower: &str) -> usize {
    text.match_indices(lower)
        .filter(|&(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + lower.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::{standalone_matches, WordTable};

    #[test]
    fn a_word_written_lowercase_as_often_as_capitalized_is_not_a_name() {
        let text =
            "Presently Rose said no. Rose came presently. Rose left; a rose fell. Presently.";
        let names = ["presently", "rose", "miss_abbot"];
        let common = WordTable::new(text).common(names.into_iter());
        assert!(common.is_empty(), "{common:?}");
        let text = format!("{text} It ended presently.");
        let common = WordTable::new(&text).common(names.into_iter());
        assert_eq!(common.into_iter().collect::<Vec<_>>(), ["presently"]);
    }

    #[test]
    fn lowercase_uses_agree_with_a_search_of_the_text() {
        let text = "Hush now, Mrs. O'Hara; hush-hush, we must hush2 and 3hush, hUSH! \
                    “Élan,” said o’hara, élan o'hara's élan. A well-read mrs. read; ΟΔΟΣ οδος \
                    r2d2 d r. İzmir i̇zmir 中文 中文x hush";
        let table = WordTable::new(text);
        for word in [
            "Hush",
            "hush",
            "Mrs.",
            "Mr.",
            "O'Hara",
            "O’Hara",
            "Élan",
            "Well-read",
            "ΟΔΟΣ",
            "R2D2",
            "D",
            "R.",
            "İzmir",
            "中文",
            "Nora",
            "2",
            "-",
        ] {
            assert_eq!(
                table.lowercase_uses(word),
                standalone_matches(text, &word.to_lowercase()),
                "{word}"
            );
        }
        assert_eq!(table.lowercase_uses("Hush"), 3);
        assert_eq!(table.lowercase_uses("O'Hara"), 1);
        assert_eq!(table.lowercase_uses("Nora"), 0);
    }
}
