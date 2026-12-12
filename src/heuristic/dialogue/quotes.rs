#[derive(Debug, Default, Clone)]
pub struct QuoteMap {
    /// Byte ranges `[open, close)` of spoken text, quote marks included.
    ranges: Vec<(usize, usize)>,
    pub open_at_end: bool,
    /// The quote still open at the end began with a curly single mark.
    /// The mark that opened the quote left open at the end.
    pub opener_at_end: Option<char>,
}

const OPENERS: [char; 5] = ['\u{201C}', '\u{201E}', '\u{00AB}', '\u{00BB}', '\u{300C}'];
const REVERSED_OPENER: char = '\u{00BB}';
const SINGLE_OPENER: char = '\u{2018}';
const CLOSERS: [char; 3] = ['\u{201D}', '\u{00BB}', '\u{300D}'];
const SINGLE_CLOSER: char = '\u{2019}';

pub fn is_quote_mark(c: char) -> bool {
    c == '"' || OPENERS.contains(&c) || CLOSERS.contains(&c)
}

/// A mark that can open speech, including the curly single quote that a nested quotation also uses.
pub fn is_speech_mark(c: char) -> bool {
    c == SINGLE_OPENER || is_quote_mark(c)
}

const REPORTING: [&str; 8] = [
    "said",
    "says",
    "asked",
    "replied",
    "cried",
    "whispered",
    "shouted",
    "answered",
];

/// A single-quoted phrase is speech after punctuation, a dash, a line start or a reporting verb;
/// after any other word it is a title or scare quote.
fn opens_speech(before: &str) -> bool {
    let before = before.trim_end();
    match before.chars().last() {
        None => true,
        Some(c) if !c.is_alphanumeric() => true,
        _ => before
            .rsplit(|c: char| !c.is_alphabetic())
            .next()
            .is_some_and(|w| REPORTING.contains(&w.to_lowercase().as_str())),
    }
}

/// Whether `c` closes a quote begun by `opener`: `„` closes with either curly double mark and `»` with `«`.
fn closes(opener: char, c: char) -> bool {
    match opener {
        '\u{201E}' => c == '\u{201C}' || c == '\u{201D}',
        REVERSED_OPENER => c == '\u{00AB}',
        _ => CLOSERS.contains(&c),
    }
}

impl QuoteMap {
    pub(crate) fn ranges(&self) -> &[(usize, usize)] {
        &self.ranges
    }

    #[cfg(test)]
    pub fn scan(text: &str, open: bool) -> Self {
        Self::scan_carrying(text, open.then_some('\u{201C}'))
    }

    /// `carried` is the opening mark of a quote the previous sentence left open.
    pub fn scan_carrying(text: &str, carried: Option<char>) -> Self {
        let mut ranges = Vec::new();
        // Where the open quote starts and the mark that opened it.
        let mut open = carried.map(|opener| (0usize, opener));
        let mut nested = 0usize;

        let mut chars = text.char_indices().peekable();
        let mut before = None::<char>;
        while let Some((pos, c)) = chars.next() {
            let after = chars.peek().map(|&(_, n)| n);
            let apostrophe = before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(char::is_alphanumeric);
            before = Some(c);
            if c == SINGLE_CLOSER {
                if apostrophe || !open.is_some_and(|(_, opener)| opener == SINGLE_OPENER) {
                    continue;
                }
                // A plural possessive (`James’ bags`) shares the mark with the closing quote after it.
                let possessive = text[..pos].ends_with('s')
                    && after.is_some_and(char::is_whitespace)
                    && text[pos + c.len_utf8()..]
                        .split('\n')
                        .next()
                        .is_some_and(|rest| rest.contains(SINGLE_CLOSER));
                if possessive {
                    continue;
                }
                if nested > 0 {
                    nested -= 1;
                } else if let Some((from, _)) = open.take() {
                    ranges.push((from, pos + c.len_utf8()));
                }
            } else if c == SINGLE_OPENER {
                match open {
                    None if opens_speech(&text[..pos]) => open = Some((pos, c)),
                    Some((_, SINGLE_OPENER)) => nested += 1,
                    _ => {}
                }
            } else if c == '"' {
                match open.take() {
                    Some((from, _)) => ranges.push((from, pos + 1)),
                    None => open = Some((pos, c)),
                }
                nested = 0;
            } else if let Some((from, opener)) = open {
                if closes(opener, c) {
                    ranges.push((from, pos + c.len_utf8()));
                    open = None;
                    nested = 0;
                }
            } else if OPENERS.contains(&c) {
                open = Some((pos, c));
                nested = 0;
            }
        }

        if let Some((from, _)) = open {
            ranges.push((from, text.len()));
        }
        Self {
            ranges,
            open_at_end: open.is_some(),
            opener_at_end: open.map(|(_, opener)| opener),
        }
    }

