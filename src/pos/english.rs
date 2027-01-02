//! English tags from a hand-written lexicon (`english.lex`), suffix rules for words it lacks, and
//! context rules that read the neighbouring tags within one sentence.

use super::{PosSpan, Upos};
use crate::heuristic::pack::ENGLISH;
use crate::heuristic::segment::split_sentences;
use crate::text::LetterRuns;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

/// A set of tags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tags(u32);

impl Tags {
    fn of(upos: Upos) -> Self {
        Tags(1 << upos as u32)
    }

    fn has(self, upos: Upos) -> bool {
        self.0 & Self::of(upos).0 != 0
    }

    fn with(self, upos: Upos) -> Self {
        Tags(self.0 | Self::of(upos).0)
    }

    fn single(self) -> bool {
        self.0.count_ones() == 1
    }
}

const BASE: u16 = 1;
const PAST: u16 = 1 << 1;
const PARTICIPLE: u16 = 1 << 2;
const ING: u16 = 1 << 3;
const THIRD: u16 = 1 << 4;
const PLURAL: u16 = 1 << 5;
const DEGREE: u16 = 1 << 6;
const KEEP_CAP: u16 = 1 << 7;

/// What the lexicon, or the rules for a word it lacks, say a word can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    tags: Tags,
    default: Upos,
    forms: u16,
}

impl Entry {
    fn only(upos: Upos) -> Self {
        Entry {
            tags: Tags::of(upos),
            default: upos,
            forms: 0,
        }
    }

    fn new(default: Upos, others: &[Upos], forms: u16) -> Self {
        let tags = others
            .iter()
            .fold(Tags::of(default), |tags, &t| tags.with(t));
        Entry {
            tags,
            default,
            forms,
        }
    }
}

type Lexicon = HashMap<&'static str, Entry>;

/// Parses `english.lex`, returning the entries and a description of each malformed line.
fn parse(source: &'static str) -> (Lexicon, Vec<String>) {
    let mut lexicon = Lexicon::new();
    let mut problems = Vec::new();
    let mut class: Option<Entry> = None;
    for (number, line) in source.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(header) = line.strip_prefix('@') {
            class = header_entry(header);
            if class.is_none() {
                problems.push(format!("line {}: bad header {line:?}", number + 1));
            }
            continue;
        }
        let Some(entry) = class else {
            problems.push(format!("line {}: words before any header", number + 1));
            continue;
        };
        for word in line.split_whitespace() {
            if word != word.to_lowercase() || word.contains('\u{2019}') {
                problems.push(format!(
                    "line {}: {word:?} is not lowercase ASCII",
                    number + 1
                ));
            }
            if lexicon.insert(word, entry).is_some() {
                problems.push(format!("line {}: {word:?} listed twice", number + 1));
            }
        }
    }
    (lexicon, problems)
}

fn header_entry(header: &str) -> Option<Entry> {
    let (tags, flags) = match header.split_once(':') {
        Some((tags, flags)) => (tags, flags.trim()),
        None => (header, ""),
    };
    let tags: Vec<Upos> = tags
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let (&default, others) = tags.split_first()?;
    let mut forms = 0;
    for flag in flags.chars() {
        forms |= match flag {
            'B' => BASE,
            'P' => PAST,
            'N' => PARTICIPLE,
            'G' => ING,
            'S' => THIRD,
            'L' => PLURAL,
            'D' => DEGREE,
            'C' => KEEP_CAP,
            _ => return None,
        };
    }
    let mut entry = Entry::new(default, others, forms);
    if entry.tags.has(Upos::Verb) && forms & (BASE | PAST | PARTICIPLE | ING | THIRD) == 0 {
        entry.forms |= BASE;
    }
    Some(entry)
}

fn lexicon() -> &'static Lexicon {
    static LEXICON: OnceLock<Lexicon> = OnceLock::new();
    LEXICON.get_or_init(|| parse(include_str!("english.lex")).0)
}

/// Looks `word` up, then its stem for a regular inflection. `word` is lowercase.
fn analyze(word: &str) -> Option<Entry> {
    let lexicon = lexicon();
    if let Some(&entry) = lexicon.get(word) {
        return Some(entry);
    }
    let stem = |suffix: &str, add: &str| -> Option<Entry> {
        let base = word.strip_suffix(suffix)?;
        if base.chars().count() < 2 {
            return None;
        }
        lexicon.get(format!("{base}{add}").as_str()).copied()
    };
    let undoubled = |suffix: &str| -> Option<Entry> {
        let base = word.strip_suffix(suffix)?;
        let mut chars = base.chars().rev();
        let (last, before) = (chars.next()?, chars.next()?);
        if last != before || !last.is_ascii_alphabetic() || "aeiou".contains(last) {
            return None;
        }
        lexicon.get(&base[..base.len() - 1]).copied()
    };
    let verbal = |entry: Entry| entry.tags.has(Upos::Verb) && entry.forms & BASE != 0;

    if word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("us") {
        for found in [stem("s", ""), stem("es", ""), stem("ies", "y")]
            .into_iter()
            .flatten()
        {
            let mut tags = Tags::default();
            let mut forms = 0;
            if found.tags.has(Upos::Noun) {
                tags = tags.with(Upos::Noun);
                forms |= PLURAL;
            }
            if verbal(found) {
                tags = tags.with(Upos::Verb);
                forms |= THIRD;
            }
            if tags != Tags::default() {
                let default = if found.default == Upos::Verb || !tags.has(Upos::Noun) {
                    Upos::Verb
                } else {
                    Upos::Noun
                };
                return Some(Entry {
                    tags,
                    default,
                    forms,
                });
            }
        }
    }
    if word.ends_with("ed") {
        let found = [
            stem("d", ""),
            stem("ed", ""),
            undoubled("ed"),
            stem("ied", "y"),
        ];
        for found in found.into_iter().flatten() {
            if verbal(found) {
                return Some(Entry::new(Upos::Verb, &[Upos::Adj], PAST | PARTICIPLE));
            }
            if found.tags.has(Upos::Noun) {
                return Some(Entry::new(Upos::Adj, &[Upos::Verb], PAST | PARTICIPLE));
            }
        }
    }
    if word.ends_with("ing") {
        let found = [
            stem("ing", ""),
            stem("ing", "e"),
            undoubled("ing"),
            stem("ying", "ie"),
        ];
        if found.into_iter().flatten().any(verbal) {
            return Some(Entry::new(Upos::Verb, &[Upos::Noun, Upos::Adj], ING));
        }
    }
    for (suffix, y) in [("er", "ier"), ("est", "iest")] {
        if !word.ends_with(suffix) {
            continue;
        }
        let short = &suffix[1..];
        let found = [
            stem(suffix, ""),
            stem(short, ""),
            undoubled(suffix),
            stem(y, "y"),
        ];
        for found in found.into_iter().flatten() {
            if found.tags.has(Upos::Adj) {
                let mut entry = Entry::new(Upos::Adj, &[], DEGREE);
                if found.tags.has(Upos::Adv) {
                    entry.tags = entry.tags.with(Upos::Adv);
                }
                return Some(entry);
            }
            if suffix == "er" && verbal(found) {
                return Some(Entry::only(Upos::Noun));
            }
        }
    }
    if word.ends_with("ly") {
        let found = [
            stem("ly", ""),
            stem("ily", "y"),
            stem("ly", "le"),
            stem("ally", ""),
            stem("ly", "e"),
            stem("ly", "l"),
        ];
        if found
            .into_iter()
            .flatten()
            .any(|found| found.tags.has(Upos::Adj))
        {
            return Some(Entry::only(Upos::Adv));
        }
    }
    None
}

