use super::pack::{among, lists, LanguagePack, CARDINALS};

pub fn split_sentences<'t>(text: &'t str, pack: &LanguagePack) -> Vec<(&'t str, usize)> {
    let bytes = text.as_bytes();
    let mut sentences = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < text.len() {
        if bytes[i] == b'\n' {
            if let Some(next) = unpunctuated_break(text, i) {
                push_sentence(&mut sentences, text, start, i);
                start = next;
                i = next;
            } else {
                i += 1;
            }
            continue;
        }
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
    if at_end || blank_line_length(&text[next..]).is_some() && !closed_quote {
        return true;
    }

    if run == "." && !closed_quote {
        let preceding = preceding_word(text, run_start);
        let next_char = next_word_start(text, next);
        if is_abbreviation(preceding, next_char, text, next, pack)
            && !ends_after_abbreviation(text, run_start - preceding.len(), run_start, next, pack)
        {
            return false;
        }
    }

    // Keep a trailing reporting tag with the question or exclamation inside its quote.
    if closed_quote && run.contains(['?', '!']) && opens_named_tag(text, next, pack) {
        return false;
    }

    // Likewise a tag after a dash: “— Perché? — chiese Elena.”
    if pack.dash_dialogue && run.contains(['?', '!']) && opens_dash_tag(&text[next..]) {
        return false;
    }

    match next_word_start(text, next) {
        Some(c) => !c.is_lowercase(),
        None => true,
    }
}

fn opens_dash_tag(rest: &str) -> bool {
    rest.trim_start()
        .strip_prefix(['\u{2014}', '\u{2013}'])
        .is_some_and(|tag| tag.trim_start().starts_with(char::is_lowercase))
}

/// The length of leading whitespace that contains a blank line.
pub(super) fn blank_line_length(text: &str) -> Option<usize> {
    let gap = &text[..text.len() - text.trim_start().len()];
    (gap.bytes().filter(|&b| b == b'\n').count() >= 2).then_some(gap.len())
}

/// Whether whitespace and the marks in it include a blank line.
pub(super) fn holds_blank_line(gap: &str) -> bool {
    gap.split(|c: char| !c.is_whitespace())
        .any(|space| space.bytes().filter(|&b| b == b'\n').count() >= 2)
}

/// Where the next sentence starts when a blank line at `at` ends one without punctuation, as after
/// a heading or speech that breaks off. A lowercase word or a quotation continues the sentence.
fn unpunctuated_break(text: &str, at: usize) -> Option<usize> {
    let next = at + blank_line_length(&text[at..])?;
    let before = text[..at].trim_end();
    let spoken = before.trim_end_matches(['"', '\u{201D}']);
    let ended = before.ends_with(char::is_alphanumeric)
        || spoken.len() < before.len() && !spoken.trim_end().ends_with(',');
    (ended && text[next..].starts_with(|c: char| c.is_uppercase() || c.is_numeric()))
        .then_some(next)
}

const HEADINGS: &[&str] = &[
    "act", "book", "canto", "chapter", "episode", "epilogue", "part", "prologue", "scene",
    "section", "volume",
];
const ORDINALS: &[&str] = &[
    "first", "second", "third", "fourth", "fifth", "sixth", "last", "the",
];
const MAX_HEADING_WORDS: usize = 12;

/// Whether a sentence is a title line, whose capitals say nothing about names: alone between blank
/// lines, and either all capitals or numbered, as in “Chapter Two”, or the line under a number.
pub(super) fn is_heading(text: &str, sentence: &str, start: usize, pack: &LanguagePack) -> bool {
    // “CHAPTER 2. The Carpet-Bag.” is one title of two sentences.
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = text[line_start..].lines().next().unwrap_or("");
    if line.trim().len() > sentence.len() && !sentence.contains('\n') && is_numbered(line, pack) {
        let indent = line.len() - line.trim_start().len();
        return is_heading(text, line.trim(), line_start + indent, pack);
    }
    let before = &text[..start];
    let trimmed = before.trim_end();
    let after = &text[start + sentence.len()..];
    let words = sentence.split_whitespace().count();
    if sentence.contains(super::dialogue::quotes::is_speech_mark)
        || sentence.ends_with(['!', '?'])
        || words > MAX_HEADING_WORDS
    {
        return false;
    }
    let labelled = sentence
        .split_whitespace()
        .nth(1)
        .is_some_and(|number| number.ends_with(['.', ':']));
    let numbered =
        is_numbered(sentence, pack) && (words < 4 || labelled || !sentence.ends_with('.'));
    let opens_line = before[trimmed.len()..].contains('\n');
    let titles = opens_line
        && trimmed
            .rsplit('\n')
            .next()
            .is_some_and(|line| is_numbered(line, pack));
    let ends_line = after[..after.len() - after.trim_start().len()].contains('\n');
    if !(trimmed.is_empty() || blank_line_length(&before[trimmed.len()..]).is_some() || titles)
        || !(blank_line_length(after).is_some() || numbered && ends_line)
    {
        return false;
    }
    if !sentence.contains(char::is_lowercase) {
        return sentence.contains(char::is_uppercase);
    }
    numbered || titles && sentence.ends_with(char::is_alphanumeric)
}

/// Whether a word names a division of a book.
pub(super) fn is_section(word: &str, pack: &LanguagePack) -> bool {
    lists(HEADINGS, word) || lists(pack.section_words, word)
}

fn is_numbered(line: &str, pack: &LanguagePack) -> bool {
    let mut words = line
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()));
    words.next().is_some_and(|word| is_section(word, pack))
        && words.next().map_or(true, |word| {
            word.starts_with(char::is_numeric)
                || word.bytes().all(|b| b"IVXLCDM".contains(&b))
                || [CARDINALS, ORDINALS]
                    .iter()
                    .any(|list| lists(list, word.split('-').next().unwrap_or(word)))
        })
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

