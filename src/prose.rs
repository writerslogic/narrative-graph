//! Source-preserving English prose quotation scopes and cast-aware speech tags.
//! These work without identity resolution and preserve unmatched and nested delimiters.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::OnceLock;

pub const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_LINES: usize = 10_000;
pub const MAX_DEPTH: usize = 32;
const TAG_WINDOW: usize = 512;
const NAME_WINDOW: usize = 256;

/// Whether a character can continue a word, including combining marks.
pub(crate) fn word_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    c.is_alphanumeric()
        || matches!(
            c,
            '\u{300}'..='\u{36f}'
                | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}'
                | '\u{20d0}'..='\u{20ff}'
                | '\u{fe20}'..='\u{fe2f}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{203f}'
                | '\u{2040}'
                | '\u{2054}'
                | '\u{fe33}'
                | '\u{fe34}'
                | '\u{fe4d}'..='\u{fe4f}'
                | '\u{ff3f}'
        )
}
/// English reporting verbs shared by speech tags and style measurements.
pub fn speech_verbs() -> &'static HashSet<&'static str> {
    static INST: OnceLock<HashSet<&str>> = OnceLock::new();
    INST.get_or_init(|| {
        [
            "said",
            "says",
            "asks",
            "asked",
            "replied",
            "whispered",
            "shouted",
            "muttered",
            "exclaimed",
            "answered",
            "cried",
            "called",
            "demanded",
            "insisted",
            "suggested",
            "explained",
            "admitted",
            "murmured",
            "yelled",
            "snapped",
            "pleaded",
            "urged",
            "sighed",
            "groaned",
            "stammered",
            "declared",
            "announced",
            "added",
            "continued",
            "interrupted",
            "protested",
            "agreed",
            "warned",
            "offered",
            "observed",
            "noted",
            "began",
        ]
        .into_iter()
        .collect()
    })
}
fn name_char(ch: char) -> bool {
    word_char(ch) || matches!(ch, '\'' | '’' | '-')
}
/// Normalize case, spacing and typographic apostrophes for cast comparisons.
pub fn normalize_name(text: &str) -> String {
    text.split_whitespace()
        .map(|part| part.replace('’', "'").to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone)]
struct NameIdentity {
    speaker: Option<String>,
    full: bool,
}

fn name_title(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "mr" | "mrs" | "ms" | "dr" | "sir" | "lady" | "lord" | "miss"
    )
}

fn incompatible_before(text: &str) -> bool {
    let text = text.trim_end_matches([' ', '\t']);
    if !text.chars().next_back().is_some_and(word_char) {
        return false;
    }
    let start = text
        .char_indices()
        .rev()
        .find(|(_, ch)| !word_char(*ch))
        .map_or(0, |(i, ch)| i + ch.len_utf8());
    let word = &text[start..];
    let lower = word.to_ascii_lowercase();
    word.chars().next().is_some_and(char::is_uppercase)
        && !name_title(word)
        && !speech_verbs().contains(lower.as_str())
        && !matches!(
            lower.as_str(),
            "and" | "but" | "then" | "so" | "now" | "finally" | "suddenly" | "meanwhile"
        )
}

fn incompatible_after(text: &str, end: usize) -> bool {
    let remainder = text[end..].trim_start_matches([' ', '\t']);
    if !remainder.chars().next().is_some_and(char::is_uppercase) {
        return false;
    }
    !speech_verbs().contains(edge_word(remainder, false).as_str())
}

#[derive(Default)]
struct NameNode {
    children: BTreeMap<char, usize>,
    terminal: Option<NameIdentity>,
}
/// Bounded prefix and suffix matching against an author-provided cast.
pub struct Names {
    forward: Vec<NameNode>,
    backward: Vec<NameNode>,
}
struct NameMatch {
    pub speaker: Option<String>,
    pub start: usize,
    pub end: usize,
}