/// Tags for a lowercase word neither the lexicon nor a stem knows, from its ending.
fn guess(word: &str) -> Entry {
    let length = word.chars().count();
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| word.ends_with(s));
    if let Some((_, last)) = word.rsplit_once('-') {
        let parts_are_numbers = word
            .split('-')
            .all(|part| lexicon().get(part).is_some_and(|e| e.default == Upos::Num));
        if parts_are_numbers {
            return Entry::only(Upos::Num);
        }
        let head = analyze(last).unwrap_or_else(|| guess(last));
        let mut entry = head;
        entry.tags = entry.tags.with(Upos::Adj);
        if !matches!(
            entry.default,
            Upos::Noun | Upos::Verb | Upos::Adj | Upos::Adv
        ) {
            entry.default = Upos::Noun;
            entry.tags = entry.tags.with(Upos::Noun);
        }
        return entry;
    }
    if length > 4 && ends(&["ly"]) {
        return Entry::only(Upos::Adv);
    }
    if ends(&[
        "ness", "ment", "tion", "sion", "ity", "ance", "ence", "ship", "hood", "dom", "ism", "ist",
        "ery",
    ]) && length > 5
    {
        return Entry::only(Upos::Noun);
    }
    if ends(&[
        "ous", "ful", "less", "ive", "able", "ible", "ical", "tial", "cial", "ual", "ish",
    ]) && length > 5
        || ends(&["ic"]) && length > 6
    {
        return Entry::new(Upos::Adj, &[Upos::Noun], 0);
    }
    if ends(&["ing"]) && length > 5 {
        return Entry::new(Upos::Verb, &[Upos::Noun, Upos::Adj], ING);
    }
    if ends(&["ed"]) && !ends(&["eed"]) && length > 4 {
        return Entry::new(Upos::Verb, &[Upos::Adj], PAST | PARTICIPLE);
    }
    if ends(&["s"]) && !ends(&["ss", "us", "is"]) && length > 3 {
        return Entry {
            tags: Tags::of(Upos::Noun),
            default: Upos::Noun,
            forms: PLURAL,
        };
    }
    if ends(&["y"]) && length > 3 {
        return Entry::new(Upos::Noun, &[Upos::Adj], 0);
    }
    Entry::new(Upos::Noun, &[Upos::Verb], BASE)
}

/// A plural that is not a name: `Lanterns`, `Gulls`, but not `Thomas`, `James` or `Boris`.
fn plural(word: &str) -> bool {
    let mut chars = word.chars().rev();
    chars.next() == Some('s')
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() && !"aeiousy".contains(c))
        && word.chars().count() > 3
}

/// Endings strong enough to call a capitalized sentence-opening word a common word, not a name.
fn common_ending(word: &str) -> bool {
    let length = word.chars().count();
    [
        "ness", "ment", "tion", "sion", "ity", "ance", "ence", "ship", "hood", "ism", "ous", "ful",
        "less", "ive", "able", "ible", "ical",
    ]
    .iter()
    .any(|s| word.ends_with(s))
        && length > 5
        || word.ends_with("ly") && length >= 8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Number,
    Punct,
    Symbol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Lower,
    /// First letter uppercase, and not every letter.
    Title,
    /// Every letter uppercase, at least two letters.
    Upper,
    None,
}

fn case_of(word: &str) -> Case {
    let mut letters = word.chars().filter(|c| c.is_alphabetic());
    let Some(first) = letters.next() else {
        return Case::None;
    };
    if !first.is_uppercase() {
        return Case::Lower;
    }
    let mut rest = letters.peekable();
    if rest.peek().is_some() && rest.all(|c| !c.is_lowercase()) {
        Case::Upper
    } else {
        Case::Title
    }
}

struct Token<'a> {
    start: usize,
    end: usize,
    /// Lowercase, with typographic apostrophes as `'`.
    lower: Cow<'a, str>,
    kind: Kind,
    case: Case,
    /// At a sentence start or after an opening quote or bracket, where a capital says nothing.
    initial: bool,
    sentence_end: bool,
    tags: Tags,
    default: Upos,
    forms: u16,
    tag: Upos,
}

impl<'a> Token<'a> {
    fn new(surface: &str, start: usize, kind: Kind, lower: Cow<'a, str>) -> Self {
        Self {
            start,
            end: start + surface.len(),
            lower,
            kind,
            case: case_of(surface),
            initial: false,
            sentence_end: false,
            tags: Tags::default(),
            default: Upos::X,
            forms: 0,
            tag: Upos::X,
        }
    }
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{02BC}')
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2011}')
}

/// Combining marks, joiners, variation selectors, skin tones and emoji tags: they belong to the
/// character before them.
fn is_extend(c: char) -> bool {
    matches!(
        c as u32,
        0x300..=0x36F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
            | 0x200C
            | 0x200D
            | 0xFE00..=0xFE0F
            | 0x1F3FB..=0x1F3FF
            | 0xE0020..=0xE007F
    )
}

fn is_regional_indicator(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

/// Punctuation as opposed to symbols, approximating Unicode's `P*` categories.
fn is_punctuation(c: char) -> bool {
    if c.is_ascii() {
        return matches!(
            c,
            '!' | '"'
                | '\''
                | '('
                | ')'
                | ','
                | '-'
                | '.'
                | '/'
                | ':'
                | ';'
                | '?'
                | '['
                | '\\'
                | ']'
                | '_'
                | '{'
                | '}'
                | '*'
        );
    }
    matches!(
        c as u32,
        0xA1 | 0xA7
            | 0xAB
            | 0xB6
            | 0xB7
            | 0xBB
            | 0xBF
            | 0x2010..=0x2027
            | 0x2030..=0x205E
            | 0x2E00..=0x2E7F
            | 0x3001..=0x3003
            | 0x3008..=0x3011
            | 0x3014..=0x301F
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE4F
            | 0xFE50..=0xFE6B
            | 0xFF01..=0xFF03
            | 0xFF05..=0xFF0A
            | 0xFF0C..=0xFF0F
            | 0xFF1A..=0xFF1B
            | 0xFF1F..=0xFF20
            | 0xFF3B..=0xFF3D
            | 0xFF3F
            | 0xFF5B
            | 0xFF5D
            | 0xFF5F..=0xFF65
    )
}

fn opens(c: char) -> bool {
    matches!(
        c,
        '“' | '‘' | '«' | '‹' | '„' | '‚' | '(' | '[' | '{' | '「' | '『'
    )
}

/// Words written with a leading apostrophe.
const APOSTROPHE_WORDS: [&str; 5] = ["em", "cause", "til", "bout", "round"];

/// Clitics split from the word before them, as Universal Dependencies English does.
const CLITICS: [&str; 7] = ["n't", "'s", "'d", "'m", "'re", "'ve", "'ll"];

fn normalize(surface: &str) -> Cow<'_, str> {
    if surface.is_ascii() {
        return if surface.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(surface.to_ascii_lowercase())
        } else {
            Cow::Borrowed(surface)
        };
    }
    Cow::Owned(
        surface
            .chars()
            .map(|c| if is_apostrophe(c) { '\'' } else { c })
            .flat_map(char::to_lowercase)
            .collect(),
    )
}

/// Splits one sentence into tokens, with offsets relative to the whole text.
fn tokenize<'a>(
    sentence: &'a str,
    offset: usize,
    out: &mut Vec<Token<'a>>,
    hints: &mut LetterRuns<'_>,
) {
    let first = out.len();
    let mut at = 0;
    while let Some(c) = sentence[at..].chars().next() {
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        let start = at;
        if c.is_alphanumeric() {
            let seed = hints
                .end_at(offset + start)
                .filter(|&end| end <= offset + sentence.len())
                .map_or(start, |end| end - offset);
            let end = word_end(sentence, start, seed);
            let end = attach_period(sentence, start, end);
            let end = attach_dropped_g(sentence, start, end);
            let kind = if c.is_numeric() {
                Kind::Number
            } else {
                Kind::Word
            };
            split_clitics(&sentence[start..end], offset + start, kind, out);
            at = end;
            continue;
        }
        if is_apostrophe(c) {
            let after = &sentence[at + c.len_utf8()..];
            let word = APOSTROPHE_WORDS.iter().find(|w| {
                after.starts_with(*w)
                    && !after[w.len()..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric)
            });
            if let Some(word) = word {
                at += c.len_utf8() + word.len();
                let surface = &sentence[start..at];
                out.push(Token::new(
                    surface,
                    offset + start,
                    Kind::Word,
                    normalize(surface),
                ));
                continue;
            }
        }
        at += c.len_utf8();
        if matches!(c, '.' | '-' | '!' | '?' | '*' | '=' | '~' | '_') {
            while sentence[at..].starts_with(c) {
                at += c.len_utf8();
            }
        }
        if is_regional_indicator(c) {
            if let Some(next) = sentence[at..]
                .chars()
                .next()
                .filter(|&n| is_regional_indicator(n))
            {
                at += next.len_utf8();
            }
        }
        while let Some(next) = sentence[at..].chars().next().filter(|&n| is_extend(n)) {
            at += next.len_utf8();
            if next == '\u{200D}' {
                if let Some(joined) = sentence[at..]
                    .chars()
                    .next()
                    .filter(|j| !j.is_whitespace() && !j.is_alphanumeric())
                {
                    at += joined.len_utf8();
                }
            }
        }
        let kind = if is_punctuation(c) {
            Kind::Punct
        } else {
            Kind::Symbol
        };
        let surface = &sentence[start..at];
        out.push(Token::new(
            surface,
            offset + start,
            kind,
            normalize(surface),
        ));
    }

    let mut first_word = true;
    let mut initial = true;
    for token in &mut out[first..] {
        token.initial = initial;
        first_word &= matches!(token.kind, Kind::Punct | Kind::Symbol);
        let start = token.start - offset;
        let surface = &sentence[start..token.end - offset];
        initial = first_word
            || surface.chars().next().is_some_and(opens)
            || surface == ":"
            || surface.ends_with(['—', '–'])
            || matches!(surface, "\"" | "'") && opens_straight(sentence, start);
    }
    if let Some(last) = out[first..].last_mut() {
        last.sentence_end = true;
    }
}

