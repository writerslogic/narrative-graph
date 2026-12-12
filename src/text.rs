pub(crate) fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

pub(crate) fn ceil_char_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// Whether `gap` holds a blank line.
pub(crate) fn paragraph_break(gap: &str) -> bool {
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