impl Names {
    /// Index full names and unambiguous aliases.
    pub fn new(cast: &[String]) -> Self {
        let mut full = BTreeMap::<String, String>::new();
        for name in cast {
            full.entry(normalize_name(name))
                .and_modify(|value| {
                    if name < value {
                        *value = name.clone();
                    }
                })
                .or_insert_with(|| name.clone());
        }
        let mut aliases = BTreeMap::<String, BTreeSet<String>>::new();
        for (key, canonical) in &full {
            aliases
                .entry(key.clone())
                .or_default()
                .insert(canonical.clone());
            let parts: Vec<_> = key.split_whitespace().collect();
            for short in [parts.first().copied(), parts.last().copied()]
                .into_iter()
                .flatten()
            {
                if !full.contains_key(short)
                    && ![
                        "a", "an", "the", "mr.", "mrs.", "ms.", "dr.", "sir", "lady", "lord",
                    ]
                    .contains(&short)
                {
                    aliases
                        .entry(short.into())
                        .or_default()
                        .insert(canonical.clone());
                }
            }
        }
        let mut names = Self {
            forward: vec![NameNode::default()],
            backward: vec![NameNode::default()],
        };
        for (alias, identities) in aliases {
            let terminal = NameIdentity {
                full: full.contains_key(&alias),
                speaker: if identities.len() == 1 {
                    identities.into_iter().next()
                } else {
                    None
                },
            };
            Self::insert(&mut names.forward, alias.chars(), terminal.clone());
            Self::insert(&mut names.backward, alias.chars().rev(), terminal);
        }
        names
    }
    fn insert(
        nodes: &mut Vec<NameNode>,
        chars: impl Iterator<Item = char>,
        terminal: NameIdentity,
    ) {
        let mut node = 0;
        for ch in chars {
            node = if let Some(&child) = nodes[node].children.get(&ch) {
                child
            } else {
                let child = nodes.len();
                nodes.push(NameNode::default());
                nodes[node].children.insert(ch, child);
                child
            };
        }
        nodes[node].terminal = Some(terminal);
    }
    fn prefix(&self, text: &str) -> Option<NameMatch> {
        let trimmed = text.trim_start();
        let base = text.len() - trimmed.len();
        let mut node = 0;
        let mut space = false;
        let mut best = None;
        for (position, ch) in trimmed.char_indices() {
            if position > NAME_WINDOW {
                break;
            }
            let mapped = if ch.is_whitespace() {
                if space {
                    continue;
                }
                space = true;
                ' '
            } else {
                space = false;
                if ch == '’' {
                    '\''
                } else {
                    ch
                }
            };
            for unit in mapped.to_lowercase() {
                let Some(&next) = self.forward[node].children.get(&unit) else {
                    return best;
                };
                node = next;
            }
            let end = base + position + ch.len_utf8();
            if text[end..]
                .chars()
                .next()
                .map_or(true, |next| !name_char(next))
            {
                let Some(identity) = &self.forward[node].terminal else {
                    continue;
                };
                best = Some(NameMatch {
                    speaker: if !identity.full && incompatible_after(text, end) {
                        None
                    } else {
                        identity.speaker.clone()
                    },
                    start: base,
                    end,
                });
            }
        }
        best
    }
    fn suffix(&self, text: &str) -> Option<NameMatch> {
        let trimmed = text.trim_end();
        let mut node = 0;
        let mut space = false;
        let mut best = None;
        for (position, ch) in trimmed.char_indices().rev() {
            if trimmed.len() - position > NAME_WINDOW {
                break;
            }
            let mapped = if ch.is_whitespace() {
                if space {
                    continue;
                }
                space = true;
                ' '
            } else {
                space = false;
                if ch == '’' {
                    '\''
                } else {
                    ch
                }
            };
            for unit in mapped.to_lowercase().rev() {
                let Some(&next) = self.backward[node].children.get(&unit) else {
                    return best;
                };
                node = next;
            }
            if trimmed[..position]
                .chars()
                .next_back()
                .map_or(true, |previous| !name_char(previous))
            {
                let Some(identity) = &self.backward[node].terminal else {
                    continue;
                };
                best = Some(NameMatch {
                    speaker: if !identity.full && incompatible_before(&trimmed[..position]) {
                        None
                    } else {
                        identity.speaker.clone()
                    },
                    start: position,
                    end: trimmed.len(),
                });
            }
        }
        best
    }
    fn in_text(&self, text: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for (position, ch) in text.char_indices() {
            if word_char(ch)
                && text[..position]
                    .chars()
                    .next_back()
                    .map_or(true, |previous| !name_char(previous))
            {
                if let Some(identity) = self.prefix(&text[position..]).and_then(|name| name.speaker)
                {
                    found.insert(identity);
                }
            }
        }
        found
    }
}

#[derive(Clone, Copy)]
/// Byte ranges with and without delimiters, in the original text.
#[non_exhaustive]
pub struct Quote {
    pub start: usize,
    pub end: usize,
    pub content_start: usize,
    pub content_end: usize,
}
/// Maximal quotation barriers and the complete dialogue lines recovered inside them.
pub struct QuotationScopes {
    pub spans: Vec<(usize, usize)>,
    pub diagnostics: Vec<String>,
    pub boundaries: Vec<usize>,
    pub quotes: Vec<Quote>,
}

struct ScannedQuotes {
    quotes: Vec<Quote>,
    diagnostics: Vec<String>,
    unclosed: Option<(usize, usize)>,
    boundaries: Vec<usize>,
}

struct Frame {
    opening: char,
    closing: char,
    start: usize,
    content_start: usize,
}

fn edge_word(text: &str, from_end: bool) -> String {
    if from_end {
        text.chars()
            .rev()
            .take_while(|ch| word_char(*ch))
            .take(16)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
            .to_ascii_lowercase()
    } else {
        text.chars()
            .take_while(|ch| word_char(*ch))
            .take(16)
            .collect::<String>()
            .to_ascii_lowercase()
    }
}

fn lexical_apostrophe(
    text: &str,
    position: usize,
    ch: char,
    previous: Option<char>,
    next: Option<char>,
) -> bool {
    if !matches!(ch, '\'' | '‘' | '’') {
        return false;
    }
    if previous.is_some_and(word_char) && next.is_some_and(word_char) {
        return true;
    }
    if ch == '‘' {
        return false;
    }
    let after = &text[position + ch.len_utf8()..];
    let right = edge_word(after.trim_start_matches([' ', '\t']), false);
    if next.is_some_and(word_char)
        && matches!(
            right.as_str(),
            "tis" | "twas" | "twere" | "twill" | "em" | "cause" | "bout" | "round"
        )
    {
        return true;
    }
    let before = text[..position].trim_end_matches([' ', '\t']);
    if !before.chars().next_back().is_some_and(word_char) {
        return false;
    }
    let left = edge_word(before, true);
    let pronoun = matches!(
        left.as_str(),
        "i" | "you"
            | "he"
            | "she"
            | "it"
            | "we"
            | "they"
            | "who"
            | "what"
            | "where"
            | "when"
            | "how"
            | "why"
            | "there"
            | "that"
    );
    match right.as_str() {
        "s" => true,
        "m" => left == "i",
        "d" | "ll" => pronoun,
        "re" => matches!(
            left.as_str(),
            "you" | "we" | "they" | "who" | "what" | "where" | "how" | "there"
        ),
        "ve" => {
            pronoun
                || matches!(
                    left.as_str(),
                    "would" | "could" | "should" | "must" | "might"
                )
        }
        "t" => left.ends_with('n'),
        _ => false,
    }
}