/// Whether the period of the abbreviation or initial at `start..end` also ends a sentence, judged
/// by the next word: “So do I. He left” but “I. M. Pei”, “etc. Elena left” but “Mr. Vale”.
fn ends_after_abbreviation(
    text: &str,
    start: usize,
    end: usize,
    next: usize,
    pack: &LanguagePack,
) -> bool {
    let abbreviation = &text[start..end];
    let rest = text[next..].trim_start();
    let word = &rest[..rest
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(rest.len())];
    if !word.starts_with(char::is_uppercase)
        || word.chars().count() == 1 && rest[word.len()..].starts_with('.')
        || lists(pack.honorifics, abbreviation)
    {
        return false;
    }
    if abbreviation == "I" {
        let before = text[..start].trim_end();
        return before.ends_with(|c: char| c.is_alphabetic() || c == ',')
            && !holds_blank_line(&text[before.len()..start]);
    }
    if lists(pack.function_words, word)
        || lists(pack.pronouns, word)
        || lists(pack.deictic_pronouns, word)
        || lists(pack.determiners, word) && !among(&["v", "vs"], abbreviation)
    {
        return true;
    }
    const FINAL: &[&str] = &["al", "corp", "ed", "etc", "inc", "jr", "ltd", "max"];
    const COUNTED: &[&str] = &["fig", "no", "pp", "vol"];
    lists(FINAL, abbreviation)
        || lists(COUNTED, abbreviation) && !word.bytes().all(|b| b"IVXLCDM".contains(&b))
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
                "CHAPTER ONE\n\nTHE CROWN\n\nElena left.",
                vec!["CHAPTER ONE", "THE CROWN", "Elena left."],
            ),
            ("So do I. He left.", vec!["So do I.", "He left."]),
            ("They met I. M. Pei.", vec!["They met I. M. Pei."]),
            (
                "They slept, ate, etc. Elena left.",
                vec!["They slept, ate, etc.", "Elena left."],
            ),
            ("See No. 3 there.", vec!["See No. 3 there."]),
            ("No. Elena left.", vec!["No.", "Elena left."]),
            ("By door B. They left.", vec!["By door B.", "They left."]),
            (
                "CHAPTER I.\n\nElena left.",
                vec!["CHAPTER I.", "Elena left."],
            ),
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
            "She met the\n\nold man.",
            "Elena said\n\n\"Hello.\"",
            "It cost 3.5 credits.",
            "\"Who are you?\" she asked.",
            "He turned—she was gone.",
            "Elena went home",
        ] {
            assert_eq!(texts(input), vec![input]);
        }
    }

    #[test]
    fn tells_headings_from_prose() {
        for (line, heading) in [
            ("CHAPTER ONE", true),
            ("THE CROWN AND THE ASH", true),
            ("Chapter 12", true),
            ("Part the First", true),
            ("Book II: The Return", true),
            ("Prologue", true),
            ("Part of him wanted to leave.", false),
            ("Book lovers rejoiced.", false),
            ("STOP!", false),
            ("\u{201C}NO\u{201D}", false),
            ("Elena left.", false),
        ] {
            let text = format!("He slept.\n\n{line}\n\nHe woke.");
            let start = text.find(line).unwrap();
            assert_eq!(
                super::is_heading(&text, line, start, &ENGLISH),
                heading,
                "{line:?}"
            );
        }
        assert!(!super::is_heading("ELENA", "ELENA", 0, &ENGLISH));
        assert!(!super::is_heading("ELENA\nNo.", "ELENA", 0, &ENGLISH));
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
