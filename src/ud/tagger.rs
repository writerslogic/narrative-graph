//! Universal part-of-speech tags and the morphological features the extractor and Lens read,
//! predicted greedily left to right by averaged perceptrons.

use super::conllu::{feature as feature_of, Sentence};
use super::io::{Reader, Writer};
use super::perceptron::{feature, Perceptron};
use super::Rng;
use crate::error::Result;
use std::collections::BTreeSet;

/// The features predicted, a subset of UD's: agreement, person, verb form and pronoun type.
pub(super) const CATEGORIES: [&str; 8] = [
    "Case", "Gender", "Mood", "Number", "Person", "PronType", "Tense", "VerbForm",
];
const NONE: &str = "_";

#[derive(Default)]
pub(super) struct Tagger {
    upos: Perceptron,
    feats: Vec<(String, Perceptron)>,
}

fn affix(word: &str, length: usize, end: bool) -> &str {
    let count = word.chars().count();
    if count <= length {
        return word;
    }
    let cut = if end { count - length } else { length };
    let at = word.char_indices().nth(cut).map_or(word.len(), |(i, _)| i);
    if end {
        &word[at..]
    } else {
        &word[..at]
    }
}

fn shape(form: &str) -> String {
    let mut out = String::new();
    for c in form.chars() {
        let s = if c.is_uppercase() {
            'X'
        } else if c.is_lowercase() {
            'x'
        } else if c.is_numeric() {
            'd'
        } else {
            c
        };
        if !out.ends_with(s) {
            out.push(s);
        }
        if out.len() >= 6 {
            break;
        }
    }
    out
}

struct Words<'a> {
    forms: &'a [String],
    lower: Vec<String>,
    shapes: Vec<String>,
}

impl<'a> Words<'a> {
    fn new(forms: &'a [String]) -> Self {
        Self {
            forms,
            lower: forms.iter().map(|f| f.to_lowercase()).collect(),
            shapes: forms.iter().map(|f| shape(f)).collect(),
        }
    }

    fn at(&self, i: isize) -> &str {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.lower.get(i))
            .map_or(if i < 0 { "<s>" } else { "</s>" }, String::as_str)
    }

    fn base(&self, i: usize, out: &mut Vec<u64>) {
        let w = &self.lower[i];
        let at = i as isize;
        out.push(feature(0, &[]));
        out.push(feature(1, &[w]));
        for (t, n) in [(2u8, 1), (3, 2), (4, 3), (5, 4)] {
            out.push(feature(t, &[affix(w, n, true)]));
        }
        out.push(feature(6, &[affix(w, 1, false)]));
        out.push(feature(7, &[affix(w, 3, false)]));
        out.push(feature(8, &[&self.shapes[i]]));
        if i > 0 && self.forms[i].starts_with(char::is_uppercase) {
            out.push(feature(9, &[]));
        }
        out.push(feature(10, &[self.at(at - 1)]));
        out.push(feature(11, &[self.at(at + 1)]));
        out.push(feature(12, &[self.at(at - 2)]));
        out.push(feature(13, &[self.at(at + 2)]));
        out.push(feature(17, &[affix(self.at(at - 1), 3, true)]));
        out.push(feature(18, &[affix(self.at(at + 1), 3, true)]));
    }

    fn tagging(&self, i: usize, previous: &str, before: &str, out: &mut Vec<u64>) {
        out.clear();
        self.base(i, out);
        let w = &self.lower[i];
        out.push(feature(14, &[previous]));
        out.push(feature(15, &[before, previous]));
        out.push(feature(16, &[previous, w]));
        out.push(feature(19, &[previous, affix(w, 3, true)]));
    }

    fn morphology(&self, i: usize, tags: &[String], out: &mut Vec<u64>) {
        out.clear();
        self.base(i, out);
        let w = &self.lower[i];
        let tag = |j: isize| {
            usize::try_from(j)
                .ok()
                .and_then(|j| tags.get(j))
                .map_or("<>", String::as_str)
        };
        let at = i as isize;
        let own = tag(at);
        out.push(feature(30, &[own]));
        out.push(feature(31, &[own, affix(w, 3, true)]));
        out.push(feature(32, &[own, affix(w, 4, true)]));
        out.push(feature(33, &[own, w]));
        out.push(feature(34, &[tag(at - 1), own]));
        out.push(feature(35, &[own, tag(at + 1)]));
        out.push(feature(36, &[self.at(at - 1), own]));
        out.push(feature(
            37,
            &[tag(at - 1), affix(self.at(at - 1), 2, true), own],
        ));
        out.push(feature(38, &[own, affix(w, 2, true)]));
    }
}