fn scan_quotes(text: &str) -> Result<ScannedQuotes, &'static str> {
    let mut completed = Vec::<Quote>::new();
    let mut boundaries = Vec::new();
    let mut stack = Vec::<Frame>::new();
    let mut chars = text.char_indices().peekable();
    let mut previous = None;
    let mut slashes = 0;
    let mut line_start = true;
    let mut line_breaks = 0usize;
    let mut malformed = false;
    let mut root_count = 0usize;
    while let Some((position, ch)) = chars.next() {
        let next = chars.peek().map(|(_, ch)| *ch);
        let apostrophe = lexical_apostrophe(text, position, ch, previous, next);
        let escaped = slashes % 2 == 1;
        let continuation = stack.len() == 1
            && stack[0].opening == ch
            && line_start
            && (matches!(ch, '“' | '‘') || line_breaks >= 2)
            && text[position + ch.len_utf8()..]
                .chars()
                .find(|c| !c.is_whitespace())
                .is_some_and(word_char);
        if !escaped && !apostrophe && continuation {
            boundaries.push(position);
        }
        if !escaped
            && !apostrophe
            && !continuation
            && matches!(ch, '“' | '”' | '‘' | '’' | '"' | '\'')
        {
            if let Some(index) = stack.iter().rposition(|frame| frame.closing == ch) {
                boundaries.push(position);
                malformed |= index + 1 != stack.len();
                stack.truncate(index + 1);
                let frame = stack.pop().expect("closing frame exists");
                let content = &text[frame.content_start..position];
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    let start = frame.content_start + content.len() - content.trim_start().len();
                    completed.push(Quote {
                        start: frame.start,
                        end: position + ch.len_utf8(),
                        content_start: start,
                        content_end: start + trimmed.len(),
                    });
                    if stack.is_empty() {
                        root_count += 1;
                    }
                    if root_count > MAX_LINES || completed.len() > MAX_LINES * MAX_DEPTH {
                        return Err("dialogue quote count exceeds bounded extraction budget");
                    }
                }
            } else {
                let closing = match ch {
                    '“' => Some('”'),
                    '‘' => Some('’'),
                    '"' => Some('"'),
                    '\'' => Some('\''),
                    _ => None,
                };
                if let Some(closing) = closing {
                    if matches!(ch, '\'' | '"') && previous.is_some_and(word_char) {
                    } else {
                        if stack.len() == MAX_DEPTH {
                            return Err("dialogue quote nesting exceeds 32");
                        }
                        boundaries.push(position);
                        stack.push(Frame {
                            opening: ch,
                            closing,
                            start: position,
                            content_start: position + ch.len_utf8(),
                        });
                    }
                } else if matches!(ch, '”' | '’') && !previous.is_some_and(word_char) {
                    boundaries.push(position);
                    malformed = true;
                }
            }
        }
        if boundaries.len() > 2 * MAX_LINES * MAX_DEPTH + MAX_DEPTH {
            return Err("dialogue delimiter count exceeds bounded extraction budget");
        }
        if matches!(ch, '\n' | '\r') {
            line_start = true;
            if ch != '\n' || previous != Some('\r') {
                line_breaks = (line_breaks + 1).min(2);
            }
        } else if !ch.is_whitespace() {
            line_start = false;
            line_breaks = 0;
        }
        slashes = if ch == '\\' { slashes + 1 } else { 0 };
        previous = Some(ch);
    }
    completed.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| b.end.cmp(&a.end)));
    let mut quotes = Vec::<Quote>::new();
    for quote in completed {
        if quotes
            .last()
            .map_or(true, |previous| quote.start >= previous.end)
        {
            quotes.push(quote);
        }
        if quotes.len() > MAX_LINES {
            return Err("dialogue line count exceeds 10000");
        }
    }
    let diagnostics = if malformed || !stack.is_empty() {
        vec!["unbalanced_quote_delimiters".into()]
    } else {
        Vec::new()
    };
    Ok(ScannedQuotes {
        quotes,
        diagnostics,
        unclosed: stack.first().map(|frame| (frame.start, text.len())),
        boundaries,
    })
}

/// Maximal source scopes, including unmatched opener-to-EOF barriers. Balanced
/// descendants recovered as dialogue remain inside an unclosed parent scope.
///
/// # Errors
///
/// Returns an error for excessive input, nesting, boundary count or line count.
pub fn quotation_scopes(text: &str) -> Result<QuotationScopes, &'static str> {
    if text.len() > MAX_TEXT_BYTES {
        return Err("quotation source exceeds 16 MiB");
    }
    let scanned = scan_quotes(text)?;
    let mut spans: Vec<_> = scanned
        .quotes
        .iter()
        .map(|quote| (quote.start, quote.end))
        .chain(scanned.unclosed)
        .collect();
    spans.sort_unstable();
    let mut merged = Vec::<(usize, usize)>::new();
    for (start, end) in spans {
        if let Some(previous) = merged.last_mut().filter(|previous| start <= previous.1) {
            previous.1 = previous.1.max(end);
        } else {
            merged.push((start, end));
        }
    }
    let result = QuotationScopes {
        spans: merged,
        diagnostics: scanned.diagnostics,
        boundaries: scanned.boundaries,
        quotes: scanned.quotes,
    };
    debug_assert!(result.boundaries.windows(2).all(|pair| pair[0] < pair[1]));
    Ok(result)
}

fn words(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = None;
    for (position, ch) in text.char_indices() {
        if word_char(ch) {
            start.get_or_insert(position);
        } else if let Some(begin) = start.take() {
            found.push((begin, position));
        }
    }
    if let Some(begin) = start {
        found.push((begin, text.len()));
    }
    found
}
/// The first word of `text` when only whitespace precedes it.
fn first_word(text: &str) -> Option<(usize, usize)> {
    let start = text.char_indices().find_map(|(position, ch)| {
        if word_char(ch) {
            Some(Some(position))
        } else if ch.is_whitespace() {
            None
        } else {
            Some(None)
        }
    })??;
    let end = text[start..]
        .char_indices()
        .find(|(_, ch)| !word_char(*ch))
        .map_or(text.len(), |(position, _)| start + position);
    Some((start, end))
}

fn adverb(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_lowercase) && word.ends_with("ly")
}

