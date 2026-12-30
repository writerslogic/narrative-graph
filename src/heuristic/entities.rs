pub(super) mod coreference;
pub(super) mod gender;
pub(super) mod given;
pub(super) mod identities;
pub(super) mod ids;
pub(super) mod kinds;
pub(super) mod names;
mod nouns;
pub(super) mod register;
pub(super) mod variants;
use super::dialogue::quotes::QuoteMap;
use super::pack::{eq_ci, lists, LanguagePack};
use super::segment;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

/// A source mention with a half-open byte range in the input.
#[derive(Debug, Clone)]
pub struct EntityCandidate {
    pub text: String,
    pub normalized: String,
    pub start: usize,
    pub end: usize,
    /// A pronoun whose normalized name identifies its referent.
    pub pronoun: bool,
    pub quoted: bool,
    /// The caller's confidence when its resolved evidence, not the text, identified this mention.
    pub supplied: Option<f32>,
}

/// Extract English entities and resolve pronouns within one sentence using the supplied aliases.
pub fn extract_entities(text: &str, aliases: &BTreeMap<String, String>) -> Vec<EntityCandidate> {
    let pack = &super::pack::ENGLISH;
    let quotes = QuoteMap::default();
    let mut entities = named_mentions(text, aliases, pack, &quotes);
    entities.extend(resolve_pronouns(text, pack, &entities));
    entities.sort_by_key(|m| m.start);
    entities
}

// Learn the register from source spellings before aliases or pronouns change a name.
pub fn mentions_for_register(text: &str, pack: &LanguagePack) -> Vec<EntityCandidate> {
    extract_capitalized_entities(text, pack)
}

pub(super) fn named_mentions(
    text: &str,
    aliases: &BTreeMap<String, String>,
    pack: &LanguagePack,
    quotes: &QuoteMap,
) -> Vec<EntityCandidate> {
    let mut entities = extract_capitalized_entities(text, pack);
    for entity in &mut entities {
        if let Some(canonical) = aliases.get(&entity.text) {
            entity.normalized = canonical.clone();
        }
    }

    // Lexicon matches already carry canonical names. A second surface lookup could overwrite them.
    entities.extend(lexicon_mentions(text, aliases, &entities));
    entities.sort_by_key(|e| e.start);
    for entity in &mut entities {
        entity.quoted = quotes.inside(entity.start);
    }

    entities
}

fn is_title_word(word: &str, next: Option<&str>, pack: &LanguagePack) -> bool {
    if lists(pack.honorific_qualifiers, word) {
        return next.is_some_and(|n| lists(pack.honorifics, n));
    }
    lists(pack.honorifics, word)
}

fn strip_honorifics<'a>(entity: &'a str, pack: &LanguagePack) -> &'a str {
    let mut rest = entity;

    while let Some((head, tail)) = rest.split_once(' ') {
        if name_word_count(tail, pack) < 2 || !is_title_word(head, tail.split(' ').next(), pack) {
            break;
        }
        rest = tail;
    }

    rest
}

fn name_word_count(run: &str, pack: &LanguagePack) -> usize {
    run.split(' ')
        .filter(|w| !lists(pack.name_particles, w))
        .count()
}

/// Whether a word here opens a sentence, or a clause when `clause` is set.
pub(super) fn opens_at(text: &str, word_start: usize, clause: bool) -> bool {
    let before = text[..word_start].trim_end();
    let quoted = before.ends_with(OPENING_MARKS);
    let before = before.trim_end_matches(|c: char| c.is_whitespace() || OPENING_MARKS.contains(&c));
    let gap = &text[before.len()..word_start];
    if before.is_empty() || segment::holds_blank_line(gap) {
        return true;
    }
    before.ends_with(['.', '!', '?', '\u{2026}'])
        || quoted && (clause || before.ends_with(','))
        || clause
            && (before.ends_with(['\u{2014}', '\u{2013}', ':', ';']) || before.ends_with("--"))
}

const OPENING_MARKS: [char; 12] = [
    '"', '\'', '\u{201C}', '\u{2018}', '\u{201E}', '\u{201A}', '\u{AB}', '\u{BB}', '(', '[', '_',
    '*',
];

