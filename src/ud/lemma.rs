//! Lemmas from a treebank's lexicon, and for unseen words from suffix rewrites learned per tag.

use super::conllu::Sentence;
use super::io::{Reader, Writer};
use crate::error::Result;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const LONGEST_SUFFIX: usize = 6;
/// A suffix rule needs this many supporting words.
const SUPPORT: u32 = 3;

#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Lemmatizer {
    /// `form\ttag` and bare `form`, lowercase, to their commonest lemma.
    lexicon: BTreeMap<String, String>,
    /// `tag\tsuffix` to the rewrite `(characters to strip, text to append)` most words took.
    rules: BTreeMap<String, (u32, String)>,
    /// Tags whose lemmas are capitalized, as German nouns are.
    capitalized: BTreeSet<String>,
}

fn rewrite(form: &str, lemma: &str) -> (u32, String) {
    let shared = form
        .chars()
        .zip(lemma.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let strip = form.chars().count() - shared;
    (strip as u32, lemma.chars().skip(shared).collect())
}

fn suffix(form: &str, length: usize) -> Option<&str> {
    let start = form.char_indices().rev().nth(length.checked_sub(1)?)?.0;
    Some(&form[start..])
}

impl Lemmatizer {
    pub fn learn(sentences: &[Sentence]) -> Self {
        let mut forms: HashMap<String, HashMap<String, u32>> = HashMap::new();
        let mut rules: HashMap<String, HashMap<(u32, String), u32>> = HashMap::new();
        let mut caps: HashMap<&str, (u32, u32)> = HashMap::new();
        for s in sentences {
            for w in &s.words {
                if w.lemma == "_" || w.upos.is_empty() {
                    continue;
                }
                let form = w.form.to_lowercase();
                let lemma = w.lemma.to_lowercase();
                for key in [format!("{form}\t{}", w.upos), form.clone()] {
                    *forms
                        .entry(key)
                        .or_default()
                        .entry(lemma.clone())
                        .or_default() += 1;
                }
                let edit = rewrite(&form, &lemma);
                let count = form.chars().count();
                for length in 0..=LONGEST_SUFFIX.min(count.saturating_sub(1)) {
                    let end = if length == 0 {
                        ""
                    } else {
                        suffix(&form, length).unwrap_or("")
                    };
                    *rules
                        .entry(format!("{}\t{end}", w.upos))
                        .or_default()
                        .entry(edit.clone())
                        .or_default() += 1;
                }
                let entry = caps.entry(&w.upos).or_default();
                entry.1 += 1;
                if w.lemma.starts_with(char::is_uppercase) {
                    entry.0 += 1;
                }
            }
        }
        let commonest = |counts: HashMap<String, u32>| {
            counts
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|(lemma, _)| lemma)
        };
        let lexicon = forms
            .into_iter()
            .filter_map(|(key, counts)| commonest(counts).map(|l| (key, l)))
            .collect();
        let rules = rules
            .into_iter()
            .filter_map(|(key, counts)| {
                let total: u32 = counts.values().sum();
                let best = counts
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))?;
                (total >= SUPPORT).then_some((key, best.0))
            })
            .collect();
        let capitalized = caps
            .into_iter()
            .filter(|(_, (upper, all))| upper * 2 > *all)
            .map(|(tag, _)| tag.to_string())
            .collect();
        Self {
            lexicon,
            rules,
            capitalized,
        }
    }

    pub fn lemma(&self, form: &str, upos: &str) -> String {
        if matches!(upos, "PUNCT" | "SYM" | "NUM") && !form.chars().any(char::is_alphabetic) {
            return form.to_string();
        }
        let lower = form.to_lowercase();
        let found = self
            .lexicon
            .get(&format!("{lower}\t{upos}"))
            .cloned()
            .or_else(|| {
                let count = lower.chars().count();
                (0..=LONGEST_SUFFIX.min(count.saturating_sub(1)))
                    .rev()
                    .find_map(|length| {
                        let end = if length == 0 {
                            ""
                        } else {
                            suffix(&lower, length)?
                        };
                        self.rules.get(&format!("{upos}\t{end}"))
                    })
                    .and_then(|(strip, append)| {
                        let keep = count.checked_sub(*strip as usize)?;
                        Some(lower.chars().take(keep).collect::<String>() + append)
                    })
            })
            .or_else(|| self.lexicon.get(&lower).cloned())
            .unwrap_or(lower);
        if upos == "PROPN" {
            return form.to_string();
        }
        if self.capitalized.contains(upos) {
            let mut chars = found.chars();
            return chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
        }
        found
    }

    pub fn write(&self, out: &mut Writer) {
        out.len(self.lexicon.len());
        for (key, lemma) in &self.lexicon {
            out.str(key);
            out.str(lemma);
        }
        out.len(self.rules.len());
        for (key, (strip, append)) in &self.rules {
            out.str(key);
            out.u32(*strip);
            out.str(append);
        }
        out.strs(&self.capitalized.iter().collect::<Vec<_>>());
    }

    pub fn read(input: &mut Reader<'_>) -> Result<Self> {
        let mut lexicon = BTreeMap::new();
        for _ in 0..input.len(8)? {
            let key = input.str()?;
            lexicon.insert(key, input.str()?);
        }
        let mut rules = BTreeMap::new();
        for _ in 0..input.len(12)? {
            let key = input.str()?;
            let strip = input.u32()?;
            rules.insert(key, (strip, input.str()?));
        }
        let capitalized = input.strs()?.into_iter().collect();
        Ok(Self {
            lexicon,
            rules,
            capitalized,
        })
    }
}
