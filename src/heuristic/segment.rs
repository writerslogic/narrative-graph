use super::pack::LanguagePack;
use crate::text::paragraph_break;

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

    if run == "." && !closed_quote && !paragraph_break(&text[next..next_word_end(text, next)]) {
        let preceding = preceding_word(text, run_start);
        let next_char = next_word_start(text, next);
        if is_abbreviation(preceding, next_char, text, next, pack) {
            return false;
        }
    }

    // Keep a trailing reporting tag with the question or exclamation inside its quote.
    if closed_quote && run.contains(['?', '!']) && opens_named_tag(text, next, pack) {
        return false;
    }

    match next_word_start(text, next) {
        Some(c) => !c.is_lowercase(),
        None => true,
    }
}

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

/// Words that open a sentence far more often than they follow an initial.
const SENTENCE_STARTERS: &[&str] = &[
    "the", "a", "an", "then", "and", "but", "so", "when", "as", "after", "before", "there", "this",
    "that", "these", "those", "if", "while", "now", "later", "once", "we", "i", "you",
];

fn is_abbreviation(
    word: &str,
    next_char: Option<char>,
    text: &str,
    next: usize,
    pack: &LanguagePack,
) -> bool {
    if word.is_empty() {
        return false;
    }
    let mut chars = word.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        // A lone capital is an initial before another initial ("I. M. Vale"), and else unless it
        // is the pronoun "I" or the next word plainly starts a new sentence ("Plan B. Then ...").
        return c.is_uppercase()
            && (starts_initial(text, next) || c != 'I' && !starts_sentence(text, next, pack));
    }
    if pack
        .abbreviations
        .iter()
        .any(|abbr| abbr.eq_ignore_ascii_case(word))
    {
        return true;
    }
    pack.ambiguous_abbreviations
        .iter()
        .any(|abbr| abbr.eq_ignore_ascii_case(word))
        && next_char.is_some_and(|c| c.is_lowercase() || c.is_ascii_digit())
}

fn next_word_end(text: &str, from: usize) -> usize {
    text[from..]
        .find(|c: char| !c.is_whitespace())
        .map_or(text.len(), |i| from + i)
}

fn starts_initial(text: &str, from: usize) -> bool {
    let mut chars = text[from..].trim_start().chars();
    chars.next().is_some_and(char::is_uppercase) && chars.next() == Some('.')
}

fn starts_sentence(text: &str, from: usize, pack: &LanguagePack) -> bool {
    let Some(word) = text[from..].split_whitespace().next() else {
        return false;
    };
    let word = word
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_lowercase();
    SENTENCE_STARTERS.contains(&word.as_str()) || pack.pronouns.contains(&word.as_str())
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
            (
                "He shook for Tellson and Co.\n\n\"Can I help?\" asked Mr. Lorry.",
                vec![
                    "He shook for Tellson and Co.",
                    "\"Can I help?\" asked Mr. Lorry.",
                ],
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
            "I. M. Vale designed it.",
            "He moved to Ft. Worth.",
            "Vol. II opened.",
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
    fn ordinary_words_and_names_before_a_period_end_the_sentence() {
        for (input, expected) in [
            (
                "She said no. Bob left the room.",
                vec!["She said no.", "Bob left the room."],
            ),
            (
                "Alice kissed Max. Bob watched.",
                vec!["Alice kissed Max.", "Bob watched."],
            ),
            (
                "They called Ed. Nora answered.",
                vec!["They called Ed.", "Nora answered."],
            ),
            (
                "Marco came with Elena and I. We left at dawn.",
                vec!["Marco came with Elena and I.", "We left at dawn."],
            ),
            (
                "It was Plan B. Then she left.",
                vec!["It was Plan B.", "Then she left."],
            ),
        ] {
            assert_eq!(texts(input), expected, "{input:?}");
        }
        for input in [
            "See no. 5 for details.",
            "Read vol. 2 first.",
            "Smith et al. showed it.",
            "Then J. Morrow arrived.",
            "Elena met J. Morrow at dawn.",
        ] {
            assert_eq!(texts(input), vec![input], "{input:?}");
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
