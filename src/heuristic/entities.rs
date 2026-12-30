pub(super) mod coreference;
pub(super) mod identities;
pub(super) mod ids;
pub(super) mod kinds;
pub(super) mod names;
pub(super) mod register;
use super::dialogue::quotes::QuoteMap;
use super::pack::{eq_ci, LanguagePack};
use std::collections::BTreeMap;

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
    let word = word.to_lowercase();
    if pack.honorific_qualifiers.contains(&word.as_str()) {
        return next.is_some_and(|n| pack.honorifics.contains(&n.to_lowercase().as_str()));
    }
    pack.honorifics.contains(&word.as_str())
}

fn strip_honorifics<'a>(entity: &'a str, pack: &LanguagePack) -> &'a str {
    let mut rest = entity;

    while let Some((head, tail)) = rest.split_once(' ') {
        // Keep the title when removing it would leave only an ambiguous lone name or particles.
        if name_word_count(tail, pack) < 2 || !is_title_word(head, tail.split(' ').next(), pack) {
            break;
        }
        rest = tail;
    }

    rest
}

fn name_word_count(run: &str, pack: &LanguagePack) -> usize {
    run.split(' ')
        .filter(|w| !pack.name_particles.contains(&w.to_lowercase().as_str()))
        .count()
}

fn is_sentence_start(text: &str, word_start: usize) -> bool {
    let mut quoted = false;

    for c in text[..word_start].chars().rev() {
        if c.is_whitespace() {
            continue;
        }
        if "\"'\u{201C}\u{2018}([".contains(c) {
            quoted = true;
            continue;
        }
        return ".!?\u{2026}".contains(c) || (quoted && c == ',');
    }

    true
}

fn opens_sentence_by_position(
    text: &str,
    word: &str,
    word_start: usize,
    pack: &LanguagePack,
) -> bool {
    pack.sentence_openers
        .iter()
        .any(|opener| eq_ci(word, opener))
        && is_sentence_start(text, word_start)
}

fn push_entity(
    entities: &mut Vec<EntityCandidate>,
    text: &str,
    run: &str,
    start: usize,
    end: usize,
    pack: &LanguagePack,
) {
    let (run, end) = match run.strip_suffix(" I") {
        Some(name) => (
            name.trim_end(),
            text[start..end]
                .strip_suffix('I')
                .map_or(end, |rest| start + rest.trim_end().len()),
        ),
        None => (run, end),
    };
    let is_pronoun = |list: &[&str]| list.iter().any(|p| eq_ci(run, p));
    if run.is_empty() || is_pronoun(pack.pronouns) || is_pronoun(pack.deictic_pronouns) {
        return;
    }

    entities.push(EntityCandidate {
        text: run.to_string(),
        normalized: normalize_entity(strip_honorifics(run, pack)),
        start,
        end,
        pronoun: false,
        quoted: false,
    });
}

fn is_separator(c: char) -> bool {
    c == '.' || is_hard_break(c)
}

fn joins_name(text: &str, at: usize, c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
        && text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphabetic)
        && text[at + c.len_utf8()..]
            .chars()
            .next()
            .is_some_and(char::is_uppercase)
}

fn is_hard_break(c: char) -> bool {
    matches!(
        c,
        ',' | '!'
            | '?'
            | ';'
            | ':'
            | '\u{2013}'
            | '\u{2014}'
            | '\''
            | '\u{2019}'
            | '\u{2018}'
            | '"'
            | '\u{201C}'
            | '\u{201D}'
            | '('
            | ')'
            | '['
            | ']'
    )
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
    let mut rest = entities.into_iter().peekable();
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

/// Whether `word` is written as a name, or continues `name` after an Arabic article ("Tariq al-Voss").
fn opens_with_capital(word: &str, name: &str) -> bool {
    let word = match word.split_once('-') {
        Some(("al" | "el" | "ul", rest)) if !name.is_empty() => rest,
        _ => word,
    };
    word.starts_with(char::is_uppercase)
}

fn extract_capitalized_entities(text: &str, pack: &LanguagePack) -> Vec<EntityCandidate> {
    let mut entities = Vec::new();
    let mut current_entity = String::new();
    let mut start_idx = 0;
    let mut current_word = String::new();
    let mut word_start = 0;
    let mut entity_end = 0;
    let mut pending_particles = String::new();
    let mut newlines = 0;

    for (byte_pos, c) in text.char_indices() {
        if c == '\n' {
            newlines += 1;
        } else if !c.is_whitespace() {
            newlines = 0;
        }
        let dash =
            c == '-' && (text[..byte_pos].ends_with('-') || text[byte_pos + 1..].starts_with('-'));
        let is_sep =
            c.is_whitespace() || dash || (is_separator(c) && !joins_name(text, byte_pos, c));

        if is_sep {
            if !current_word.is_empty() {
                let is_capitalized = opens_with_capital(&current_word, &current_entity)
                    && !(current_entity.is_empty()
                        && opens_sentence_by_position(text, &current_word, word_start, pack));

                if is_capitalized {
                    if !current_entity.is_empty() {
                        current_entity.push(' ');
                        current_entity.push_str(&pending_particles);
                    } else {
                        start_idx = word_start;
                    }
                    pending_particles.clear();
                    current_entity.push_str(&current_word);
                    entity_end = byte_pos;
                } else if !current_entity.is_empty()
                    && c.is_whitespace()
                    && pack
                        .name_particles
                        .contains(&current_word.to_lowercase().as_str())
                {
                    pending_particles.push_str(&current_word);
                    pending_particles.push(' ');
                } else {
                    if !current_entity.is_empty() {
                        push_entity(
                            &mut entities,
                            text,
                            &current_entity,
                            start_idx,
                            entity_end,
                            pack,
                        );
                        current_entity.clear();
                    }
                    pending_particles.clear();
                }
                current_word.clear();
            }
            if (is_hard_break(c) || dash || newlines >= 2) && !current_entity.is_empty() {
                push_entity(
                    &mut entities,
                    text,
                    &current_entity,
                    start_idx,
                    entity_end,
                    pack,
                );
                current_entity.clear();
                pending_particles.clear();
            }
        } else {
            if current_word.is_empty() {
                word_start = byte_pos;
            }
            current_word.push(c);
        }
    }

    if !current_word.is_empty() {
        let is_capitalized = opens_with_capital(&current_word, &current_entity)
            && !(current_entity.is_empty()
                && opens_sentence_by_position(text, &current_word, word_start, pack));
        if is_capitalized {
            if !current_entity.is_empty() {
                current_entity.push(' ');
                current_entity.push_str(&pending_particles);
            } else {
                start_idx = word_start;
            }
            current_entity.push_str(&current_word);
            entity_end = text.len();
        } else if !current_entity.is_empty() {
            push_entity(
                &mut entities,
                text,
                &current_entity,
                start_idx,
                entity_end,
                pack,
            );
            current_entity.clear();
        }
    }

    if !current_entity.is_empty() {
        push_entity(
            &mut entities,
            text,
            &current_entity,
            start_idx,
            entity_end,
            pack,
        );
    }

    join_monikers(text, entities, pack)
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
        // Consume a lowercase expansion fully before accepting its source character.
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
        if forms.iter().any(|p| eq_ci(word, p)) && !quotes.inside(start) {
            found.push(EntityCandidate {
                text: word.to_string(),
                normalized: identity.to_string(),
                start,
                end: byte_pos,
                pronoun: true,
                quoted: false,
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
        let is_pronoun = pack.pronouns.iter().any(|p| eq_ci(&entity.text, p));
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