/// Whether a straight quote at `at` opens a quotation: nothing but space or an opening mark before it.
fn opens_straight(sentence: &str, at: usize) -> bool {
    sentence[..at]
        .chars()
        .next_back()
        .map_or(true, |c| c.is_whitespace() || opens(c))
}

/// The end of the word starting at `start`: letters and digits, the marks that extend them, and
/// apostrophes, hyphens and number separators between them.
fn word_end(sentence: &str, start: usize, mut end: usize) -> usize {
    let seed = &sentence[start..end];
    let mut previous = seed.chars().next_back();
    // Only one-letter segments can continue through an initialism's period.
    let mut segment = seed.chars().take(2).count();
    loop {
        let mut chars = sentence[end..].chars();
        let Some(c) = chars.next() else { break };
        if c.is_alphanumeric() || is_extend(c) {
            end += c.len_utf8();
            if c.is_alphanumeric() {
                segment += 1;
            }
            previous = Some(c);
            continue;
        }
        let (Some(before), Some(after)) = (previous, chars.next()) else {
            break;
        };
        let joins = if is_apostrophe(c) {
            before.is_alphabetic() && after.is_alphabetic()
        } else if is_hyphen(c) {
            before.is_alphanumeric() && after.is_alphanumeric()
        } else if matches!(c, ',' | ':') {
            before.is_ascii_digit() && after.is_ascii_digit()
        } else if c == '.' {
            before.is_ascii_digit() && after.is_ascii_digit()
                || before.is_alphabetic()
                    && after.is_alphabetic()
                    && segment == 1
                    && chars.next().map_or(true, |c| !c.is_alphanumeric())
        } else {
            false
        };
        if !joins {
            break;
        }
        if c == '.' {
            segment = 0;
        }
        end += c.len_utf8();
    }
    end
}

/// Keeps the period of an abbreviation, an initialism or an initial with the word.
fn attach_period(sentence: &str, start: usize, end: usize) -> usize {
    if !sentence[end..].starts_with('.') || sentence[end..].starts_with("..") {
        return end;
    }
    let word = &sentence[start..end];
    let abbreviation = ENGLISH
        .abbreviations
        .iter()
        .any(|a| a.eq_ignore_ascii_case(word));
    let initialism = word.contains('.');
    let mut chars = word.chars();
    let initial = matches!((chars.next(), chars.next()), (Some(c), None) if c.is_uppercase())
        && !sentence[end + 1..].trim().is_empty();
    if abbreviation || initialism || initial {
        end + 1
    } else {
        end
    }
}

/// Keeps the apostrophe of a dropped g, as in `nothin'` or `goin'`, with the word.
fn attach_dropped_g(sentence: &str, start: usize, end: usize) -> usize {
    let word = &sentence[start..end];
    let Some(apostrophe) = sentence[end..].chars().next().filter(|&c| is_apostrophe(c)) else {
        return end;
    };
    let after = end + apostrophe.len_utf8();
    if sentence[after..]
        .chars()
        .next()
        .is_some_and(char::is_alphanumeric)
    {
        return end;
    }
    let mut full = word.to_lowercase();
    if full.len() < 4 || !full.ends_with("in") {
        return end;
    }
    full.push('g');
    if analyze(&full).is_some_and(|e| e.forms & ING != 0 || e.default == Upos::Pron) {
        after
    } else {
        end
    }
}

fn clitic(word: &str) -> Option<&'static str> {
    match word {
        "cannot" => Some("not"),
        "gonna" | "wanna" => Some("na"),
        "gotta" => Some("ta"),
        _ => CLITICS
            .iter()
            .copied()
            .find(|&c| word.len() > c.len() && word.ends_with(c)),
    }
}

/// Splits `n't`, `'s`, `'ll` and the like from a word, and `cannot`, `gonna`, `wanna` and `gotta`
/// into two words, as Universal Dependencies English does.
fn split_clitics<'a>(mut head: &'a str, start: usize, kind: Kind, out: &mut Vec<Token<'a>>) {
    let mut lower = normalize(head);
    let first = out.len();
    while let Some(suffix) = clitic(&lower) {
        // The normalized suffix is ASCII, but the original apostrophe can span several bytes.
        let Some((at, _)) = head.char_indices().rev().nth(suffix.len() - 1) else {
            break;
        };
        out.push(Token::new(
            &head[at..],
            start + at,
            Kind::Word,
            Cow::Borrowed(suffix),
        ));
        head = &head[..at];
        let len = lower.len() - suffix.len();
        match &mut lower {
            Cow::Borrowed(s) => *s = &s[..len],
            Cow::Owned(s) => s.truncate(len),
        }
    }
    out.push(Token::new(head, start, kind, lower));
    out[first..].reverse();
}

/// How often a word is written in lowercase, and capitalized away from a sentence start.
#[derive(Debug, Clone, Copy, Default)]
struct Uses {
    lowercase: u32,
    capitalized: u32,
}

fn lexical(token: &Token, uses: &HashMap<Cow<'_, str>, Uses>) -> Entry {
    let word = token.lower.as_ref();
    match token.kind {
        Kind::Punct => return Entry::only(Upos::Punct),
        Kind::Symbol if word == "&" => return Entry::only(Upos::Cconj),
        Kind::Symbol => return Entry::only(Upos::Sym),
        Kind::Number => {
            let ordinal = ["st", "nd", "rd", "th"].iter().any(|s| word.ends_with(s));
            return Entry::only(if ordinal { Upos::Adj } else { Upos::Num });
        }
        Kind::Word => {}
    }
    if word.ends_with('.') {
        let bare = word.trim_end_matches('.');
        return Entry::only(match bare {
            "etc" => Upos::X,
            "vs" | "v" => Upos::Adp,
            "e.g" | "i.e" => Upos::Adv,
            "a.m" | "p.m" => Upos::Noun,
            _ if token.case != Case::Lower => Upos::Propn,
            _ => Upos::Noun,
        });
    }
    if word.chars().any(|c| c.is_numeric()) {
        return Entry::only(if token.case == Case::Lower {
            Upos::Noun
        } else {
            Upos::Propn
        });
    }
    if word == "i" {
        return Entry::only(Upos::Pron);
    }
    let known = analyze(word);
    let common = || known.unwrap_or_else(|| guess(word));
    match token.case {
        Case::Lower | Case::None => common(),
        Case::Upper => match known {
            Some(entry) => entry,
            None if word.chars().count() <= 5 => Entry::only(Upos::Propn),
            None => guess(word),
        },
        Case::Title if ENGLISH.temporal_names.contains(&word) => Entry::only(Upos::Propn),
        Case::Title if !token.initial => match known {
            Some(entry) if entry.forms & KEEP_CAP != 0 => {
                let mut entry = entry;
                entry.tags = entry.tags.with(Upos::Propn);
                entry
            }
            _ => Entry::only(Upos::Propn),
        },
        Case::Title => {
            let seen = uses.get(word).copied().unwrap_or_default();
            match known {
                Some(entry) => {
                    let open = entry.tags.0 & !open_tags().0 == 0;
                    if open && seen.capitalized > 0 && seen.lowercase == 0 {
                        Entry::only(Upos::Propn)
                    } else {
                        entry
                    }
                }
                None if seen.lowercase > 0 => guess(word),
                None if seen.capitalized == 0 && (common_ending(word) || plural(word)) => {
                    guess(word)
                }
                // `Gravely the men turned`, `Frankly, no`: an adverb or a name, by what follows.
                // Names in `-lly` (`Molly`) are never adverbs here.
                None if seen.capitalized == 0
                    && word.ends_with("ly")
                    && !word.ends_with("lly")
                    && word.chars().count() > 4 =>
                {
                    Entry::new(Upos::Propn, &[Upos::Adv], 0)
                }
                None => Entry::only(Upos::Propn),
            }
        }
    }
}