impl Tagger {
    pub fn train(sentences: &[Sentence], epochs: usize, rng: &mut Rng) -> Self {
        let upos: BTreeSet<String> = sentences
            .iter()
            .flat_map(|s| s.words.iter().map(|w| w.upos.clone()))
            .collect();
        let mut tagger = Self {
            upos: Perceptron::new(upos.into_iter().collect()),
            feats: Vec::new(),
        };
        for category in CATEGORIES {
            let mut values: BTreeSet<String> = sentences
                .iter()
                .flat_map(|s| s.words.iter())
                .filter_map(|w| feature_of(&w.feats, category).map(str::to_string))
                .collect();
            if values.is_empty() {
                continue;
            }
            values.insert(NONE.to_string());
            tagger.feats.push((
                category.to_string(),
                Perceptron::new(values.into_iter().collect()),
            ));
        }
        let mut order: Vec<usize> = (0..sentences.len()).collect();
        let mut features = Vec::new();
        let mut scores = Vec::new();
        for _ in 0..epochs {
            rng.shuffle(&mut order);
            for &index in &order {
                let s = &sentences[index];
                let forms: Vec<String> = s.words.iter().map(|w| w.form.clone()).collect();
                let words = Words::new(&forms);
                let (mut previous, mut before) = ("<s>".to_string(), "<s>".to_string());
                for (i, w) in s.words.iter().enumerate() {
                    words.tagging(i, &previous, &before, &mut features);
                    let model = &mut tagger.upos;
                    model.scores(&features, &mut scores);
                    let guess = model.best(&scores, |_| true).unwrap_or(0);
                    let truth = model.class(&w.upos).unwrap_or(guess);
                    model.tick();
                    model.update(&features, truth, guess);
                    before = std::mem::replace(&mut previous, model.classes[guess].clone());
                }
                let gold: Vec<String> = s.words.iter().map(|w| w.upos.clone()).collect();
                for (i, w) in s.words.iter().enumerate() {
                    words.morphology(i, &gold, &mut features);
                    for (category, model) in &mut tagger.feats {
                        model.scores(&features, &mut scores);
                        let guess = model.best(&scores, |_| true).unwrap_or(0);
                        let value = feature_of(&w.feats, category).unwrap_or(NONE);
                        let truth = model.class(value).unwrap_or(guess);
                        model.tick();
                        model.update(&features, truth, guess);
                    }
                }
            }
        }
        tagger.upos.average();
        for (_, model) in &mut tagger.feats {
            model.average();
        }
        tagger
    }

    /// Tags and `FEATS` strings for a sentence's words.
    pub fn tag(&self, forms: &[String]) -> (Vec<String>, Vec<String>) {
        let words = Words::new(forms);
        let mut features = Vec::new();
        let mut scores = Vec::new();
        let mut tags = Vec::with_capacity(forms.len());
        let (mut previous, mut before) = ("<s>".to_string(), "<s>".to_string());
        for i in 0..forms.len() {
            words.tagging(i, &previous, &before, &mut features);
            self.upos.scores(&features, &mut scores);
            let guess = self.upos.best(&scores, |_| true).unwrap_or(0);
            let tag = self.upos.classes.get(guess).cloned().unwrap_or_default();
            before = std::mem::replace(&mut previous, tag.clone());
            tags.push(tag);
        }
        let feats = (0..forms.len())
            .map(|i| {
                words.morphology(i, &tags, &mut features);
                let mut pairs = Vec::new();
                for (category, model) in &self.feats {
                    model.scores(&features, &mut scores);
                    if let Some(value) = model
                        .best(&scores, |_| true)
                        .and_then(|c| model.classes.get(c))
                        .filter(|v| v.as_str() != NONE)
                    {
                        pairs.push(format!("{category}={value}"));
                    }
                }
                if pairs.is_empty() {
                    NONE.to_string()
                } else {
                    pairs.join("|")
                }
            })
            .collect();
        (tags, feats)
    }

    pub fn write(&self, out: &mut Writer) {
        self.upos.write(out);
        out.len(self.feats.len());
        for (category, model) in &self.feats {
            out.str(category);
            model.write(out);
        }
    }

    pub fn read(input: &mut Reader<'_>) -> Result<Self> {
        let upos = Perceptron::read(input)?;
        let count = input.len(8)?;
        let mut feats = Vec::with_capacity(count);
        for _ in 0..count {
            let category = input.str()?;
            feats.push((category, Perceptron::read(input)?));
        }
        Ok(Self { upos, feats })
    }
}