    /// The ranges are sorted and disjoint, so the only candidate is the last one starting at or before `pos`.
    pub fn range_at(&self, pos: usize) -> Option<(usize, usize)> {
        let after = self.ranges.partition_point(|&(a, _)| a <= pos);
        after
            .checked_sub(1)
            .map(|i| self.ranges[i])
            .filter(|&(_, b)| pos < b)
    }

    pub fn inside(&self, pos: usize) -> bool {
        self.range_at(pos).is_some()
    }

    // Reject spans crossing any quotation mark, even when both endpoints are on the same side.
    pub fn contains_span(&self, text: &str, start: usize, end: usize) -> bool {
        if end <= start {
            return true;
        }
        let first = self.inside(start);
        let last = self.inside(end - 1);
        first == last && !text[start..end].chars().any(is_quote_mark)
    }
}

#[cfg(test)]
mod tests {
    use super::QuoteMap;

    #[test]
    fn marks_speech_and_carries_state_across_a_split() {
        let text = "\"Marco left,\" Nora says.";
        let map = QuoteMap::scan(text, false);
        assert!(map.inside(2));
        assert!(!map.inside(text.find("Nora").unwrap()));
        assert!(!map.open_at_end);

        let open = QuoteMap::scan("\"I know.", false);
        assert!(open.open_at_end);
        let rest = QuoteMap::scan("You don't.\" she says.", open.open_at_end);
        assert!(rest.inside(0));
        assert!(!rest.inside(rest_pos("she")));
    }

    #[test]
    fn pairs_quotes_by_opener_kind() {
        for (text, spoken, narration) in [
            (
                "\u{201E}Hallo\u{201C}, sagte er. He left.",
                "Hallo",
                "sagte",
            ),
            (
                "\u{00BB}Hallo\u{00AB}, sagte er. He left.",
                "Hallo",
                "sagte",
            ),
            (
                "\u{00AB}Hallo\u{00BB}, sagte er. He left.",
                "Hallo",
                "sagte",
            ),
            ("\u{201C}Hello,\u{201D} he said. He left.", "Hello", "said"),
        ] {
            let map = QuoteMap::scan(text, false);
            assert!(!map.open_at_end, "{text}");
            assert!(map.inside(text.find(spoken).unwrap()), "{text}");
            assert!(!map.inside(text.find(narration).unwrap()), "{text}");
            assert!(!map.inside(text.find("left").unwrap()), "{text}");
        }
    }

    #[test]
    fn a_carried_quote_closes_with_the_mark_of_its_opener() {
        for (first, second) in [
            ("\u{00BB}Er kam.", "Sie ging.\u{00AB} Dann lief Nora."),
            ("\u{201E}Er kam.", "Sie ging.\u{201C} Dann lief Nora."),
            ("\u{00AB}Er kam.", "Sie ging.\u{00BB} Dann lief Nora."),
            ("\u{201C}He came.", "She left.\u{201D} Then Nora ran."),
            ("\"He came.", "She left.\" Then Nora ran."),
        ] {
            let opened = QuoteMap::scan(first, false);
            assert!(opened.open_at_end, "{first}");
            let map = QuoteMap::scan_carrying(second, opened.opener_at_end);
            assert!(map.inside(0), "{second}");
            assert!(!map.open_at_end, "{second}");
            assert!(!map.inside(second.find("Nora").unwrap()), "{second}");
        }
    }