/// Whether a capitalized word that could begin a name is an ordinary word opening a sentence, or
/// following one that does.
fn is_opener(
    text: &str,
    word: &str,
    word_start: usize,
    after_opener: bool,
    pack: &LanguagePack,
) -> bool {
    if lists(pack.function_words, word) {
        return true;
    }
    if !lists(pack.sentence_openers, word) {
        return false;
    }
    let joins = lists(pack.determiners, word)
        || lists(pack.possessive_pronouns, word)
        || lists(pack.deictic_pronouns, word);
    after_opener || opens_at(text, word_start, !joins)
}

/// “Will you sit down?” and “May I?” ask; they name nobody.
fn asks(word: &str, rest: &str, pack: &LanguagePack) -> bool {
    let next = rest.trim_start().split(|c: char| !c.is_alphabetic()).next();
    matches!(word, "Will" | "May")
        && next.is_some_and(|next| {
            matches!(next, "I" | "you" | "we" | "there")
                || lists(pack.pronouns, next)
                || lists(pack.determiners, next)
        })
}

fn push_entity(entities: &mut Vec<EntityCandidate>, run: &Run<'_>, pack: &LanguagePack) {
    if let [word] = run.words.as_slice() {
        if is_pronoun(word, pack) {
            return;
        }
    }
    let name = run.words.join(" ");
    entities.push(EntityCandidate {
        normalized: normalize_entity(strip_honorifics(&name, pack)),
        text: name,
        start: run.start,
        end: run.end,
        pronoun: false,
        quoted: false,
        supplied: None,
    });
}

impl EntityCandidate {
    /// The mention reduced to these words of its text.
    pub(super) fn narrowed(
        &self,
        source: &str,
        words: Range<usize>,
        aliases: &BTreeMap<String, String>,
        pack: &LanguagePack,
    ) -> Self {
        let mut start = self.start;
        let mut end = self.start;
        let mut kept = Vec::new();
        for (i, word) in self.text.split(' ').enumerate().take(words.end) {
            let Some(at) = source[end..self.end].find(word) else {
                return self.clone();
            };
            if i == words.start {
                start = end + at;
            }
            end += at + word.len();
            if i >= words.start {
                kept.push(word);
            }
        }
        let text = kept.join(" ");
        Self {
            normalized: aliases
                .get(&text)
                .cloned()
                .unwrap_or_else(|| normalize_entity(strip_honorifics(&text, pack))),
            text,
            start,
            end,
            ..self.clone()
        }
    }
}

/// A name as written, on one line and without emphasis marks.
pub(super) fn surface(source: &str) -> Cow<'_, str> {
    let mut words = source
        .split_whitespace()
        .map(|word| word.trim_matches(['_', '*']));
    let first = words.next().unwrap_or_default();
    let Some(second) = words.next() else {
        return Cow::Borrowed(first);
    };
    let mut name = String::with_capacity(source.len());
    name.push_str(first);
    for word in std::iter::once(second).chain(words) {
        name.push(' ');
        name.push_str(word);
    }
    Cow::Owned(name)
}

/// Whether a word is a pronoun rather than a name, whatever its case. “US” is a country.
fn is_pronoun(word: &str, pack: &LanguagePack) -> bool {
    word != "US" && (lists(pack.pronouns, word) || lists(pack.deictic_pronouns, word))
}

