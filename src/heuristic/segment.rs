//! Sentence segmentation for narrative prose.
//!
//! Hand-rolled and dependency-free. A naive split on `.`/`!`/`?` misparses
//! exactly the inputs this crate exists to handle — honorifics, initials,
//! ellipses, and quoted dialogue with attribution — so each of those is
//! handled explicitly here and covered by the tests at the bottom of this file.

use super::pack::LanguagePack;

/// Split prose into sentences, returning each as a borrowed slice of the input
/// paired with its byte offset in `text`.
///
/// Borrowing rather than allocating keeps this allocation-free per sentence;
/// the returned offsets let candidate spans map back to the original text.
pub fn split_sentences<'t>(text: &'t str, pack: &LanguagePack) -> Vec<(&'t str, usize)> {
    let bytes = text.as_bytes();
    let mut sentences = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < text.len() {
        if !matches!(bytes[i], b'.' | b'!' | b'?') {
            i += 1;
            continue;
        }

        let run_start = i;
        let mut j = i;
        while j < text.len() && matches!(bytes[j], b'.' | b'!' | b'?') {
            j += 1;
        }
        let run = &text[run_start..j];

        // A terminator may be followed by closing quotes or brackets that
        // belong to the same sentence: `"Get out!" she said.`
        let mut closed_quote = false;
        loop {
            let rest = &text[j..];
            if rest.starts_with(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']) {
                closed_quote = true;
                j += rest.chars().next().map_or(0, char::len_utf8);
            } else {
                break;
            }
        }

        let at_end = j >= text.len();
        let next_is_space = !at_end && text[j..].starts_with(char::is_whitespace);

        if (at_end || next_is_space)
            && is_boundary(text, run_start, run, closed_quote, j, at_end, pack)
        {
            push_sentence(&mut sentences, text, start, j);
            start = j;
            while start < text.len() && text[start..].starts_with(char::is_whitespace) {
                start += text[start..].chars().next().map_or(1, char::len_utf8);
            }
            i = start.max(j);
            continue;
        }

        i = j.max(run_start + 1);
    }

    push_sentence(&mut sentences, text, start, text.len());
    sentences
}

fn push_sentence<'t>(out: &mut Vec<(&'t str, usize)>, text: &'t str, start: usize, end: usize) {
    if start >= end {
        return;
    }
    let raw = &text[start..end];
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let offset = start + (raw.len() - raw.trim_start().len());
    out.push((trimmed, offset));
}

fn is_boundary(
    text: &str,
    run_start: usize,
    run: &str,
    closed_quote: bool,
    next: usize,
    at_end: bool,
    pack: &LanguagePack,
) -> bool {
    if at_end {
        return true;
    }

    // A single period after a known abbreviation or a lone initial ("J. R. R.
    // Tolkien") continues the sentence. Quoted dialogue is exempt: the period
    // belongs to the quote, not to an abbreviation.
    if run == "." && !closed_quote {
        let preceding = preceding_word(text, run_start);
        if is_abbreviation(preceding, pack) {
            return false;
        }
    }

    // A question or exclamation closing a quotation, then a named speaker's
    // tag, is one sentence: `"Why?" Marco asked.` The tag belongs to the quote.
    if closed_quote && run.contains(['?', '!']) && opens_named_tag(text, next, pack) {
        return false;
    }

    // A lowercase continuation is never a new sentence — it is dialogue
    // attribution (`"Who are you?" she asked.`) or an unlisted abbreviation.
    match next_word_start(text, next) {
        Some(c) => !c.is_lowercase(),
        None => true,
    }
}

/// Whether the text at `from` opens with a capitalized name of at most three
/// words and then a speech verb: `Marco asked`, `Mr. Voss said`, `I cried`.
fn opens_named_tag(text: &str, from: usize, pack: &LanguagePack) -> bool {
    let mut words = text[from..].split_whitespace();
    for _ in 0..3 {
        let Some(word) = words.next() else {
            return false;
        };
        let name = word.strip_suffix('.').unwrap_or(word);
        if !name.starts_with(char::is_uppercase)
            || !name
                .chars()
                .all(|c| c.is_alphabetic() || matches!(c, '\'' | '\u{2019}' | '-'))
        {
            return false;
        }
        let Some(next) = words.clone().next() else {
            return false;
        };
        let verb = next
            .trim_end_matches(|c: char| !c.is_alphabetic())
            .to_lowercase();
        if pack.speech_verbs.contains(&verb.as_str()) {
            return true;
        }
    }
    false
}