fn verb_at(text: &str, names: &Names) -> Option<(usize, usize, String)> {
    let trimmed = text.trim_start();
    let base = text.len() - trimmed.len();
    let end = trimmed
        .char_indices()
        .find(|(_, ch)| !word_char(*ch))
        .map_or(trimmed.len(), |(i, _)| i);
    if end == 0 {
        return None;
    }
    let word = trimmed[..end].to_lowercase();
    if speech_verbs().contains(word.as_str()) {
        Some((base, base + end, word))
    } else if adverb(&trimmed[..end]) && names.prefix(trimmed).is_none() {
        verb_at_no_adverb(&text[base + end..]).map(|(a, b, v)| (base + end + a, base + end + b, v))
    } else {
        None
    }
}
fn verb_at_no_adverb(text: &str) -> Option<(usize, usize, String)> {
    let trimmed = text.trim_start();
    let base = text.len() - trimmed.len();
    let end = trimmed
        .char_indices()
        .find(|(_, ch)| !word_char(*ch))
        .map_or(trimmed.len(), |(i, _)| i);
    let word = trimmed[..end].to_lowercase();
    speech_verbs()
        .contains(word.as_str())
        .then_some((base, base + end, word))
}

/// Explicit cast-aware attribution. Ambiguous names have no selected speaker.
pub struct Tag {
    pub speaker: Option<String>,
    pub verb: String,
    pub start: usize,
    pub end: usize,
}
/// A speech tag following a quote, relative to the supplied fragment.
fn after_tag(text: &str, names: &Names) -> Option<Tag> {
    let clean = text.trim_start_matches(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ':'));
    let base = text.len() - clean.len();
    if let Some((name, end, verb)) = names
        .prefix(clean)
        .and_then(|name| verb_at(&clean[name.end..], names).map(|(_, end, verb)| (name, end, verb)))
    {
        return Some(Tag {
            speaker: name.speaker,
            verb,
            start: base + name.start,
            end: base + name.end + end,
        });
    }
    if let Some((0, end, verb)) = verb_at_no_adverb(clean) {
        let mut remainder = &clean[end..];
        let mut offset = end;
        let immediate = names.prefix(remainder);
        if let Some((_, b)) = immediate
            .is_none()
            .then(|| words(remainder).first().copied())
            .flatten()
            .filter(|&(a, b)| adverb(&remainder[a..b]))
        {
            offset += b;
            remainder = &clean[offset..];
        }
        if let Some(name) = immediate.or_else(|| names.prefix(remainder)) {
            return Some(Tag {
                speaker: name.speaker,
                verb,
                start: base,
                end: base + offset + name.end,
            });
        }
        return Some(Tag {
            speaker: None,
            verb,
            start: base,
            end: base + end,
        });
    }
    for (a, b) in words(clean).into_iter().take(8) {
        let verb = clean[a..b].to_lowercase();
        if speech_verbs().contains(verb.as_str()) {
            return Some(Tag {
                speaker: None,
                verb,
                start: base,
                end: base + b,
            });
        }
        if clean[..a].contains(['.', ';', '!', '?', '\n', '\r']) {
            break;
        }
    }
    None
}
/// A speech tag preceding a quote, relative to the supplied fragment.
fn before_tag(text: &str, names: &Names) -> Option<Tag> {
    let clean = text.trim_end_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, ',' | ':' | '.' | '!' | '?' | ';')
    });
    if let Some(name) = names.suffix(clean) {
        let prefix = clean[..name.start].trim_end();
        if let Some((a, b)) = words(prefix).last().copied() {
            let verb = prefix[a..b].to_lowercase();
            if speech_verbs().contains(verb.as_str()) {
                return Some(Tag {
                    speaker: name.speaker,
                    verb,
                    start: a,
                    end: name.end,
                });
            }
        }
    }
    for (a, b) in words(clean).into_iter().rev() {
        let verb = clean[a..b].to_lowercase();
        if !speech_verbs().contains(verb.as_str()) {
            continue;
        }
        let tail = clean[b..].trim();
        let tail_words: Vec<_> = tail.split_whitespace().collect();
        let allowed = tail.is_empty()
            || tail_words.len() == 1 && adverb(tail_words[0])
            || tail_words
                .first()
                .is_some_and(|word| word.eq_ignore_ascii_case("to"))
                && tail_words.len() >= 2
                && !tail.contains(['.', ';', '!', '?'])
            || tail.eq_ignore_ascii_case("that");
        if !allowed {
            continue;
        }
        let mut subject = &clean[..a];
        let immediate = names.suffix(subject);
        if let Some((adverb_start, _)) = immediate
            .is_none()
            .then(|| words(subject).last().copied())
            .flatten()
            .filter(|&(a, b)| adverb(&subject[a..b]))
        {
            subject = &subject[..adverb_start];
        }
        if let Some(name) = immediate.or_else(|| names.suffix(subject)) {
            return Some(Tag {
                speaker: name.speaker,
                verb,
                start: name.start,
                end: b,
            });
        }
        if !subject.trim().is_empty() {
            return Some(Tag {
                speaker: None,
                verb,
                start: 0,
                end: b,
            });
        }
    }
    None
}

fn continuation_tail(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.contains(',') && trimmed.chars().all(|ch| ch == ',' || ch.is_whitespace()) {
        return true;
    }
    let Some(recipient) = trimmed
        .strip_suffix(',')
        .and_then(|value| value.trim().strip_prefix("to "))
    else {
        return false;
    };
    !recipient.contains([',', '.', ';', '!', '?'])
        && (1..=4).contains(&recipient.split_whitespace().count())
}

fn lower_boundary(text: &str, position: usize) -> usize {
    let mut position = position.min(text.len());
    while !text.is_char_boundary(position) {
        position += 1;
    }
    position
}

fn upper_boundary(text: &str, position: usize) -> usize {
    let mut position = position.min(text.len());
    while !text.is_char_boundary(position) {
        position -= 1;
    }
    position
}

const THIRD_PERSON: &[&str] = &["he", "she", "they"];
const OTHER_PRONOUNS: &[&str] = &["i", "we", "you", "it"];
const TERMINATORS: &[char] = &['.', '!', '?', '\u{2026}'];
/// Titles whose period does not end a sentence.
const TITLES: &[&str] = &[
    "mr", "mrs", "ms", "dr", "st", "prof", "rev", "capt", "col", "gen", "lt", "sgt", "fr", "hon",
];
/// The most words read as one speaker's name.
const NAME_WORDS: usize = 3;