fn open_tags() -> Tags {
    [Upos::Noun, Upos::Verb, Upos::Adj, Upos::Adv, Upos::Propn]
        .into_iter()
        .fold(Tags::default(), Tags::with)
}

/// Tags every token of `text`.
pub(super) fn tag(text: &str, features: bool, mut hints: LetterRuns<'_>) -> Vec<PosSpan> {
    let mut tokens = Vec::new();
    for (sentence, offset) in split_sentences(text, &ENGLISH) {
        tokenize(sentence, offset, &mut tokens, &mut hints);
    }
    let mut uses: HashMap<Cow<'_, str>, Uses> = HashMap::new();
    for token in tokens.iter().filter(|t| t.kind == Kind::Word) {
        let capitalized = match token.case {
            Case::Lower => false,
            Case::Title if !token.initial => true,
            _ => continue,
        };
        let counts = match &token.lower {
            Cow::Borrowed(word) => uses.entry(Cow::Borrowed(word)).or_default(),
            Cow::Owned(word) => match uses.get_mut(word.as_str()) {
                Some(counts) => counts,
                None => uses.entry(Cow::Owned(word.clone())).or_default(),
            },
        };
        let count = if capitalized {
            &mut counts.capitalized
        } else {
            &mut counts.lowercase
        };
        *count = count.saturating_add(1);
    }
    let mut spans = Vec::with_capacity(tokens.len());
    for sentence in tokens.split_inclusive_mut(|token| token.sentence_end) {
        tag_sentence(sentence, &uses);
        spans.extend(sentence.iter().enumerate().map(|(i, token)| PosSpan {
            start: token.start,
            end: token.end,
            upos: token.tag,
            feats: if features {
                token_features(sentence, i).to_owned()
            } else {
                String::new()
            },
        }));
    }
    spans
}

fn tag_sentence(tokens: &mut [Token], uses: &HashMap<Cow<'_, str>, Uses>) {
    for token in tokens.iter_mut() {
        let entry = lexical(token, uses);
        token.tags = entry.tags;
        token.default = entry.default;
        token.forms = entry.forms;
        if token.tags.has(Upos::Verb) && token.forms & (PARTICIPLE | ING) != 0 {
            token.tags = token.tags.with(Upos::Adj);
        }
        token.tag = entry.default;
    }
    for _ in 0..2 {
        for i in 0..tokens.len() {
            let tag = decide(tokens, i);
            tokens[i].tag = tag;
        }
    }
}

const BE: [&str; 10] = [
    "be", "am", "is", "are", "was", "were", "been", "being", "'re", "'m",
];
const HAVE: [&str; 5] = ["have", "has", "had", "having", "'ve"];
const DO: [&str; 3] = ["do", "does", "did"];
const MODALS: [&str; 15] = [
    "will", "would", "shall", "should", "can", "could", "may", "might", "must", "ought", "'ll",
    "'d", "ca", "wo", "sha",
];
const SUBJECTS: [&str; 19] = [
    "i",
    "you",
    "he",
    "she",
    "it",
    "we",
    "they",
    "who",
    "nobody",
    "somebody",
    "someone",
    "everyone",
    "everybody",
    "anyone",
    "anybody",
    "nothing",
    "something",
    "everything",
    "anything",
];
const POSSESSIVES: [&str; 8] = ["my", "your", "his", "her", "its", "our", "their", "whose"];
const COPULAS: [&str; 40] = [
    "seem", "seems", "seemed", "look", "looks", "looked", "feel", "feels", "felt", "sound",
    "sounds", "sounded", "become", "becomes", "became", "grow", "grows", "grew", "appear",
    "appears", "appeared", "remain", "remains", "remained", "stay", "stays", "stayed", "get",
    "gets", "got", "turn", "turns", "turned", "go", "goes", "went", "keep", "keeps", "kept",
    "smelled",
];
const CAUSATIVES: [&str; 18] = [
    "see", "sees", "saw", "watch", "watches", "watched", "hear", "hears", "heard", "let", "lets",
    "make", "makes", "made", "help", "helps", "helped", "noticed",
];
const MOTION: [&str; 21] = [
    "go", "goes", "went", "going", "come", "comes", "came", "coming", "walk", "walked", "run",
    "ran", "drive", "drove", "return", "returned", "head", "headed", "back", "way", "moved",
];
const DEGREE_ADVERBS: [&str; 12] = [
    "very", "so", "too", "quite", "rather", "how", "as", "pretty", "fairly", "really", "more",
    "most",
];

fn among(list: &[&str], word: &str) -> bool {
    list.contains(&word)
}

fn is_be(token: &Token) -> bool {
    among(&BE, &token.lower) || token.lower == "'s" && token.tag == Upos::Aux
}

/// A token before a noun that makes the next word a noun or an adjective: an article, a possessive,
/// a number or an adjective.
fn determines(token: &Token) -> bool {
    match token.tag {
        Upos::Det | Upos::Num | Upos::Adj => true,
        Upos::Pron => among(&POSSESSIVES, &token.lower),
        Upos::Part => token.lower == "'s",
        _ => false,
    }
}

fn is_subject(token: &Token) -> bool {
    token.tag == Upos::Pron && among(&SUBJECTS, &token.lower)
        || token.tag == Upos::Pron && matches!(token.lower.as_ref(), "that" | "which" | "this")
}

fn is_plural(token: &Token) -> bool {
    token.forms & PLURAL != 0
        || matches!(
            token.lower.as_ref(),
            "people" | "children" | "men" | "women" | "police" | "feet" | "teeth" | "mice"
        )
}

/// Whether the word is a noun phrase's start or head.
fn nominal(token: &Token) -> bool {
    matches!(
        token.tag,
        Upos::Det | Upos::Noun | Upos::Propn | Upos::Num | Upos::Adj | Upos::Pron
    )
}

fn finite(token: &Token) -> bool {
    token.tag == Upos::Aux || token.tag == Upos::Verb && token.forms & ING == 0
}

fn clause_boundary(token: &Token) -> bool {
    matches!(token.tag, Upos::Cconj | Upos::Sconj)
        || token.kind == Kind::Punct
            && matches!(
                token.lower.as_ref(),
                "," | ";" | ":" | "—" | "–" | "--" | "\"" | "“" | "”" | "(" | ")"
            )
        || token.tag == Upos::Pron && matches!(token.lower.as_ref(), "that" | "who" | "which")
}

/// Whether the clause around token `i` already has a finite verb before it.
fn clause_has_verb(t: &[Token], i: usize) -> bool {
    t[..i]
        .iter()
        .rev()
        .take_while(|token| !clause_boundary(token))
        .any(finite)
}

/// The nearest token before `i` that is not an adverb or a negation.
fn before_adverbs(t: &[Token], i: usize) -> Option<usize> {
    (0..i)
        .rev()
        .find(|&j| !(t[j].tag == Upos::Adv || negation(&t[j])))
}

/// The nearest token after `i` that is not an adverb or a negation.
fn after_adverbs(t: &[Token], i: usize) -> Option<usize> {
    (i + 1..t.len()).find(|&j| !(t[j].tag == Upos::Adv || negation(&t[j])))
}