fn preceding_word(text: &str, end: usize) -> &str {
    let start = text[..end]
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_alphabetic())
        .map_or(0, |(idx, c)| idx + c.len_utf8());
    &text[start..end]
}

fn is_abbreviation(word: &str, pack: &LanguagePack) -> bool {
    if word.is_empty() {
        return false;
    }
    // A lone capital is an initial: "J. R. R. Tolkien", "T. S. Eliot".
    let mut chars = word.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_uppercase() {
            return true;
        }
    }
    pack.abbreviations
        .iter()
        .any(|abbr| abbr.eq_ignore_ascii_case(word))
}

fn next_word_start(text: &str, from: usize) -> Option<char> {
    text[from..]
        .chars()
        .find(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '(' | '\u{201C}' | '\u{2018}'))
}

#[cfg(test)]
mod tests {
    use super::super::pack::ENGLISH;
    use super::split_sentences;

    fn texts(input: &str) -> Vec<&str> {
        split_sentences(input, &ENGLISH)
            .into_iter()
            .map(|(s, _)| s)
            .collect()
    }

    #[test]
    fn splits_at_each_sentence_boundary() {
        for (input, expected) in [
            (
                "Elena went home. Marco stayed.",
                vec!["Elena went home.", "Marco stayed."],
            ),
            (
                "\"Get out!\" Elena ran.",
                vec!["\"Get out!\"", "Elena ran."],
            ),
            ("What?! Really.", vec!["What?!", "Really."]),
            (
                "\"Get out,\" Marco said. Elena left.",
                vec!["\"Get out,\" Marco said.", "Elena left."],
            ),
        ] {
            assert_eq!(texts(input), expected, "{input:?}");
        }
    }

    #[test]
    fn keeps_a_sentence_whole_without_a_boundary() {
        for input in [
            "Dr. Smith went home.",
            "Mrs. Chen met Lt. Vasquez at the dock.",
            "J. R. R. Tolkien wrote it.",
            "She paused... then left.",
            "It cost 3.5 credits.",
            "\"Who are you?\" she asked.",
            "He turned—she was gone.",
            "Elena went home",
        ] {
            assert_eq!(texts(input), vec![input]);
        }
    }

    #[test]
    fn handles_empty_and_whitespace_input() {
        assert!(texts("").is_empty());
        assert!(texts("   \n  ").is_empty());
    }

    #[test]
    fn offsets_point_at_the_sentence_in_the_source() {
        let text = "Élena went home. Marco—her brother—stayed.";
        for (sentence, offset) in split_sentences(text, &ENGLISH) {
            assert_eq!(&text[offset..offset + sentence.len()], sentence);
        }
    }
}

#[cfg(test)]
mod fuzz {
    #[test]
    fn never_panics_and_offsets_stay_valid() {
        let alphabet = [
            "a",
            "A",
            ".",
            "!",
            "?",
            " ",
            "\"",
            "'",
            ")",
            "]",
            "\u{201D}",
            "\u{2019}",
            "é",
            "—",
            "…",
            "\n",
            "Dr",
            "1",
            "\u{1F600}",
        ];
        // Deterministic pseudo-random walk over the alphabet.
        let mut state: u64 = 0x2545F4914F6CDD1D;
        for _ in 0..20000 {
            let mut s = String::new();
            let len = (state % 24) as usize;
            for _ in 0..len {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                s.push_str(alphabet[(state >> 33) as usize % alphabet.len()]);
            }
            for (sentence, offset) in super::split_sentences(&s, &super::super::pack::ENGLISH) {
                assert!(offset <= s.len(), "offset out of range for {s:?}");
                assert!(
                    s.is_char_boundary(offset) && s.is_char_boundary(offset + sentence.len()),
                    "non-char-boundary span for {s:?}"
                );
                assert_eq!(
                    &s[offset..offset + sentence.len()],
                    sentence,
                    "offset does not point at sentence for {s:?}"
                );
            }
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
        }
    }
}
