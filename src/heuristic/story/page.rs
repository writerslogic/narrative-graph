use std::collections::BTreeMap;

use crate::{CharacterMention, DocumentAnalysis};

pub(super) type Span = [usize; 2];

/// Words that may stand between a subject and the word that says something about it.
const BETWEEN: &[&str] = &[
    "am", "is", "was", "were", "be", "been", "being", "had", "has", "have", "felt", "looked",
    "seemed", "appeared", "grew", "became", "got", "did", "very", "so", "too", "quite", "rather",
    "still", "now", "then", "also", "always", "even", "just", "once", "half", "all", "a", "little",
    "more", "most", "much", "again", "at", "last", "both", "soon", "almost", "himself", "herself",
];
const NEGATIONS: &[&str] = &[
    "not", "never", "no", "nor", "neither", "hardly", "scarcely", "cannot", "without",
];
const OBLIQUE: &[&str] = &[
    "him", "me", "them", "us", "his", "her", "my", "their", "our", "your", "its",
];
const PREPOSITIONS: &[&str] = &[
    "of", "with", "to", "by", "from", "for", "behind", "beside", "near", "at", "than", "like",
    "about", "on", "upon", "in", "into", "after", "before", "toward", "towards", "against",
];

/// The finished document with the lookups every reader of story evidence needs.
pub(super) struct Page<'a> {
    pub text: &'a str,
    pub document: &'a DocumentAnalysis,
    pub paragraphs: Vec<Paragraph>,
    speech: Vec<Span>,
    ends: BTreeMap<usize, &'a CharacterMention>,
    starts: BTreeMap<usize, &'a CharacterMention>,
}

pub(super) struct Paragraph {
    pub span: Span,
    /// Runs of words between stops, with the closing mark. Quoted runs are kept apart.
    pub sentences: Vec<Sentence>,
}

pub(super) struct Sentence {
    pub span: Span,
    pub spoken: bool,
    pub words: Vec<Span>,
}

impl<'a> Page<'a> {
    pub fn new(text: &'a str, document: &'a DocumentAnalysis) -> Self {
        let mut speech: Vec<Span> = document
            .dialogue
            .lines
            .iter()
            .flat_map(|line| line.spoken_spans.iter().copied())
            .collect();
        speech.sort_unstable();
        let mut page = Self {
            text,
            document,
            paragraphs: Vec::new(),
            ends: document.mentions.iter().map(|m| (m.span[1], m)).collect(),
            starts: document.mentions.iter().map(|m| (m.span[0], m)).collect(),
            speech,
        };
        page.paragraphs = paragraphs(text)
            .map(|span| Paragraph {
                span,
                sentences: page.sentences(span),
            })
            .collect();
        page
    }

