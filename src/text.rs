use std::borrow::Cow;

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
    use super::{lines_are_paragraphs, marked_paragraphs, paragraph_break};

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