fn is_separator(c: char) -> bool {
    c == '.' || is_hard_break(c)
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

/// Whether an apostrophe continues a name, as in “O'Hara” and “d'Arcy” but not “JUDY'S”.
fn joins_name(text: &str, at: usize, c: char, pack: &LanguagePack) -> bool {
    if c == '.' {
        let head = text[..at].rsplit(|c: char| !c.is_alphabetic()).next();
        return matches!(
            (
                head.map(str::to_lowercase).as_deref(),
                following_letters(&text[at + 1..])
            ),
            (Some("ph" | "m"), "D") | (Some("sig"), "ra" | "na") | (Some("dott" | "prof"), "ssa")
        );
    }
    if !is_apostrophe(c) || !text[..at].ends_with(char::is_alphabetic) {
        return false;
    }
    if is_elision(&text[..at], pack) {
        return false;
    }
    let tail = following_letters(&text[at + c.len_utf8()..]);
    tail.starts_with(char::is_uppercase)
        && !matches!(tail, "S" | "T" | "D" | "M" | "LL" | "RE" | "VE")
}

/// Whether the letters ending `before` are an elided word such as the French “d” of “d'Élodie”.
fn is_elision(before: &str, pack: &LanguagePack) -> bool {
    let start = before.rfind(|c: char| !c.is_alphabetic()).map_or(0, |i| {
        i + before[i..].chars().next().map_or(1, char::len_utf8)
    });
    let word = &before[start..];
    !pack.elisions.is_empty() && pack.elisions.iter().any(|e| word.to_lowercase() == *e)
}

fn following_letters(text: &str) -> &str {
    &text[..text
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(text.len())]
}

/// Whether `word`, ending before `c`, is capitalized as a name is. The halves of a contraction
/// such as “ISN'T” are not.
fn is_name_word(text: &str, start: usize, word: &str, c: char, pack: &LanguagePack) -> bool {
    if is_apostrophe(c) && is_elision(word, pack) {
        return false;
    }
    let elided = || {
        word.split_once(is_apostrophe)
            .is_some_and(|(article, name)| {
                matches!(article, "d" | "l" | "dell" | "dall")
                    && name.starts_with(char::is_uppercase)
            })
    };
    if !word.starts_with(char::is_uppercase) && !elided() {
        return false;
    }
    if let Some(head) = text[..start].strip_suffix(is_apostrophe) {
        if head.ends_with(char::is_alphabetic) && !is_elision(head, pack) {
            return false;
        }
    }
    let negated = is_apostrophe(c)
        && word.ends_with(['n', 'N'])
        && following_letters(&text[start + word.len() + c.len_utf8()..]).eq_ignore_ascii_case("t");
    !negated
}

fn is_hard_break(c: char) -> bool {
    match c {
        '-' | '.' | '&' | '\u{2010}' | '\u{2011}' => false,
        '\u{ab}' | '\u{bb}' | '\u{a1}' | '\u{bf}' => true,
        '\u{2010}'..='\u{205e}' | '\u{3000}'..='\u{303f}' => true,
        c => c.is_ascii_punctuation(),
    }
}

/// Adjacent capitalized words, with the particles between them.
#[derive(Default)]
struct Run<'t> {
    words: Vec<&'t str>,
    /// Trailing words that stay only if another capitalized word follows.
    pending: usize,
    start: usize,
    end: usize,
}

impl Run<'_> {
    fn close(&mut self, entities: &mut Vec<EntityCandidate>, pack: &LanguagePack) {
        self.words.truncate(self.words.len() - self.pending);
        self.pending = 0;
        if !self.words.is_empty() {
            push_entity(entities, self, pack);
            self.words.clear();
        }
    }

    fn is_title(&self, pack: &LanguagePack) -> bool {
        self.words
            .iter()
            .all(|w| lists(pack.honorifics, w) || lists(pack.honorific_qualifiers, w))
    }

    /// Whether `word` is the day something happened to the person named before it.
    fn meets_day(&self, word: &str, after: &str, pack: &LanguagePack) -> bool {
        lists(pack.temporal_names, word)
            && after.split_whitespace().next().is_some_and(|next| {
                let next = next.trim_end_matches(|c: char| !c.is_alphabetic());
                DAY_PARTS.contains(&next)
            })
    }

    /// Whether a capitalized word cannot continue this name, as in shouted or title-case text and
    /// where a line without punctuation ends: “GIVE HER YOUR ARM”. “On Monday Miss Vane” names
    /// Miss Vane.
    fn ends_before(&self, word: &str, wrapped: bool, pack: &LanguagePack) -> bool {
        let shouted = !word.contains(char::is_lowercase);
        is_pronoun(word, pack)
            || segment::is_section(word, pack) && (shouted || wrapped)
            || matches!(word, "Mr" | "Mrs" | "Miss" | "Ms") && !self.is_title(pack)
            || lists(pack.function_words, word) && (shouted || !self.is_title(pack))
            || wrapped && lists(pack.sentence_openers, word) && !self.is_title(pack)
    }
}

/// Words that make a weekday before them a time, as in “I met Colonel Vane Monday morning”.
const DAY_PARTS: &[&str] = &["morning", "afternoon", "evening", "night", "last", "next"];

/// Whether the word at `at` dates what happens, as in “the 18th of June” and “in December Anna
/// called”, rather than naming a person.
pub(super) fn is_dated(text: &str, at: usize, word: &str, pack: &LanguagePack) -> bool {
    if !lists(pack.temporal_names, word) {
        return false;
    }
    let mut before = text[..at].split_whitespace().rev();
    match before.next() {
        Some("of") => before.next().is_some_and(|day| {
            day.starts_with(|c: char| c.is_ascii_digit())
                || [
                    "day",
                    "week",
                    "end",
                    "beginning",
                    "middle",
                    "night",
                    "morning",
                    "evening",
                ]
                .contains(&day)
        }),
        Some(word) => [
            "in", "In", "on", "On", "last", "Last", "next", "Next", "since", "Since", "until",
        ]
        .contains(&word),
        None => false,
    }
}