fn negation(token: &Token) -> bool {
    token.tag == Upos::Part && matches!(token.lower.as_ref(), "not" | "n't")
}

fn next_is_nominal(t: &[Token], i: usize) -> bool {
    match t.get(i + 1) {
        Some(next) if next.tag == Upos::Noun => true,
        Some(next) if next.tag == Upos::Adj => t
            .get(i + 2)
            .is_some_and(|after| matches!(after.tag, Upos::Noun | Upos::Adj)),
        _ => false,
    }
}

/// Whether a clause starts after token `i`: a subject pronoun, or a noun phrase and a finite verb.
fn clause_follows(t: &[Token], i: usize) -> bool {
    let Some(next) = t.get(i + 1) else {
        return false;
    };
    if next.tag == Upos::Pron && among(&SUBJECTS, &next.lower) && next.lower != "nothing" {
        return true;
    }
    if !matches!(
        next.tag,
        Upos::Det | Upos::Pron | Upos::Propn | Upos::Noun | Upos::Adj
    ) {
        return false;
    }
    t[i + 1..]
        .iter()
        .take(5)
        .take_while(|token| token.kind != Kind::Punct && token.tag != Upos::Adp)
        .any(|token| finite(token) && !matches!(token.forms, f if f & ING != 0))
}

fn decide(t: &[Token], i: usize) -> Upos {
    let token = &t[i];
    if token.kind != Kind::Word {
        return token.default;
    }
    if let Some(tag) = function_word(t, i) {
        return tag;
    }
    if token.tags.single() {
        return token.default;
    }
    open_class(t, i)
}

fn function_word(t: &[Token], i: usize) -> Option<Upos> {
    let token = &t[i];
    let previous = i.checked_sub(1).map(|j| &t[j]);
    let next = t.get(i + 1);
    let next_lower = next.map_or("", |n| n.lower.as_ref());
    let word = token.lower.as_ref();
    if token.tags.has(Upos::Propn) && token.tags.has(Upos::Adj) && token.case == Case::Title {
        return Some(if next.is_some_and(|n| n.tag == Upos::Noun) {
            Upos::Adj
        } else {
            Upos::Propn
        });
    }
    if token.tags.has(Upos::Propn) && token.tags.has(Upos::Adv) && token.case == Case::Title {
        // An unknown opener in `-ly` is an adverb before a comma or the start of a phrase, and a
        // name before a verb: `Gravely the men`, `Frankly, no`, `Partly to`, but `Emily ran`.
        let adverb = next.is_some_and(|n| {
            n.lower == ","
                || matches!(
                    n.tag,
                    Upos::Det
                        | Upos::Pron
                        | Upos::Adj
                        | Upos::Adv
                        | Upos::Part
                        | Upos::Adp
                        | Upos::Sconj
                )
        });
        return Some(if adverb { Upos::Adv } else { Upos::Propn });
    }
    if token.default == Upos::Propn && token.tags.single() {
        return Some(Upos::Propn);
    }
    let tag = match word {
        "that" => that(t, i),
        "this" | "these" | "those" => {
            if next_is_nominal(t, i) || next.is_some_and(|n| n.tag == Upos::Num) {
                Upos::Det
            } else {
                Upos::Pron
            }
        }
        "what" | "which" | "whatever" | "whichever" => {
            if next_is_nominal(t, i) || word == "what" && matches!(next_lower, "a" | "an") {
                Upos::Det
            } else {
                Upos::Pron
            }
        }
        "to" => to(t, i),
        "'s" => clitic_s(t, i),
        _ if among(&BE, word) => {
            if existential_be(t, i) {
                Upos::Verb
            } else {
                Upos::Aux
            }
        }
        _ if among(&HAVE, word) => {
            if perfect(t, i) {
                Upos::Aux
            } else {
                Upos::Verb
            }
        }
        _ if among(&DO, word) => {
            if do_support(t, i) {
                Upos::Aux
            } else {
                Upos::Verb
            }
        }
        "will" | "can" | "might" | "must" => {
            if previous.is_some_and(determines) {
                Upos::Noun
            } else {
                Upos::Aux
            }
        }
        "there" => {
            if existential_there(t, i) {
                Upos::Pron
            } else {
                Upos::Adv
            }
        }
        "as" => as_word(t, i),
        "before" | "after" | "since" | "until" | "till" | "without" => match next {
            None => Upos::Adv,
            Some(n) if n.kind == Kind::Punct => Upos::Adv,
            Some(n) if n.tags.has(Upos::Verb) && n.forms & ING != 0 => Upos::Sconj,
            _ if clause_follows(t, i) => Upos::Sconj,
            _ => Upos::Adp,
        },
        "than" => {
            if clause_follows(t, i)
                && next.is_some_and(|n| n.tag == Upos::Pron)
                && t.get(i + 2).is_some_and(finite)
            {
                Upos::Sconj
            } else {
                Upos::Adp
            }
        }
        "like" => like(t, i),
        "so" => {
            if next_lower == "that" {
                Upos::Sconj
            } else {
                Upos::Adv
            }
        }
        "once" => {
            if previous.map_or(true, |p| p.kind == Kind::Punct) && clause_follows(t, i) {
                Upos::Sconj
            } else {
                Upos::Adv
            }
        }
        "though" => {
            if next.map_or(true, |n| n.kind == Kind::Punct) {
                Upos::Adv
            } else {
                Upos::Sconj
            }
        }
        "while" => {
            if previous.is_some_and(determines) {
                Upos::Noun
            } else {
                Upos::Sconj
            }
        }
        "yet" => {
            if previous.is_some_and(|p| p.lower == ",")
                && next.is_some_and(|n| n.tag != Upos::Punct)
            {
                Upos::Cconj
            } else {
                Upos::Adv
            }
        }
        "no" => match next {
            Some(n) if matches!(n.lower.as_ref(), "longer" | "more" | "less" | "better") => {
                Upos::Adv
            }
            Some(n) if matches!(n.tag, Upos::Noun | Upos::Adj | Upos::Num) || n.lower == "one" => {
                Upos::Det
            }
            _ => Upos::Intj,
        },
        "well" => {
            let at_start = previous.map_or(true, |p| p.kind == Kind::Punct);
            if at_start && next.map_or(true, |n| n.kind == Kind::Punct) {
                Upos::Intj
            } else if before_adverbs(t, i).is_some_and(|j| is_be(&t[j])) {
                Upos::Adj
            } else {
                Upos::Adv
            }
        }
        "okay" | "ok" => {
            if before_adverbs(t, i).is_some_and(|j| is_be(&t[j]) || among(&COPULAS, &t[j].lower)) {
                Upos::Adj
            } else {
                Upos::Intj
            }
        }
        "home" => {
            let alone = previous.map_or(true, |p| p.kind == Kind::Punct)
                && next.map_or(true, |n| n.kind == Kind::Punct);
            if alone || previous.is_some_and(|p| matches!(p.tag, Upos::Verb | Upos::Aux)) {
                Upos::Adv
            } else {
                Upos::Noun
            }
        }
        "more" | "most" | "less" | "least" => {
            if next.is_some_and(|n| matches!(n.tag, Upos::Adj | Upos::Adv) && n.lower != "than") {
                Upos::Adv
            } else {
                Upos::Adj
            }
        }
        "much" => {
            let degree =
                previous.is_some_and(|p| among(&["very", "so", "too", "how", "as"], &p.lower));
            if degree
                || next.is_some_and(|n| {
                    n.forms & DEGREE != 0 || matches!(n.lower.as_ref(), "more" | "less" | "too")
                })
            {
                Upos::Adv
            } else {
                Upos::Adj
            }
        }
        "enough" => {
            if previous.is_some_and(|p| matches!(p.tag, Upos::Adj | Upos::Adv)) {
                Upos::Adv
            } else {
                Upos::Adj
            }
        }
        "only" | "even" | "still" | "just" => {
            if previous.is_some_and(determines) && next_is_nominal(t, i)
                || word == "only" && previous.is_some_and(determines)
            {
                Upos::Adj
            } else {
                Upos::Adv
            }
        }
        "pretty" => {
            if next.is_some_and(|n| matches!(n.tag, Upos::Adj | Upos::Adv)) {
                Upos::Adv
            } else {
                Upos::Adj
            }
        }
        "right" | "left" => {
            if previous.is_some_and(determines) {
                if next.is_some_and(|n| n.tag == Upos::Noun) {
                    Upos::Adj
                } else {
                    Upos::Noun
                }
            } else if word == "left" {
                Upos::Verb
            } else if next.is_some_and(|n| {
                matches!(n.tag, Upos::Adp | Upos::Adv)
                    || matches!(n.lower.as_ref(), "now" | "here" | "there" | "away" | "back")
            }) {
                Upos::Adv
            } else {
                Upos::Adj
            }
        }
        "first" | "last" => {
            if previous.is_some_and(determines) || next.is_some_and(|n| n.tag == Upos::Noun) {
                Upos::Adj
            } else if next.map_or(true, |n| n.kind == Kind::Punct || n.tag == Upos::Cconj)
                && previous.is_some_and(|p| p.kind == Kind::Word)
            {
                Upos::Adv
            } else {
                Upos::Adj
            }
        }
        "later" | "earlier" | "sooner" => {
            if next.is_some_and(|n| n.tag == Upos::Noun) {
                Upos::Adj
            } else {
                Upos::Adv
            }
        }
        "about" => {
            if next.map_or(true, |n| n.kind == Kind::Punct || n.tag == Upos::Num) {
                Upos::Adv
            } else {
                Upos::Adp
            }
        }
        "near" => {
            if next.is_some_and(nominal) {
                Upos::Adp
            } else if previous.is_some_and(determines) {
                Upos::Adj
            } else {
                Upos::Adv
            }
        }
        _ if token.tags.has(Upos::Adp)
            && token.tags.has(Upos::Adv)
            && token.default == Upos::Adp =>
        {
            if previous.is_some_and(determines) {
                Upos::Noun
            } else if next.is_some_and(nominal) {
                Upos::Adp
            } else {
                Upos::Adv
            }
        }
        _ => return None,
    };
    Some(tag)
}