    pub fn at(&self, [start, end]: Span) -> &'a str {
        &self.text[start..end]
    }

    pub fn lower(&self, span: Span) -> std::borrow::Cow<'a, str> {
        let word = self.at(span);
        if word.is_ascii() {
            if word.bytes().any(|c| c.is_ascii_uppercase()) {
                return std::borrow::Cow::Owned(word.to_ascii_lowercase());
            }
            return std::borrow::Cow::Borrowed(word);
        }
        std::borrow::Cow::Owned(word.replace('’', "'").to_lowercase())
    }

    pub fn is_spoken(&self, at: usize) -> bool {
        let after = self.speech.partition_point(|s| s[0] <= at);
        after > 0 && at < self.speech[after - 1][1]
    }

    /// "had gone" looks back to an earlier scene.
    pub fn is_past_perfect(&self, predicate: Span) -> bool {
        let floor = self.text[..predicate[0]]
            .rfind(['.', '!', '?', ';', ',', '\n'])
            .map_or(0, |at| at + 1);
        words(self.text, [floor, predicate[0]]).any(|w| {
            matches!(
                self.lower(w).as_ref(),
                "had" | "he'd" | "she'd" | "they'd" | "i'd"
            )
        })
    }

    fn sentences(&self, [start, end]: Span) -> Vec<Sentence> {
        let mut found = Vec::new();
        let mut from = start;
        let mut push = |from: usize, to: usize| {
            let words: Vec<Span> = words(self.text, [from, to]).collect();
            if let Some(&[first, _]) = words.first() {
                found.push(Sentence {
                    span: [first, from + self.text[from..to].trim_end().len()],
                    spoken: self.is_spoken(first),
                    words,
                });
            }
        };
        let mut after = self.speech.partition_point(|s| s[0] <= start);
        let mut spoken = self.is_spoken(start);
        for (offset, c) in self.text[start..end].char_indices() {
            let at = start + offset;
            let next = at + c.len_utf8();
            while after < self.speech.len() && self.speech[after][0] <= at {
                after += 1;
            }
            if (after > 0 && at < self.speech[after - 1][1]) != spoken {
                spoken = !spoken;
                push(from, at);
                from = at;
            }
            let stops = match c {
                '.' => !is_abbreviation(&self.text[word_start(self.text, start, at)..at]),
                '!' | '?' | ';' => true,
                _ => false,
            };
            if stops {
                push(from, next);
                from = next;
            }
        }
        push(from, end);
        found
    }

    /// The person said to do or be what stands at `words[index]`. None when the link is denied.
    pub fn subject(&self, sentence: &Sentence, index: usize) -> Option<&'a CharacterMention> {
        self.subject_across(sentence, index, |word| {
            BETWEEN.contains(&word) || word.len() > 4 && word.ends_with("ly")
        })
    }

    /// As [`subject`](Self::subject), with any words but a new clause between the two.
    pub fn distant_subject(
        &self,
        sentence: &Sentence,
        index: usize,
    ) -> Option<&'a CharacterMention> {
        self.subject_across(sentence, index, |word| {
            !matches!(
                word,
                "who" | "that" | "which" | "but" | "if" | "when" | "as"
            )
        })
    }

    fn subject_across(
        &self,
        sentence: &Sentence,
        index: usize,
        may_pass: impl Fn(&str) -> bool,
    ) -> Option<&'a CharacterMention> {
        for i in (index.saturating_sub(7)..index).rev() {
            let [_, end] = sentence.words[i];
            let gap = &self.text[end..sentence.words[i + 1][0]];
            if gap.contains([',', ':', '—', '(', ')']) || gap.contains("--") {
                return None;
            }
            if let Some(&mention) = self.ends.get(&end) {
                let first = sentence
                    .words
                    .iter()
                    .position(|w| w[0] == mention.span[0])?;
                let before = first
                    .checked_sub(1)
                    .map(|b| self.lower(sentence.words[b]))
                    .unwrap_or_default();
                let nominative = !OBLIQUE.contains(&self.lower(mention.span).as_ref());
                return (nominative && !PREPOSITIONS.contains(&before.as_ref())).then_some(mention);
            }
            let word = self.lower(sentence.words[i]);
            if NEGATIONS.contains(&word.as_ref()) || word.ends_with("n't") || !may_pass(&word) {
                return None;
            }
        }
        None
    }

    /// Whether the words before `index` deny it, within its clause.
    pub fn denied(&self, sentence: &Sentence, index: usize) -> Option<usize> {
        (index.saturating_sub(4)..index).rev().find(|&i| {
            let word = self.lower(sentence.words[i]);
            NEGATIONS.contains(&word.as_ref()) || word.ends_with("n't")
        })
    }

    /// The person the words after `index` point at: "of him", "with Mary".
    pub fn object(&self, sentence: &Sentence, index: usize) -> Option<&'a CharacterMention> {
        for i in index + 1..sentence.words.len().min(index + 4) {
            if self
                .at([sentence.words[i - 1][1], sentence.words[i][0]])
                .trim()
                != ""
            {
                return None;
            }
            if let Some(&mention) = self.starts.get(&sentence.words[i][0]) {
                let next = sentence.words.iter().find(|w| w[0] >= mention.span[1]);
                let word = self.lower(mention.span);
                // "his" and "her brother" point at something the person has.
                let owns = matches!(
                    word.as_ref(),
                    "his" | "my" | "your" | "their" | "our" | "its"
                ) || word == "her"
                    && next.is_some_and(|w| self.at([mention.span[1], w[0]]).trim().is_empty());
                let whole = sentence.words[i][1] >= mention.span[1]
                    || sentence.words.iter().any(|w| w[1] == mention.span[1]);
                return (whole && !owns).then_some(mention);
            }
            if !PREPOSITIONS.contains(&self.lower(sentence.words[i]).as_ref()) {
                return None;
            }
        }
        None
    }

    /// From the word at `index` to the end of its sentence, without the closing mark.
    pub fn rest(&self, sentence: &Sentence, index: usize) -> Option<Span> {
        let start = sentence.words.get(index)?[0];
        Some([start, sentence.words.last()?[1]])
    }

    /// The sentence words at `index` onwards read as `phrase`.
    pub fn reads(&self, sentence: &Sentence, index: usize, phrase: &str) -> Option<Span> {
        let mut last = index;
        for (offset, expected) in phrase.split(' ').enumerate() {
            last = index + offset;
            let span = *sentence.words.get(last)?;
            let word = self.at(span);
            let matches = if word.is_ascii() {
                word.eq_ignore_ascii_case(expected)
            } else {
                self.lower(span) == expected
            };
            if !matches {
                return None;
            }
        }
        Some([sentence.words[index][0], sentence.words[last][1]])
    }
}

fn paragraphs(text: &str) -> impl Iterator<Item = Span> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        at += text[at..].find(|c: char| !c.is_whitespace())?;
        let start = at;
        let mut blank = false;
        for line in text[start..].split_inclusive('\n') {
            if line.trim().is_empty() {
                blank = true;
                break;
            }
            at += line.len();
        }
        if !blank {
            at = text.len();
        }
        Some([start, start + text[start..at].trim_end().len()])
    })
}

pub(super) fn word_start(text: &str, floor: usize, end: usize) -> usize {
    floor
        + text[floor..end]
            .trim_end_matches(|c: char| !c.is_whitespace())
            .len()
}

pub(super) fn is_abbreviation(word: &str) -> bool {
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    matches!(
        word,
        "Mr" | "Mrs" | "Ms" | "Dr" | "St" | "Rev" | "Capt" | "Col" | "Prof" | "Messrs"
    ) || word.len() == 1 && word.starts_with(char::is_uppercase) && word != "I"
}

pub(super) fn words(text: &str, [start, end]: Span) -> impl Iterator<Item = Span> + '_ {
    let mut at = start;
    std::iter::from_fn(move || {
        let is_word = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-');
        let edge = |c: char| matches!(c, '\'' | '’' | '-');
        loop {
            at += text[at..end].find(is_word)?;
            let begin = at;
            at += text[at..end].find(|c| !is_word(c)).unwrap_or(end - at);
            // "then--I" is two words, and a quotation mark is none.
            if let Some(dash) = text[begin..at].find("--") {
                at = begin + dash + 2;
                if dash > 0 {
                    return Some([begin, begin + dash]);
                }
                continue;
            }
            let word = &text[begin..at];
            let left = word.trim_start_matches(edge);
            if left.is_empty() {
                continue;
            }
            let begin = at - left.len();
            return Some([begin, begin + left.trim_end_matches(edge).len()]);
        }
    })
}