/// Words that make a name of "the" before them: "Aldric the Bold", "Haldor the Second".
#[rustfmt::skip]
const BYNAMES: &[&str] = &[
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
    "eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth", "sixteenth", "great", "elder",
    "younger", "bold", "brave", "wise", "good", "bad", "fair", "just", "pious", "cruel", "terrible",
    "mad", "magnificent", "unready", "conqueror", "confessor", "lionheart", "black", "white", "red",
    "grey", "gray", "tall", "short", "fat", "lame", "blind", "bald", "strong", "silent", "quiet",
    "old", "young", "kind", "meek", "merciless", "fearless",
];

/// Suffixes a comma can divide from the name: "Ada Voss, Ph.D.".
const COMMA_SUFFIXES: &[&str] = &["ph.d", "m.d", "esq", "esquire", "jr", "sr"];

const NICKNAME_MARKS: &[(char, char)] = &[
    ('\u{201C}', '\u{201D}'),
    ('\u{2018}', '\u{2019}'),
    ('"', '"'),
    ('\'', '\''),
    ('(', ')'),
];

/// Joins the parts of one name that punctuation or "the" divides: a nickname between a given name and
/// a surname ("James \u{201C}Bones\u{201D} Orsick", "William (Bill) Brandle") and a byname.
fn join_monikers(
    text: &str,
    entities: Vec<EntityCandidate>,
    pack: &LanguagePack,
) -> Vec<EntityCandidate> {
    let mut joined: Vec<EntityCandidate> = Vec::with_capacity(entities.len());
    let mut rest = entities.iter().cloned().peekable();
    while let Some(mut entity) = rest.next() {
        let gap = |a: &EntityCandidate, b: &EntityCandidate| text.get(a.end..b.start).unwrap_or("");
        let mut words = entity.text.clone();
        if let Some(nickname) = rest.peek().cloned() {
            let marks = NICKNAME_MARKS.iter().find(|(open, _)| {
                gap(&entity, &nickname)
                    .strip_prefix(' ')
                    .is_some_and(|mark| mark.chars().eq([*open]))
            });
            let surname = marks.and_then(|_| rest.clone().nth(1));
            if let (Some((_, close)), Some(surname)) = (marks, surname) {
                if gap(&nickname, &surname).chars().eq([*close, ' ']) {
                    words = format!("{words} {} {}", nickname.text, surname.text);
                    entity.end = surname.end;
                    rest.next();
                    rest.next();
                }
            }
        }
        if let Some(byname) = rest.peek() {
            if gap(&entity, byname) == " the "
                && BYNAMES.iter().any(|word| eq_ci(&byname.text, word))
            {
                words = format!("{words} the {}", byname.text);
                entity.end = byname.end;
                rest.next();
            }
        }
        if let Some(suffix) = rest.peek() {
            if gap(&entity, suffix) == ", " && COMMA_SUFFIXES.iter().any(|s| eq_ci(&suffix.text, s))
            {
                words = format!("{words} {}", suffix.text);
                entity.end = suffix.end;
                rest.next();
            }
        }
        if words != entity.text {
            entity.normalized = normalize_entity(strip_honorifics(&words, pack));
            entity.text = words;
        }
        joined.push(entity);
    }
    joined
}