/// How a speech tag names its speaker.
#[derive(Clone, PartialEq, Debug)]
pub enum Named {
    Name(String),
    Pronoun(String),
    /// A first or second person pronoun: the tag is real but names nobody.
    Nobody,
}

struct OpenTag {
    speaker: Named,
    /// Byte range of the tag inside the fragment it was found in.
    range: std::ops::Range<usize>,
    /// Byte range of the speaker and verb alone, inside the same fragment.
    span: std::ops::Range<usize>,
    /// The tag holds nothing but the speaker, the verb and adverbs, so it is not action.
    pure: bool,
}

/// Words of `fragment` with their byte offsets, trimmed of punctuation.
fn fragment_words(fragment: &str) -> Vec<(&str, usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in fragment.char_indices().chain([(fragment.len(), ' ')]) {
        match (start, c.is_whitespace()) {
            (None, false) => start = Some(i),
            (Some(s), true) => {
                let raw = &fragment[s..i];
                let word = raw.trim_matches(|c: char| !c.is_alphanumeric());
                if !word.is_empty() {
                    let lead = raw.find(word).unwrap_or(0);
                    out.push((word, s + lead, s + lead + word.len()));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

fn capitalized(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_uppercase)
}

fn is_title(word: &str) -> bool {
    TITLES.contains(&word.to_lowercase().as_str())
}

/// Whether the word at `at` and the next one belong to one name: only a space between them, or a
/// title's period.
fn one_name(fragment: &str, all: &[(&str, usize, usize)], at: usize) -> bool {
    let gap = fragment[all[at].2..all[at + 1].1].trim();
    gap.is_empty() || (gap == "." && is_title(all[at].0))
}

/// A name as the prose spells it, in upper case.
fn spelled(fragment: &str, name: &[(&str, usize, usize)]) -> Named {
    let text = &fragment[name[0].1..name[name.len() - 1].2];
    let text: Vec<_> = text.split_whitespace().collect();
    Named::Name(text.join(" ").to_uppercase())
}

/// Byte offsets just past each mark that ends a sentence; a title's period does not.
fn sentence_ends(text: &str) -> impl DoubleEndedIterator<Item = usize> + '_ {
    text.char_indices()
        .filter(|(i, c)| {
            let word = text[..*i].rsplit(|c: char| !c.is_alphanumeric()).next();
            TERMINATORS.contains(c) && !(*c == '.' && word.is_some_and(is_title))
        })
        .map(|(i, c)| i + c.len_utf8())
}

fn is_speech_verb(word: &str) -> bool {
    speech_verbs().contains(word.to_lowercase().as_str())
}

/// Names on either side of reporting verbs, including tags without paired quotation marks.
/// Returns byte ranges in the original prose, preserving source spelling.
pub fn tagged_names(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let tokens = fragment_words(text);
    (0..tokens.len()).filter_map(move |verb| {
        if !is_speech_verb(tokens[verb].0)
            || tokens[verb].0.eq_ignore_ascii_case("called")
            || tokens[verb].0.eq_ignore_ascii_case("cried")
        {
            return None;
        }
        let mut first = verb;
        let mut last = verb;
        while first > 0
            && verb - first < NAME_WORDS
            && capitalized(tokens[first - 1].0)
            && one_name(text, &tokens, first - 1)
        {
            first -= 1;
        }
        if first < verb {
            return Some(tokens[first].1..tokens[verb - 1].2);
        }
        while last - verb < NAME_WORDS
            && tokens.get(last + 1).is_some_and(|w| capitalized(w.0))
            && one_name(text, &tokens, last)
        {
            last += 1;
        }
        (last > verb).then(|| tokens[verb + 1].1..tokens[last].2)
    })
}

/// Find a speech tag in a fragment of narration beside a quote.
fn find_tag(fragment: &str) -> Option<OpenTag> {
    let all = fragment_words(fragment);
    let verb = all.iter().position(|(w, _, _)| is_speech_verb(w))?;
    let mut first = verb;
    let mut speaker = None;
    if verb > 0 {
        let before = all[verb - 1].0;
        let lower = before.to_lowercase();
        if THIRD_PERSON.contains(&lower.as_str()) {
            speaker = Some(Named::Pronoun(lower));
            first = verb - 1;
        } else if OTHER_PRONOUNS.contains(&lower.as_str()) {
            speaker = Some(Named::Nobody);
            first = verb - 1;
        } else if capitalized(before) {
            while first > 0
                && verb - first < NAME_WORDS
                && capitalized(all[first - 1].0)
                && one_name(fragment, &all, first - 1)
            {
                first -= 1;
            }
            // A comma or dash before the verb parts it from the name.
            if first < verb {
                speaker = Some(spelled(fragment, &all[first..verb]));
            }
        }
    }
    let mut last = verb;
    if speaker.is_none() {
        while last - verb < NAME_WORDS
            && all.get(last + 1).is_some_and(|w| capitalized(w.0))
            && (last == verb || one_name(fragment, &all, last))
        {
            last += 1;
        }
        if last > verb {
            speaker = Some(spelled(fragment, &all[verb + 1..=last]));
        }
    }
    let speaker = speaker?;
    let pure = all
        .iter()
        .enumerate()
        .all(|(i, (w, _, _))| (first..=last).contains(&i) || w.to_lowercase().ends_with("ly"));
    Some(OpenTag {
        speaker,
        range: 0..0,
        span: all[first].1..all[last].2,
        pure,
    })
}

/// A tag after the quote: the first sentence of the following narration.
fn trailing_tag(fragment: &str) -> Option<OpenTag> {
    let end = sentence_ends(fragment).next().unwrap_or(fragment.len());
    let mut tag = find_tag(&fragment[..end])?;
    tag.range = 0..end;
    Some(tag)
}

/// A tag before the quote: the last sentence of the preceding narration.
fn leading_tag(fragment: &str) -> Option<OpenTag> {
    let body = fragment.trim_end_matches(|c: char| c.is_whitespace() || c == ',' || c == ':');
    let start = sentence_ends(body).next_back().unwrap_or(0);
    let mut tag = find_tag(&body[start..])?;
    tag.range = start..fragment.len();
    tag.span = tag.span.start + start..tag.span.end + start;
    Some(tag)
}

/// A direct quotation with an optional explicit tag and the range occupied by it.
/// The removal range includes adjacent adverbs only for a pure speech tag.
pub struct TaggedQuote {
    pub quote: Quote,
    pub speaker: Option<Named>,
    pub remove: Option<std::ops::Range<usize>>,
}

/// Extract explicit tags where the caller has no character list.
///
/// # Errors
///
/// Returns the quotation scanner's input or nesting limit error.
pub fn tagged_quotes(text: &str) -> Result<Vec<TaggedQuote>, &'static str> {
    let quotes = quotation_scopes(text)?.quotes;
    let mut lines = Vec::with_capacity(quotes.len());
    let mut previous = 0;
    for (i, &quote) in quotes.iter().enumerate() {
        let next = quotes.get(i + 1).map_or(text.len(), |q| q.start);
        let from = lower_boundary(text, quote.start.saturating_sub(TAG_WINDOW)).max(previous);
        let to = upper_boundary(text, (quote.end + TAG_WINDOW).min(next));
        let tag = trailing_tag(&text[quote.end..to])
            .map(|tag| (quote.end, tag))
            .or_else(|| leading_tag(&text[from..quote.start]).map(|tag| (from, tag)));
        let (speaker, remove) = match tag {
            None => (None, None),
            Some((offset, tag)) => {
                let span = if tag.pure { tag.range } else { tag.span };
                (
                    Some(tag.speaker),
                    Some(offset + span.start..offset + span.end),
                )
            }
        };
        previous = remove
            .as_ref()
            .map_or(quote.end, |range| quote.end.max(range.end));
        lines.push(TaggedQuote {
            quote,
            speaker,
            remove,
        });
    }
    Ok(lines)
}

/// How to count quoted words in books using different conventions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QuoteStyle {
    /// Double and corner quotation marks, with an open turn continuing to paragraph end.
    Paragraph,
    /// Matched pairs including single marks, with English curly double quotes continuing to EOF.
    Balanced,
}

/// Opening mark, its accepted closing marks, and whether the quote runs to the end
/// of the text when unclosed (multi-paragraph dialogue).
const QUOTE_PAIRS: &[(char, &[char], bool)] = &[
    ('"', &['"'], false),
    ('\u{201C}', &['\u{201D}'], true),
    ('\u{2018}', &['\u{2019}'], false),
    ('\u{201E}', &['\u{201C}', '\u{201D}'], false),
    ('\u{00AB}', &['\u{00BB}'], false),
    ('\u{2039}', &['\u{203A}'], false),
    ('\u{300C}', &['\u{300D}'], false),
    ('\u{300E}', &['\u{300F}'], false),
];

/// Byte offset of the first closing mark in `text`; a right single quote between two
/// letters is an apostrophe ("don\u{2019}t"), not a closer.
fn find_closer(text: &str, closers: &[char]) -> Option<usize> {
    let mut previous: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if closers.contains(&c) {
            let apostrophe = c == '\u{2019}'
                && previous.is_some_and(char::is_alphabetic)
                && chars.peek().is_some_and(|&(_, n)| n.is_alphabetic());
            if !apostrophe {
                return Some(i);
            }
        }
        previous = Some(c);
    }
    None
}

