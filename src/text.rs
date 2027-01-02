use std::borrow::Cow;

use crate::{error::check_text_len, NarrativeGraphError, Result};

/// A source and the lexical word boundaries already known by its editor.
///
/// Offsets are half-open UTF-8 byte ranges. The reader skips ordinary letter
/// runs and uses its own rules for punctuation, clitics, compounds and gaps.
/// Supplying only some words or splitting a word cannot change the reading.
pub struct WordBoundaries<'a> {
    pub(crate) text: &'a str,
    letters: Vec<[u32; 2]>,
}

impl<'a> WordBoundaries<'a> {
    /// Check the ranges once against the exact text that will be read.
    ///
    /// # Errors
    ///
    /// Rejects oversized text and empty, overlapping, unordered, out-of-bounds
    /// or non-UTF-8-aligned spans.
    pub fn new(text: &'a str, words: impl IntoIterator<Item = [usize; 2]>) -> Result<Self> {
        check_text_len(text)?;
        let mut letters = Vec::new();
        let mut previous = 0;
        for [start, end] in words {
            let word = text
                .get(start..end)
                .filter(|s| start >= previous && !s.is_empty())
                .ok_or(NarrativeGraphError::InvalidEvidenceSpan([start, end]))?;
            previous = end;
            // Some Unicode letters are also hard boundaries for the name reader.
            if word.len() > 1 && word.bytes().all(|b| b.is_ascii_alphabetic()) {
                letters.push([start as u32, end as u32]);
            }
        }
        Ok(Self { text, letters })
    }

    pub(crate) fn runs(&self) -> LetterRuns<'_> {
        LetterRuns {
            spans: &self.letters,
            base: 0,
        }
    }
}

const _: () = assert!(crate::error::TEXT_LIMIT <= u32::MAX as usize);

#[derive(Clone, Copy, Default)]
pub(crate) struct LetterRuns<'a> {
    spans: &'a [[u32; 2]],
    base: usize,
}

impl<'a> LetterRuns<'a> {
    pub(crate) fn at_offset(self, base: usize) -> Self {
        let at = self
            .spans
            .partition_point(|&[start, _]| (start as usize) < base);
        Self {
            spans: &self.spans[at..],
            base,
        }
    }

    pub(crate) fn end_at(&mut self, start: usize) -> Option<usize> {
        let at = self.base + start;
        while let Some((&[a, b], rest)) = self.spans.split_first() {
            if a as usize > at {
                break;
            }
            self.spans = rest;
            if a as usize == at {
                return Some(b as usize - self.base);
            }
        }
        None
    }

    /// Emits the first letter of each known run and every other character
    /// with its original byte position. Only for scans open across letters.
    pub(crate) fn char_indices(
        mut self,
        text: &'a str,
    ) -> impl Iterator<Item = (usize, char)> + 'a {
        let mut chars = text.char_indices();
        let mut offset = 0;
        std::iter::from_fn(move || {
            let (i, c) = chars.next()?;
            let at = offset + i;
            if let Some(end) = self.end_at(at).filter(|&end| end <= text.len()) {
                chars = text[end..].char_indices();
                offset = end;
            }
            Some((at, c))
        })
    }

    pub(crate) fn words(
        self,
        text: &'a str,
        hyphenated: bool,
    ) -> impl Iterator<Item = (usize, &'a str)> + 'a {
        let mut start = None;
        self.char_indices(text)
            .chain(std::iter::once((text.len(), ' ')))
            .filter_map(move |(at, c)| {
                if c.is_alphabetic() || hyphenated && c == '-' {
                    start.get_or_insert(at);
                    None
                } else {
                    start.take().map(|i| (i, &text[i..at]))
                }
            })
    }
}

pub(crate) fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

pub(crate) fn ceil_char_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// Stands for a line break that ends a paragraph in the text [`marked_paragraphs`] returns.
const PARAGRAPH_MARK: char = '\u{c}';