fn extract_capitalized_entities(text: &str, pack: &LanguagePack) -> Vec<EntityCandidate> {
    let mut entities = Vec::new();
    let mut run = Run::default();
    let mut word_start = None;
    let mut line_breaks = 0;
    let mut wrapped = false;
    let mut after_opener = false;

    let sentinel = std::iter::once((text.len(), ' '));
    for (byte_pos, c) in text.char_indices().chain(sentinel) {
        let dash =
            c == '-' && (text[..byte_pos].ends_with('-') || text[byte_pos + 1..].starts_with('-'));
        if !(c.is_whitespace() || dash || (is_separator(c) && !joins_name(text, byte_pos, c, pack)))
        {
            if word_start.is_none() {
                word_start = Some(byte_pos);
                wrapped = line_breaks > 0;
            }
            line_breaks = 0;
            continue;
        }
        if let Some(start) = word_start.take() {
            let word = &text[start..byte_pos];
            let name = is_name_word(text, start, word, c, pack)
                || !run.words.is_empty()
                    && word.split_once('-').is_some_and(|(article, rest)| {
                        matches!(article, "al" | "el" | "ul")
                            && rest.starts_with(char::is_uppercase)
                    });
            if name
                && !run.words.is_empty()
                && (run.ends_before(word, wrapped, pack)
                    || run.meets_day(word, &text[byte_pos..], pack)
                    || matches!(run.words.as_slice(), [day] if is_dated(text, run.start, day, pack)))
            {
                run.close(&mut entities, pack);
                after_opener = wrapped;
            }
            let opener = name
                && run.words.is_empty()
                && (is_pronoun(word, pack)
                    && !lists(pack.possessive_pronouns, word)
                    && !(word == "I" && c == '.')
                    || word == "O" && c != '.'
                    || c.is_whitespace() && asks(word, &text[byte_pos..], pack)
                    || is_opener(text, word, start, after_opener, pack));
            after_opener = opener && !lists(pack.determiners, word) && c.is_whitespace();
            let noun = name
                && !opener
                && nouns::is_common_noun(text, start, word, run.words.last().copied(), pack);
            if name && !opener && !noun {
                if run.words.is_empty() {
                    run.start = start;
                }
                run.pending = 0;
                run.words.push(word);
                run.end = byte_pos;
            } else if !run.words.is_empty() && c.is_whitespace() && lists(pack.name_particles, word)
            {
                run.words.push(word);
                run.pending += 1;
            } else {
                run.close(&mut entities, pack);
            }
        }
        line_breaks += usize::from(c == '\n');
        let markup = matches!(c, '_' | '*') && run.is_title(pack);
        if is_hard_break(c) && !markup || dash || line_breaks > 1 {
            run.close(&mut entities, pack);
        }
    }
    run.close(&mut entities, pack);
    join_compounds(&mut entities, text, pack);
    join_monikers(text, entities, pack)
}

/// Join names that a place or organization noun extends across a possessive or “of”, as in
/// “Saint Jude's Hospital” and “House of Ash”.
fn join_compounds(entities: &mut Vec<EntityCandidate>, text: &str, pack: &LanguagePack) {
    let is_head = |word: &str| lists(pack.place_heads, word) || lists(pack.org_heads, word);
    let mut i = 0;
    while i + 1 < entities.len() {
        let (first, second) = (&entities[i], &entities[i + 1]);
        let link = &text[first.end..second.start];
        let spaced =
            link.ends_with(char::is_whitespace) && link.bytes().filter(|&b| b == b'\n').count() < 2;
        let linker = match link.trim_end() {
            mark @ ("'s" | "\u{2019}s" | "'S" | "\u{2019}S")
                if second.text.rsplit(' ').next().is_some_and(is_head) =>
            {
                Some(mark.to_string())
            }
            of if link.starts_with(char::is_whitespace)
                && of.trim_start().eq_ignore_ascii_case("of")
                && is_head(&first.text) =>
            {
                Some(format!(" {}", of.trim_start()))
            }
            _ => None,
        };
        if let Some(linker) = linker.filter(|_| spaced) {
            let name = format!("{}{linker} {}", first.text, second.text);
            let end = second.end;
            let first = &mut entities[i];
            first.normalized = normalize_entity(&name);
            first.text = name;
            first.end = end;
            entities.remove(i + 1);
        } else {
            i += 1;
        }
    }
}

fn lexicon_mentions(
    text: &str,
    aliases: &BTreeMap<String, String>,
    existing: &[EntityCandidate],
) -> Vec<EntityCandidate> {
    let mut keys: Vec<(&String, &String)> = aliases
        .iter()
        .filter(|(key, _)| !key.is_empty() && !key.chars().any(char::is_uppercase))
        .collect();
    if keys.is_empty() {
        return Vec::new();
    }
    keys.sort_by(|a, b| {
        b.0.chars()
            .count()
            .cmp(&a.0.chars().count())
            .then_with(|| a.0.cmp(b.0))
    });

    let mut found: Vec<EntityCandidate> = Vec::new();

    for (key, canonical) in keys {
        for (start, _) in text.char_indices() {
            if !is_word_boundary(text[..start].chars().next_back()) {
                continue;
            }
            let Some(end) = match_phrase(text, start, key) else {
                continue;
            };
            if !is_word_boundary(text[end..].chars().next()) {
                continue;
            }
            let overlaps = |m: &EntityCandidate| start < m.end && m.start < end;
            if existing.iter().any(overlaps) || found.iter().any(overlaps) {
                continue;
            }
            found.push(EntityCandidate {
                text: text[start..end].to_string(),
                normalized: canonical.clone(),
                start,
                end,
                pronoun: false,
                quoted: false,
                supplied: None,
            });
        }
    }

    found
}