/// Text inside each quotation: straight, curly, low-9, guillemet and corner-bracket
/// pairs, scanned left to right without overlap and closed by the nearest closing mark
/// (newlines included). An opening curly double quote with no closing mark runs to the
/// end of the text (multi-paragraph dialogue); any other unpaired opening mark is skipped.
pub fn quoted_content(
    text: &str,
    style: QuoteStyle,
) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut at = 0;
    // Closer sets already known to be absent from the rest of the text.
    let mut exhausted: Vec<&'static [char]> = Vec::new();
    std::iter::from_fn(move || {
        while let Some(open) = text[at..].chars().next() {
            let Some(&(_, closers, runs_on)) = QUOTE_PAIRS.iter().find(|(o, _, _)| {
                *o == open
                    && (style == QuoteStyle::Balanced
                        || matches!(open, '"' | '“' | '«' | '「' | '『'))
            }) else {
                at += open.len_utf8();
                continue;
            };
            let body = at + open.len_utf8();
            at = body;
            if exhausted.contains(&closers) {
                if runs_on || style == QuoteStyle::Paragraph {
                    at = text.len();
                    return Some(body..text.len());
                }
                continue;
            }
            match find_closer(&text[body..], closers) {
                Some(len) => {
                    let close_len = text[body + len..].chars().next().map_or(1, char::len_utf8);
                    at = body + len + close_len;
                    return Some(body..body + len);
                }
                None => {
                    exhausted.push(closers);
                    if runs_on || style == QuoteStyle::Paragraph {
                        at = text.len();
                        return Some(body..text.len());
                    }
                }
            }
        }
        None
    })
}

/// Byte spans of quoted speech in one paragraph, sorted and non-overlapping.
///
/// # Errors
///
/// Returns the same bounds errors as the quotation scanner.
pub fn narration_mask(text: &str) -> Result<Vec<(usize, usize)>, &'static str> {
    let mut spans: Vec<_> = quotation_scopes(text)?
        .quotes
        .into_iter()
        .map(|quote| (quote.start, quote.end))
        .collect();
    let (mut guillemet, mut curly, mut last_straight) = (None, None, None);
    let (mut straight, mut marks) = (0usize, 0usize);
    for (offset, ch) in text.char_indices() {
        match ch {
            '\u{ab}' => {
                marks += 1;
                guillemet.get_or_insert(offset);
            }
            '\u{bb}' => {
                if let Some(open) = guillemet.take() {
                    spans.push((open, offset + ch.len_utf8()));
                }
            }
            '\u{201c}' => {
                marks += 1;
                curly = Some(offset);
            }
            '\u{201d}' => curly = None,
            '"' => {
                marks += 1;
                straight += 1;
                last_straight = Some(offset);
            }
            _ => {}
        }
    }
    if let Some(open) = guillemet.or(curly) {
        spans.push((open, text.len()));
    }
    if let Some(open) = last_straight.filter(|_| straight % 2 == 1) {
        spans.push((open, text.len()));
    }
    let lead = text.trim_start();
    if marks == 0 && (lead.starts_with('\u{2014}') || lead.starts_with('\u{2015}')) {
        spans.push((text.len() - lead.len(), text.len()));
    }
    spans.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    Ok(merged)
}