/// Whether each line of `text` is a paragraph by itself, as in many modern manuscripts, instead of
/// a paragraph wrapped over several lines: nearly every line that another follows ends a sentence.
pub(crate) fn lines_are_paragraphs(text: &str) -> bool {
    const FEWEST: usize = 3;
    let (mut breaks, mut ended) = (0, 0);
    let mut lines = text.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() || lines.peek().map_or(true, |next| next.is_empty()) {
            continue;
        }
        breaks += 1;
        ended += usize::from(ends_sentence(line));
    }
    breaks >= FEWEST && ended * 10 >= breaks * 9
}

/// Whether a trimmed line ends a sentence, past any mark that closes a quotation or a bracket.
pub(crate) fn ends_sentence(line: &str) -> bool {
    line.trim_end_matches(['"', '\'', '”', '’', '»', ')', ']', '*', '_'])
        .ends_with(['.', '!', '?', '…', ':', '—', '–', '-'])
}

/// `text` with its paragraph-ending line breaks marked, at the same byte offsets, so that
/// [`paragraph_break`] finds them where [`lines_are_paragraphs`].
pub(crate) fn marked_paragraphs(text: &str) -> Cow<'_, str> {
    if lines_are_paragraphs(text) {
        Cow::Owned(text.replace('\n', "\u{c}"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Where the last paragraph of `gap` begins, if another ends in it.
pub(crate) fn last_paragraph_mark(gap: &str) -> Option<usize> {
    gap.rfind(PARAGRAPH_MARK).map(|at| at + 1)
}

/// Where the first paragraph to end in `gap` does.
pub(crate) fn first_paragraph_mark(gap: &str) -> Option<usize> {
    gap.find(PARAGRAPH_MARK)
}

/// Whether `gap` holds a blank line or a marked paragraph end.
pub(crate) fn paragraph_break(gap: &str) -> bool {
    if gap.contains(PARAGRAPH_MARK) {
        return true;
    }
    let mut segments = gap.split('\n').skip(1);
    let mut between = segments.next();
    for segment in segments {
        if between.is_some_and(|s| s.trim().is_empty()) {
            return true;
        }
        between = Some(segment);
    }
    false
}

/// The only item, if there is exactly one.
pub(crate) fn unique<T>(values: impl IntoIterator<Item = T>) -> Option<T> {
    let mut values = values.into_iter();
    let only = values.next()?;
    values.next().is_none().then_some(only)
}

#[cfg(test)]
mod tests {
    use super::{lines_are_paragraphs, marked_paragraphs, paragraph_break, WordBoundaries};
    use crate::{error::TEXT_LIMIT, NarrativeGraphError};

    #[test]
    fn boundaries_reject_invalid_offsets_even_for_words_requiring_native_segmentation() {
        let text = "Éva and I";
        for span in [
            [0, 0],
            [1, 3],
            [0, 1],
            [4, 2],
            [0, text.len() + 1],
            [usize::MAX, 0],
        ] {
            assert_eq!(
                WordBoundaries::new(text, [span]).err(),
                Some(NarrativeGraphError::InvalidEvidenceSpan(span))
            );
        }
        for spans in [[[0, 4], [2, 4]], [[5, 8], [0, 4]], [[0, 4], [0, 4]]] {
            assert_eq!(
                WordBoundaries::new(text, spans).err(),
                Some(NarrativeGraphError::InvalidEvidenceSpan(spans[1]))
            );
        }
        for length in [TEXT_LIMIT - 1, TEXT_LIMIT, TEXT_LIMIT + 1] {
            let source = "a".repeat(length);
            assert_eq!(
                WordBoundaries::new(&source, [[0, length]]).is_ok(),
                length <= TEXT_LIMIT
            );
        }
    }

    #[test]
    fn wrapped_prose_is_told_from_one_paragraph_a_line() {
        let wrapped = "He went down to the\nharbour. It was late and\nthe boats were in, all\nof them.\n\nShe waited.";
        assert!(!lines_are_paragraphs(wrapped));
        assert_eq!(marked_paragraphs(wrapped), wrapped);
        let lines = "“Yes,” he said.\n“No.”\n“Why?”\nShe left.";
        assert!(lines_are_paragraphs(lines));
        let marked = marked_paragraphs(lines);
        assert_eq!(marked.len(), lines.len());
        assert!(paragraph_break(&marked) && !paragraph_break(lines));
    }
}