fn that(t: &[Token], i: usize) -> Upos {
    let previous = i.checked_sub(1).map(|j| &t[j]);
    let Some(next) = t.get(i + 1) else {
        return Upos::Pron;
    };
    if next.kind == Kind::Punct {
        return Upos::Pron;
    }
    if previous.is_some_and(|p| p.lower == "so" && p.tag == Upos::Sconj) {
        return Upos::Sconj;
    }
    if next_is_nominal(t, i) && !finite(next) {
        return Upos::Det;
    }
    if previous.is_some_and(|p| {
        matches!(p.tag, Upos::Noun | Upos::Propn)
            || p.tag == Upos::Pron && among(&SUBJECTS[8..], &p.lower)
    }) {
        return Upos::Pron;
    }
    let clause_next = matches!(
        next.tag,
        Upos::Pron | Upos::Det | Upos::Propn | Upos::Num | Upos::Noun
    );
    if clause_next && previous.is_some_and(|p| matches!(p.tag, Upos::Verb | Upos::Adj | Upos::Adv))
    {
        return Upos::Sconj;
    }
    Upos::Pron
}

fn to(t: &[Token], i: usize) -> Upos {
    let previous = i.checked_sub(1).map(|j| &t[j]);
    let Some(mut n) = t.get(i + 1) else {
        return Upos::Adp;
    };
    if n.tag == Upos::Adv {
        if let Some(after) = t.get(i + 2) {
            n = after;
        }
    }
    let verb = n.tags.has(Upos::Verb) && n.forms & BASE != 0 || among(&BE[..1], &n.lower);
    if !verb {
        return Upos::Adp;
    }
    if !n.tags.has(Upos::Noun) {
        return Upos::Part;
    }
    if previous.is_some_and(|p| among(&MOTION, &p.lower)) {
        return if n.default == Upos::Noun {
            Upos::Adp
        } else {
            Upos::Part
        };
    }
    if n.default == Upos::Verb
        || previous.is_some_and(|p| matches!(p.tag, Upos::Verb | Upos::Adj | Upos::Aux))
    {
        Upos::Part
    } else {
        Upos::Adp
    }
}

fn clitic_s(t: &[Token], i: usize) -> Upos {
    let Some(previous) = i.checked_sub(1).map(|j| &t[j]) else {
        return Upos::Part;
    };
    if previous.lower == "let" {
        return Upos::Pron;
    }
    if matches!(previous.tag, Upos::Pron | Upos::Adv)
        || matches!(
            previous.lower.as_ref(),
            "there" | "here" | "where" | "what" | "who" | "how" | "that" | "it"
        )
    {
        return Upos::Aux;
    }
    let Some(next) = t.get(i + 1) else {
        return Upos::Part;
    };
    let participle = next.tags.has(Upos::Verb)
        && next.forms & (ING | PARTICIPLE) != 0
        && !t.get(i + 2).is_some_and(|after| after.tag == Upos::Noun);
    if participle
        || matches!(
            next.lower.as_ref(),
            "been" | "not" | "n't" | "going" | "got"
        )
        || matches!(next.tag, Upos::Det | Upos::Adv)
    {
        Upos::Aux
    } else {
        Upos::Part
    }
}

/// `there was`, `there will be`, `was there`.
fn existential_be(t: &[Token], i: usize) -> bool {
    let before = (0..i).rev().find(|&j| {
        !matches!(t[j].tag, Upos::Adv | Upos::Part | Upos::Aux) || t[j].lower == "there"
    });
    if before.is_some_and(|j| t[j].lower == "there" && t[j].tag == Upos::Pron) {
        return true;
    }
    t.get(i + 1).is_some_and(|n| n.lower == "there")
        && t.get(i + 2)
            .is_some_and(|n| nominal(n) || n.tag == Upos::Adv)
}

fn existential_there(t: &[Token], i: usize) -> bool {
    let next = after_adverbs(t, i).map(|j| &t[j]);
    if let Some(next) = next {
        if among(&BE, &next.lower)
            || next.lower == "'s"
            || among(&MODALS, &next.lower)
            || matches!(
                next.lower.as_ref(),
                "seem"
                    | "seems"
                    | "seemed"
                    | "appear"
                    | "appears"
                    | "appeared"
                    | "remain"
                    | "remains"
                    | "remained"
                    | "exist"
                    | "exists"
                    | "existed"
                    | "lived"
                    | "came"
                    | "stood"
                    | "lay"
            )
        {
            return true;
        }
    }
    i.checked_sub(1).is_some_and(|j| among(&BE, &t[j].lower))
        && t.get(i + 1)
            .is_some_and(|n| matches!(n.tag, Upos::Det | Upos::Noun | Upos::Num))
}

/// `have` before a past participle, perhaps after adverbs or an inverted subject.
fn perfect(t: &[Token], i: usize) -> bool {
    let mut subject = false;
    for token in &t[i + 1..] {
        if matches!(token.tag, Upos::Adv | Upos::Part) {
            continue;
        }
        if token.lower == "been" || token.tags.has(Upos::Verb) && token.forms & PARTICIPLE != 0 {
            return true;
        }
        if !subject && token.tag == Upos::Pron && among(&SUBJECTS, &token.lower) {
            subject = true;
            continue;
        }
        return false;
    }
    false
}

/// `do` before a bare verb: `did not go`, `did the letter say`, `do you know`.
fn do_support(t: &[Token], i: usize) -> bool {
    let mut subject = false;
    for token in &t[i + 1..] {
        if matches!(token.lower.as_ref(), "not" | "n't") {
            return true;
        }
        if token.tag == Upos::Adv {
            continue;
        }
        let noun_only = token.tags.has(Upos::Noun) && !token.tags.has(Upos::Verb);
        if !subject && matches!(token.tag, Upos::Det | Upos::Adj | Upos::Num) {
            continue;
        }
        if !subject && (matches!(token.tag, Upos::Pron | Upos::Propn) || noun_only) {
            subject = true;
            continue;
        }
        return subject && token.tags.has(Upos::Verb) && token.forms & BASE != 0;
    }
    false
}