/// Last two distinct speakers, most recent first. Records only named turns.
#[derive(Default)]
pub struct SpeakerHistory {
    last: Option<String>,
    before_last: Option<String>,
}

impl SpeakerHistory {
    /// Include an attribution from explicit evidence or a model.
    pub fn record(&mut self, name: &str) {
        if self.last.as_deref() != Some(name) {
            self.before_last = self.last.replace(name.to_owned());
        }
    }
}

/// The evidence used to choose a draft cue. Only a name is explicit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CueBasis {
    Name,
    Pronoun(String),
    Proximity,
    SameParagraph,
    Alternation,
    Unattributed,
}

impl SpeakerHistory {
    /// Resolve an open-cast tag for review, carrying turn order across paragraphs.
    pub fn cue(&mut self, tag: Option<Named>, same_paragraph: bool) -> (Option<String>, CueBasis) {
        let (name, basis) = match tag {
            Some(Named::Name(name)) => (Some(name), CueBasis::Name),
            Some(Named::Pronoun(word)) => (self.last.clone(), CueBasis::Pronoun(word)),
            Some(Named::Nobody) | None if same_paragraph => {
                (self.last.clone(), CueBasis::SameParagraph)
            }
            Some(Named::Nobody) | None if self.before_last.is_some() => {
                (self.before_last.clone(), CueBasis::Alternation)
            }
            Some(Named::Nobody) | None => (None, CueBasis::Unattributed),
        };
        if let Some(name) = &name {
            self.record(name);
        }
        (name, basis)
    }
}

/// Speech tag evidence for one quotation with a known cast.
pub struct CastTurn<'a> {
    pub quote: Quote,
    pub conflict: bool,
    pub unresolved: bool,
    pub trailing: bool,
    chosen: Option<Tag>,
    before: &'a str,
    after: &'a str,
    names: &'a Names,
}

impl CastTurn<'_> {
    /// The resolved explicit tag, when adjacent tags agree.
    pub fn tag(&self) -> Option<&Tag> {
        self.chosen.as_ref()
    }

    /// The sole nearby name, or the other speaker by turn order.
    pub fn infer(&self, history: &SpeakerHistory) -> Option<(String, CueBasis)> {
        if self.conflict || self.unresolved || self.chosen.is_some() {
            return None;
        }
        let mut candidates = self.names.in_text(self.before);
        candidates.extend(self.names.in_text(self.after));
        match candidates.len() {
            1 => candidates
                .into_iter()
                .next()
                .map(|name| (name, CueBasis::Proximity)),
            0 => history
                .before_last
                .clone()
                .map(|name| (name, CueBasis::Alternation)),
            _ => None,
        }
    }
}

/// Read each tag once, sharing an interrupted line's tag only when the punctuation continues it.
pub fn cast_turns<'a>(
    text: &'a str,
    quotes: &'a [Quote],
    names: &'a Names,
) -> impl Iterator<Item = CastTurn<'a>> {
    let mut previous_after = None::<(usize, usize)>;
    quotes.iter().enumerate().map(move |(position, quote)| {
        let lo =
            lower_boundary(text, quote.start.saturating_sub(TAG_WINDOW)).max(if position == 0 {
                0
            } else {
                quotes[position - 1].end
            });
        let hi = upper_boundary(text, quote.end.saturating_add(TAG_WINDOW))
            .min(quotes.get(position + 1).map_or(text.len(), |q| q.start));
        let before = text.get(lo..quote.start).unwrap_or_default();
        let after = text.get(quote.end..hi).unwrap_or_default();
        let mut pre = before_tag(before, names);
        if let Some(tag) = &mut pre {
            tag.start += lo;
            tag.end += lo;
        }
        let mut post = after_tag(after, names);
        if let Some(tag) = &mut post {
            tag.start += quote.end;
            tag.end += quote.end;
        }
        let prior_after = previous_after;
        if pre.as_ref().is_some_and(|tag| {
            prior_after == Some((tag.start, tag.end))
                && !continuation_tail(text.get(tag.end..quote.start).unwrap_or_default())
        }) {
            pre = None;
        }
        previous_after = post.as_ref().map(|tag| (tag.start, tag.end));
        let unresolved = pre.as_ref().is_some_and(|tag| tag.speaker.is_none())
            || post.as_ref().is_some_and(|tag| tag.speaker.is_none());
        let conflict = matches!((&pre,&post), (Some(a),Some(b)) if a.speaker.is_some() && b.speaker.is_some() && a.speaker != b.speaker);
            let proximity_before = if prior_after.is_some() {
                before
                    .rfind(['.', '!', '?', '\n', '\r'])
                    .map_or("", |position| &before[position + 1..])
            } else {
                before
            };

        let trailing = post.is_some();
        let chosen = if unresolved || conflict { None } else { post.or(pre) };
        CastTurn {
            quote: *quote,
            conflict,
            unresolved,
            trailing,
            chosen,
            before: proximity_before,
            after,
            names,
        }
    })
}

/// Case-insensitive ` that ` / ` about ` markers of one sentence, found in a
/// single pass so that each name hit answers the complement test in O(1).
struct SentenceMarkers {
    /// Start of the last marker preceded by a space and ended by a space or
    /// the sentence end.
    last_spaced: Option<usize>,
    /// End of the sentence without trailing whitespace.
    trimmed_end: usize,
}