    fn rest_pos(word: &str) -> usize {
        "You don't.\" she says.".find(word).unwrap()
    }

    #[test]
    fn a_span_across_a_mark_is_not_contained() {
        let text = "\"Papa's stuck at work,\" Nora says.";
        let map = QuoteMap::scan(text, false);
        assert!(!map.contains_span(text, 1, text.find("Nora").unwrap() + 4));
        assert!(map.contains_span(text, 1, 5));
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::QuoteMap;

    fn naive(map: &QuoteMap, pos: usize) -> Option<(usize, usize)> {
        map.ranges()
            .iter()
            .copied()
            .find(|&(a, b)| a <= pos && pos < b)
    }

    #[test]
    fn lookups_match_a_linear_scan_at_every_position() {
        let texts = [
            "",
            "\"",
            "\"a\"",
            "\"a\"\"b\"",
            "x \"a\" y \"b\" z \"c",
            "\u{201C}ab\u{201D} \u{2018}cd\u{2019} \u{00AB}e\u{00BB}\u{300C}\u{300D}",
            "He said \"one\" and \u{2018}two, then \"three\"\u{2019} done \"four.",
            "a \"b \"c\" d \"e\"",
        ];
        for text in texts {
            for open in [false, true] {
                let map = QuoteMap::scan(text, open);
                for pos in 0..=text.len() + 2 {
                    assert_eq!(
                        map.range_at(pos),
                        naive(&map, pos),
                        "{text:?} open={open} at {pos}"
                    );
                    assert_eq!(map.inside(pos), naive(&map, pos).is_some());
                }
            }
        }
    }

    #[test]
    fn range_edges_are_start_inclusive_and_end_exclusive() {
        let map = QuoteMap::scan("ab \"cd\" ef \"gh\" ij", false);
        for &(a, b) in map.ranges() {
            assert!(map.inside(a) && map.inside(b - 1));
            assert!(!map.inside(b) && (a == 0 || !map.inside(a - 1)));
        }
    }
}

#[cfg(test)]
mod single_quote_tests {
    use super::QuoteMap;

    #[test]
    fn curly_single_quotes_mark_speech_but_apostrophes_do_not() {
        let text = "I said it\u{2019}s fine, \u{2018}Don\u{2019}t go,\u{2019} cried Ana.";
        let map = QuoteMap::scan(text, false);
        let open = text.find('\u{2018}').unwrap();
        assert!(map.inside(open + 3));
        assert!(!map.inside(text.find("cried").unwrap()));
        assert!(!map.inside(text.find("it").unwrap()));
        assert!(!map.open_at_end);
    }

    #[test]
    fn a_single_quoted_title_is_not_speech() {
        let text = "Ana called \u{2018}Indian Summer\u{2019} her best book. \u{2018}Why?\u{2019} she said.";
        let map = QuoteMap::scan(text, false);
        assert!(!map.inside(text.find("Indian").unwrap()));
        assert!(map.inside(text.find("Why").unwrap()));
    }

    #[test]
    fn a_quote_carried_in_from_a_double_mark_is_not_closed_by_a_possessive() {
        let text = "the Coles\u{2019} dinner was long.\u{201D} she said.";
        let map = QuoteMap::scan_carrying(text, Some('\u{201C}'));
        assert!(map.inside(text.find("dinner").unwrap()));
        assert!(!map.inside(text.find("she").unwrap()));
    }

    #[test]
    fn a_nested_single_quote_does_not_end_the_double_quote() {
        let text = "\u{201C}He said \u{2018}go\u{2019} and left,\u{201D} said Ana.";
        let map = QuoteMap::scan(text, false);
        assert!(map.inside(text.find("left").unwrap()));
        assert!(!map.inside(text.find("Ana").unwrap()));
    }
}