fn as_word(t: &[Token], i: usize) -> Upos {
    let previous = i.checked_sub(1).map(|j| &t[j]);
    let Some(next) = t.get(i + 1) else {
        return Upos::Sconj;
    };
    if matches!(next.lower.as_ref(), "if" | "though") {
        return Upos::Sconj;
    }
    if next.lower == "well" || previous.is_some_and(|p| p.lower == "such") {
        return if next.lower == "well" {
            Upos::Adv
        } else {
            Upos::Adp
        };
    }
    if matches!(next.tag, Upos::Adj | Upos::Adv)
        && t[i + 2..].iter().take(3).any(|token| token.lower == "as")
    {
        return Upos::Adv;
    }
    if clause_follows(t, i) {
        return Upos::Sconj;
    }
    if nominal(next) {
        Upos::Adp
    } else {
        Upos::Sconj
    }
}

fn like(t: &[Token], i: usize) -> Upos {
    let before = before_adverbs(t, i).map(|j| &t[j]);
    let verb_position = before.is_some_and(|b| {
        is_subject(b)
            || b.tag == Upos::Aux
            || b.lower == "to" && b.tag == Upos::Part
            || matches!(b.lower.as_ref(), "not" | "n't")
            || matches!(b.tag, Upos::Noun | Upos::Propn) && is_plural(b)
    });
    if verb_position {
        return Upos::Verb;
    }
    if t.get(i + 1)
        .is_some_and(|n| n.tag == Upos::Pron && among(&SUBJECTS, &n.lower))
        && t.get(i + 2).is_some_and(finite)
    {
        return Upos::Sconj;
    }
    Upos::Adp
}

fn open_class(t: &[Token], i: usize) -> Upos {
    let token = &t[i];
    let tags = token.tags;
    let previous = i.checked_sub(1).map(|j| &t[j]);
    let next = t.get(i + 1);
    let next_noun = next.is_some_and(|n| matches!(n.tag, Upos::Noun | Upos::Propn));
    let base = token.forms & BASE != 0;
    let participle = token.forms & (PARTICIPLE | PAST) != 0;
    let ing = token.forms & ING != 0;

    if let Some(p) = previous.filter(|p| determines(p)) {
        if p.lower == "her" && tags.has(Upos::Verb) && (base || ing) {
            let causative = i
                .checked_sub(2)
                .is_some_and(|j| among(&CAUSATIVES, &t[j].lower));
            if causative {
                return Upos::Verb;
            }
        }
        if tags.has(Upos::Adj)
            && next_noun
            && !(tags.has(Upos::Noun) && token.default == Upos::Noun && p.tag == Upos::Adj)
        {
            return Upos::Adj;
        }
        if tags.has(Upos::Noun) {
            return Upos::Noun;
        }
        if tags.has(Upos::Adj) {
            return Upos::Adj;
        }
    }

    let before_index = before_adverbs(t, i);
    let before = before_index.map(|j| &t[j]);
    if let (Some(b), Some(bi)) = (before, before_index) {
        // After `to`, a modal or `do`, and after the object of `let`, `make`, `see` and the like:
        // `let me check`, `watched the sun disappear`.
        let bare_position = b.tag == Upos::Part && b.lower == "to"
            || b.tag == Upos::Aux && (among(&MODALS, &b.lower) || among(&DO, &b.lower));
        let causative_at = |k: Option<usize>| k.is_some_and(|k| among(&CAUSATIVES, &t[k].lower));
        let after_object = b.tag == Upos::Pron
            && !among(&SUBJECTS[..7], &b.lower)
            && causative_at(bi.checked_sub(1))
            || b.tag == Upos::Noun
                && bi.checked_sub(1).is_some_and(|k| determines(&t[k]))
                && causative_at(bi.checked_sub(2));
        if (bare_position || after_object && base) && tags.has(Upos::Verb) {
            return Upos::Verb;
        }
        if b.tag == Upos::Aux && among(&HAVE, &b.lower) && tags.has(Upos::Verb) {
            return Upos::Verb;
        }
        if is_be(b) && b.tag == Upos::Aux {
            if ing && tags.has(Upos::Verb) {
                return Upos::Verb;
            }
            if participle && tags.has(Upos::Verb) {
                return if token.default == Upos::Adj {
                    Upos::Adj
                } else {
                    Upos::Verb
                };
            }
            let participle_next =
                next.is_some_and(|n| n.forms & (PARTICIPLE | PAST) != 0 && n.tags.has(Upos::Verb));
            if tags.has(Upos::Adv) && participle_next {
                return Upos::Adv;
            }
            if tags.has(Upos::Adj) {
                return Upos::Adj;
            }
            if tags.has(Upos::Noun) {
                return Upos::Noun;
            }
        }
        if b.tag == Upos::Verb && among(&COPULAS, &b.lower) && tags.has(Upos::Adj) && !next_noun {
            return Upos::Adj;
        }
    }

    // The object of a verb: `need help,`. Serial verbs (`go get`, `help clean`) stay verbs.
    if let Some(p) = previous.filter(|p| p.tag == Upos::Verb) {
        let serial = among(&CAUSATIVES, &p.lower) || among(&MOTION, &p.lower);
        let ends = next.map_or(true, |n| {
            matches!(n.tag, Upos::Punct | Upos::Adp | Upos::Cconj)
        });
        if tags.has(Upos::Noun) && base && !serial && !among(&COPULAS, &p.lower) && ends {
            return Upos::Noun;
        }
    }

    if previous.is_some_and(|p| p.tag == Upos::Adp) {
        if ing && tags.has(Upos::Verb) && !next_noun {
            return Upos::Verb;
        }
        if tags.has(Upos::Adj) && next_noun {
            return Upos::Adj;
        }
        if tags.has(Upos::Noun) {
            return Upos::Noun;
        }
    }

    if let Some(b) = before.filter(|_| tags.has(Upos::Verb)) {
        let finite_form = token.forms & (THIRD | PAST) != 0 || base;
        if is_subject(b) && finite_form {
            return Upos::Verb;
        }
        if matches!(b.tag, Upos::Noun | Upos::Propn) && finite_form {
            let no_verb = !clause_has_verb(t, i);
            if is_plural(b) && base && no_verb {
                return Upos::Verb;
            }
            if b.tag == Upos::Noun && !is_plural(b) && token.forms == BASE && tags.has(Upos::Noun) {
                return Upos::Noun;
            }
            if token.forms & (THIRD | PAST) != 0 && (no_verb || b.tag == Upos::Propn) {
                return Upos::Verb;
            }
            if b.tag == Upos::Propn && no_verb {
                return Upos::Verb;
            }
        }
    }

    if tags.has(Upos::Adj) && tags.has(Upos::Adv) {
        if next_noun {
            return Upos::Adj;
        }
        let mut j = before_adverbs(t, i);
        if previous.is_some_and(|p| among(&DEGREE_ADVERBS, &p.lower)) {
            j = i.checked_sub(1).and_then(|k| before_adverbs(t, k));
        }
        let predicate = j.is_some_and(|j| is_be(&t[j]) || among(&COPULAS, &t[j].lower));
        return if predicate { Upos::Adj } else { Upos::Adv };
    }
    if tags.has(Upos::Adj)
        && next.is_some_and(|n| n.tag == Upos::Noun)
        && !(ing && token.default == Upos::Verb && previous.is_none())
    {
        return Upos::Adj;
    }

    // At a clause start: an imperative before an object or a particle.
    // Coordinated adjectives: `hungry and soaked`.
    if previous.is_some_and(|p| p.tag == Upos::Cconj)
        && tags.has(Upos::Adj)
        && i.checked_sub(2).is_some_and(|j| t[j].tag == Upos::Adj)
        && next.map_or(true, |n| matches!(n.tag, Upos::Punct | Upos::Cconj))
    {
        return Upos::Adj;
    }

    if participle
        && tags.has(Upos::Verb)
        && previous.is_some_and(|p| p.kind == Kind::Punct)
        && next.is_some_and(|n| matches!(n.tag, Upos::Propn | Upos::Det | Upos::Pron))
    {
        return Upos::Verb;
    }

    let clause_start = previous.map_or(true, |p| {
        p.kind == Kind::Punct || matches!(p.tag, Upos::Cconj | Upos::Intj | Upos::Sconj)
    });
    if clause_start && tags.has(Upos::Verb) && (base || participle || ing) {
        let object_next = next.is_some_and(|n| {
            matches!(
                n.tag,
                Upos::Det | Upos::Pron | Upos::Adp | Upos::Adv | Upos::Part
            ) || n.lower == "!"
        });
        if object_next && (base || previous.is_some_and(|p| p.tag == Upos::Cconj)) {
            return Upos::Verb;
        }
        if next.is_some_and(|n| matches!(n.tag, Upos::Verb | Upos::Aux)) && tags.has(Upos::Noun) {
            return Upos::Noun;
        }
    }
    token.default
}