impl SentenceMarkers {
    const WORDS: [&'static [u8]; 2] = [b"that", b"about"];

    fn new(text: &str, begin: usize, end: usize) -> Self {
        let trimmed_end = begin + text[begin..end].trim_end().len();
        let bytes = text.as_bytes();
        let mut found = Self {
            last_spaced: None,
            trimmed_end,
        };
        for position in begin + 1..trimmed_end {
            if bytes[position - 1] == b' ' && found.marker_at(bytes, position) {
                found.last_spaced = Some(position);
            }
        }
        found
    }

    fn marker_at(&self, bytes: &[u8], position: usize) -> bool {
        Self::WORDS.iter().any(|word| {
            let stop = position + word.len();
            stop <= self.trimmed_end
                && bytes[position..stop].eq_ignore_ascii_case(word)
                && (stop == self.trimmed_end || bytes[stop] == b' ')
        })
    }

    /// Whether the text after `verb_end` contains a `that` or `about` word:
    /// either right after its leading whitespace or after a single space.
    fn follows(&self, text: &str, verb_end: usize) -> bool {
        if self
            .last_spaced
            .is_some_and(|position| position >= verb_end)
        {
            return true;
        }
        let lead = text[verb_end..self.trimmed_end].trim_start();
        let first = self.trimmed_end - lead.len();
        first < self.trimmed_end && self.marker_at(text.as_bytes(), first)
    }
}

/// A named indirect report in a sentence outside direct quotation scopes.
pub struct IndirectReport {
    pub speaker: String,
    pub verb: String,
    pub span: [usize; 2],
    pub tag_end: usize,
}

/// Extract reported speech in source-ordered sentences, respecting the caller's remaining line budget.
///
/// # Errors
///
/// Returns an error for invalid byte ranges or too many reports.
pub fn indirect_reports(
    text: &str,
    names: &Names,
    scopes: &[(usize, usize)],
    sentences: impl IntoIterator<Item = (usize, usize)>,
    remaining: usize,
) -> Result<Vec<IndirectReport>, &'static str> {
    let mut reports = Vec::new();
    let mut quote_position = 0;
    for (begin, end) in sentences {
        let sentence = text.get(begin..end).ok_or("invalid sentence span")?;
        let mut sentence_markers = None;
        for (a, ch) in sentence.char_indices() {
            if !word_char(ch) || sentence[..a].chars().next_back().is_some_and(name_char) {
                continue;
            }
            let start = begin + a;
            while scopes
                .get(quote_position)
                .is_some_and(|scope| scope.1 <= start)
            {
                quote_position += 1;
            }
            if scopes
                .get(quote_position)
                .is_some_and(|scope| scope.0 <= start)
            {
                continue;
            }
            let Some(actor) = names.prefix(&text[start..end]) else {
                continue;
            };
            let Some(speaker) = actor.speaker else {
                continue;
            };
            let rest = &text[start + actor.end..end];
            let Some((vstart, vend)) = first_word(rest) else {
                continue;
            };
            let verb = rest[vstart..vend].to_lowercase();
            if ![
                "told",
                "informed",
                "explained",
                "mentioned",
                "reminded",
                "assured",
                "convinced",
                "warned",
                "said",
                "whispered",
            ]
            .contains(&verb.as_str())
            {
                continue;
            }
            let markers =
                sentence_markers.get_or_insert_with(|| SentenceMarkers::new(text, begin, end));
            if !markers.follows(text, start + actor.end + vend) {
                continue;
            }
            let content_end = scopes
                .get(quote_position)
                .filter(|scope| scope.0 > start && scope.0 < end)
                .map_or(end, |scope| scope.0);
            let original = text[start..content_end].trim_end();
            if original.len() <= actor.end + vend {
                continue;
            }
            let stop = start + original.len();

            if reports.len() >= remaining.min(MAX_LINES) {
                return Err("dialogue line count exceeds 10000");
            }
            reports.push(IndirectReport {
                speaker,
                verb,
                span: [start, stop],
                tag_end: start + actor.end + vend,
            });
            break;
        }
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nested_quote_does_not_end_its_parents_scope_for_an_indirect_report() {
        let text = "“She said ‘it is late’. Mara said that the river rose.” Éva said. Mara said that dawn had come.";
        let scopes = quotation_scopes(text).unwrap();
        let split = text.find("Mara said that dawn").unwrap();
        let sentences = [(0, split), (split, text.len())];
        let cast = Names::new(&["Mara".into(), "Éva".into()]);
        let turns = cast_turns(text, &scopes.quotes, &cast).collect::<Vec<_>>();
        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].tag().and_then(|tag| tag.speaker.as_deref()),
            Some("Éva")
        );
        let read = indirect_reports(text, &cast, &scopes.spans, sentences, 1).unwrap();
        assert_eq!(read.len(), 1);
        let [start, end] = read[0].span;
        assert_eq!(&text[start..end], "Mara said that dawn had come.");
        assert!(indirect_reports(text, &cast, &scopes.spans, sentences, 0).is_err());
    }

    #[test]
    fn a_place_called_home_and_a_day_cried_away_are_not_speaker_names() {
        let text = "They called Paris home. They cried Tuesday away. “Look,” said Éva.";
        let names = tagged_names(text)
            .map(|span| &text[span])
            .collect::<Vec<_>>();
        assert_eq!(names, ["Éva"]);
    }

    #[test]
    fn source_tags_and_scopes_keep_byte_offsets() {
        let text = "🌧 “Go,” Maria said quietly. “Wait,” he said.";
        let lines = tagged_quotes(text).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].speaker, Some(Named::Name("MARIA".into())));
        assert_eq!(lines[1].speaker, Some(Named::Pronoun("he".into())));
        assert_eq!(
            &text[lines[0].quote.content_start..lines[0].quote.content_end],
            "Go,"
        );
        assert!(tagged_quotes("She started, “but").unwrap().is_empty());
    }
}
