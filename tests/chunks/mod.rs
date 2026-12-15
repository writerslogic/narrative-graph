use narrative_graph::error::TEXT_LIMIT;

/// Byte ranges of at most `TEXT_LIMIT`, each ending at a blank line when one exists.
pub fn chunks(text: &str) -> Vec<(usize, &str)> {
    let mut parts = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + TEXT_LIMIT).min(text.len());
        if end < text.len() {
            let window = &text[start..end];
            end = window.rfind("\n\n").map_or(end, |i| start + i + 2);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
        }
        parts.push((start, &text[start..end]));
        start = end;
    }
    parts
}