/// Universal Dependencies features that follow from a token's tag and form, in UD order, or `_`.
fn token_features(t: &[Token], i: usize) -> &'static str {
    let token = &t[i];
    let word = token.lower.as_ref();
    match token.tag {
        Upos::Noun if is_plural(token) => "Number=Plur",
        Upos::Noun => "Number=Sing",
        Upos::Propn if ENGLISH.temporal_names.contains(&word) && word.ends_with('s') => {
            "Number=Plur"
        }
        Upos::Propn => "Number=Sing",
        Upos::Adj | Upos::Adv => match degree(token) {
            Some(Degree::Comparative) => "Degree=Cmp",
            Some(Degree::Superlative) => "Degree=Sup",
            None if token.tag == Upos::Adj => "Degree=Pos",
            None => "_",
        },
        Upos::Verb | Upos::Aux
            if among(&BE, word) || among(&HAVE, word) || among(&DO, word) || word == "'s" =>
        {
            auxiliary_features(t, i)
        }
        Upos::Aux => "VerbForm=Fin",
        Upos::Verb => verb_features(t, i),
        _ => "_",
    }
}

enum Degree {
    Comparative,
    Superlative,
}

fn degree(token: &Token) -> Option<Degree> {
    let word = token.lower.as_ref();
    match word {
        "more" | "less" | "better" | "worse" | "further" | "farther" | "elder" | "later"
        | "earlier" | "sooner" => Some(Degree::Comparative),
        "most" | "least" | "best" | "worst" | "furthest" | "farthest" | "eldest" => {
            Some(Degree::Superlative)
        }
        _ if token.forms & DEGREE != 0 && word.ends_with("est") => Some(Degree::Superlative),
        _ if token.forms & DEGREE != 0 => Some(Degree::Comparative),
        _ => None,
    }
}

/// A bare verb's form: infinitive after `to`, a modal or `do`, present after a subject other than
/// he, she or it, and unknown otherwise (an imperative and a present tense look alike).
fn base_features(t: &[Token], i: usize) -> &'static str {
    let Some(b) = before_adverbs(t, i).map(|j| &t[j]) else {
        return "_";
    };
    if b.tag == Upos::Part && b.lower == "to"
        || b.tag == Upos::Aux && (among(&MODALS, &b.lower) || among(&DO, &b.lower))
    {
        "VerbForm=Inf"
    } else if b.tag == Upos::Pron && among(&["i", "you", "we", "they"], &b.lower) {
        "Mood=Ind|Tense=Pres|VerbForm=Fin"
    } else {
        "_"
    }
}

fn auxiliary_features(t: &[Token], i: usize) -> &'static str {
    match t[i].lower.as_ref() {
        "am" | "'m" => "Mood=Ind|Number=Sing|Person=1|Tense=Pres|VerbForm=Fin",
        "is" | "'s" | "has" | "does" => "Mood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin",
        "are" | "'re" => "Mood=Ind|Tense=Pres|VerbForm=Fin",
        "was" => "Mood=Ind|Number=Sing|Tense=Past|VerbForm=Fin",
        "were" | "had" | "did" => "Mood=Ind|Tense=Past|VerbForm=Fin",
        "be" => "VerbForm=Inf",
        "been" => "Tense=Past|VerbForm=Part",
        "being" | "having" => "VerbForm=Ger",
        _ => base_features(t, i),
    }
}

fn verb_features(t: &[Token], i: usize) -> &'static str {
    let forms = t[i].forms;
    let before = before_adverbs(t, i).map(|j| &t[j]);
    let after = |list: &[&str]| before.is_some_and(|b| b.tag == Upos::Aux && among(list, &b.lower));
    let after_be = before.is_some_and(|b| b.tag == Upos::Aux && is_be(b));
    if forms & ING != 0 {
        return if after_be {
            "Tense=Pres|VerbForm=Part"
        } else {
            "VerbForm=Ger"
        };
    }
    if forms & THIRD != 0 {
        return "Mood=Ind|Number=Sing|Person=3|Tense=Pres|VerbForm=Fin";
    }
    let past = forms & PAST != 0;
    let base = forms & BASE != 0;
    if forms & PARTICIPLE != 0 && (after_be || after(&HAVE)) {
        return "Tense=Past|VerbForm=Part";
    }
    if base && base_features(t, i) != "_" {
        return base_features(t, i);
    }
    if forms & PARTICIPLE != 0 && !past && !base {
        return "Tense=Past|VerbForm=Part";
    }
    if past {
        return "Mood=Ind|Tense=Past|VerbForm=Fin";
    }
    "_"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexicon_is_well_formed() {
        let (lexicon, problems) = parse(include_str!("english.lex"));
        assert_eq!(problems, Vec::<String>::new());
        assert!(lexicon.len() > 2000, "{}", lexicon.len());
    }

    #[test]
    fn regular_inflections_find_their_stems() {
        let tags = |word: &str| analyze(word).map(|e| (e.default, e.forms));
        assert_eq!(tags("walked"), Some((Upos::Verb, PAST | PARTICIPLE)));
        assert_eq!(tags("stopped"), Some((Upos::Verb, PAST | PARTICIPLE)));
        assert_eq!(tags("smiling"), Some((Upos::Verb, ING)));
        assert_eq!(tags("running"), Some((Upos::Verb, ING)));
        assert_eq!(tags("cries").map(|t| t.0), Some(Upos::Verb));
        assert_eq!(tags("bigger"), Some((Upos::Adj, DEGREE)));
        assert_eq!(tags("happiest"), Some((Upos::Adj, DEGREE)));
        assert_eq!(tags("quickly").map(|t| t.0), Some(Upos::Adv));
        assert_eq!(tags("gently").map(|t| t.0), Some(Upos::Adv));
        assert_eq!(tags("teacher").map(|t| t.0), Some(Upos::Noun));
        assert_eq!(tags("walker").map(|t| t.0), Some(Upos::Noun));
    }

    fn words(text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        tokenize(text, 0, &mut tokens, &mut LetterRuns::default());
        tokens
            .iter()
            .map(|t| text[t.start..t.end].to_string())
            .collect()
    }

    #[test]
    fn stacked_clitics_keep_source_offsets_and_capital_context() {
        let text = "… “İ’D’VE told May: \"WE’LL stay.\"";
        let mut tokens = Vec::new();
        tokenize(text, 0, &mut tokens, &mut LetterRuns::default());
        let words = tokens
            .iter()
            .filter(|t| t.kind == Kind::Word)
            .map(|t| (&text[t.start..t.end], t.lower.as_ref(), t.initial))
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                ("İ", "i\u{307}", true),
                ("’D", "'d", false),
                ("’VE", "'ve", false),
                ("told", "told", false),
                ("May", "may", false),
                ("WE", "we", true),
                ("’LL", "'ll", false),
                ("stay", "stay", false),
            ]
        );
    }

    #[test]
    fn tokens_split_clitics_and_keep_abbreviations() {
        assert_eq!(
            words(
                "I can't, won't, cannot. Mr. O'Brien's dogs' U.S. 3.5 6:45 1,000 well-known gonna"
            ),
            [
                "I",
                "ca",
                "n't",
                ",",
                "wo",
                "n't",
                ",",
                "can",
                "not",
                ".",
                "Mr.",
                "O'Brien",
                "'s",
                "dogs",
                "'",
                "U.S.",
                "3.5",
                "6:45",
                "1,000",
                "well-known",
                "gon",
                "na"
            ]
        );
        assert_eq!(
            words("we’ll ’em goin' rock'n'roll..."),
            ["we", "’ll", "’em", "goin'", "rock'n'roll", "..."]
        );
    }
}