fn is_word_boundary(c: Option<char>) -> bool {
    !c.is_some_and(char::is_alphanumeric)
}

// Unicode lowercasing can change byte lengths. All offsets must address the original text.
fn match_phrase(text: &str, start: usize, key: &str) -> Option<usize> {
    let mut end = start;
    let mut want = key.chars();

    for got in text[start..].chars() {
        for lowered in got.to_lowercase() {
            if want.next()? != lowered {
                return None;
            }
        }
        end += got.len_utf8();
        if want.as_str().is_empty() {
            return Some(end);
        }
    }

    None
}

#[derive(Debug)]
pub(super) struct Pronoun {
    pub text: &'static str,
    pub start: usize,
    pub end: usize,
}

impl Pronoun {
    pub fn mention(&self, name: &str) -> EntityCandidate {
        EntityCandidate {
            text: self.text.to_string(),
            normalized: name.to_string(),
            start: self.start,
            end: self.end,
            pronoun: true,
            quoted: false,
            supplied: None,
        }
    }
}

pub(super) fn extract_pronouns(text: &str, pack: &LanguagePack) -> Vec<Pronoun> {
    let mut found = Vec::new();

    let mut word_start: Option<usize> = None;
    let sentinel = std::iter::once((text.len(), ' '));
    for (byte_pos, c) in text.char_indices().chain(sentinel) {
        if c.is_alphabetic() {
            word_start.get_or_insert(byte_pos);
            continue;
        }
        if let Some(start) = word_start.take() {
            let word = &text[start..byte_pos];
            if let Some(pronoun) = pack.pronouns.iter().find(|p| eq_ci(word, p)) {
                found.push(Pronoun {
                    text: pronoun,
                    start,
                    end: byte_pos,
                });
            }
        }
    }

    found
}

fn resolve_pronouns(
    text: &str,
    pack: &LanguagePack,
    mentions: &[EntityCandidate],
) -> Vec<EntityCandidate> {
    extract_pronouns(text, pack)
        .into_iter()
        .filter_map(|pronoun| {
            if mentions
                .iter()
                .any(|m| pronoun.start < m.end && m.start < pronoun.end)
            {
                return None;
            }
            let name = mentions.iter().rev().find(|m| m.end <= pronoun.start)?;
            Some(pronoun.mention(&name.normalized))
        })
        .collect()
}

pub(super) fn first_person_mentions(
    text: &str,
    pack: &LanguagePack,
    narrator: &str,
    quotes: &QuoteMap,
) -> Vec<EntityCandidate> {
    personal_mentions(text, pack.first_person_pronouns, narrator, quotes)
}

pub(super) fn personal_mentions(
    text: &str,
    forms: &[&str],
    identity: &str,
    quotes: &QuoteMap,
) -> Vec<EntityCandidate> {
    let mut found = Vec::new();
    let mut word_start: Option<usize> = None;
    let sentinel = std::iter::once((text.len(), ' '));
    for (byte_pos, c) in text.char_indices().chain(sentinel) {
        if c.is_alphabetic() {
            word_start.get_or_insert(byte_pos);
            continue;
        }
        let Some(start) = word_start.take() else {
            continue;
        };
        let word = &text[start..byte_pos];
        if lists(forms, word) && !quotes.inside(start) {
            found.push(EntityCandidate {
                text: word.to_string(),
                normalized: identity.to_string(),
                start,
                end: byte_pos,
                pronoun: true,
                quoted: false,
                supplied: None,
            });
        }
    }
    found
}

pub(super) fn carried_referents(
    sentence: &str,
    entities: &[EntityCandidate],
    pack: &LanguagePack,
) -> Vec<String> {
    let mut carried: Vec<String> = Vec::new();

    for entity in entities {
        let is_pronoun = lists(pack.pronouns, &entity.text);
        let is_possessor = super::relations::opens_possessive(sentence, entity.end, pack);

        if is_pronoun
            || entity.pronoun
            || entity.quoted
            || is_possessor
            || carried.contains(&entity.normalized)
        {
            continue;
        }
        carried.push(entity.normalized.clone());
    }

    carried
}

fn normalize_entity(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
}
