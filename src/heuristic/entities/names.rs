//! Drop one-word "characters" that are only ever capitalised because they start a sentence or are
//! shouted.

use super::coreference::Sentence;
use super::identities::MALE_TITLES;
use super::{ids, EntityCandidate};
use crate::heuristic::entities;
use crate::heuristic::pack::{lists, LanguagePack};
use crate::heuristic::words::WordTable;
use crate::types::{CharacterProfile, DocumentAnalysis, Gender, MentionKind, TripleCandidate};
use crate::Options;
use std::collections::{BTreeMap, BTreeSet};

fn starts_clause(text: &str, at: usize) -> bool {
    text[..at]
        .trim_end_matches(|c: char| {
            c.is_whitespace() || "\"'\u{201C}\u{2018}([\u{2014}-_*".contains(c)
        })
        .chars()
        .last()
        .map_or(true, |c| {
            matches!(c, '.' | '!' | '?' | ':' | ';' | '\u{2026}' | '\n')
        })
        || text[..at].ends_with(['"', '\u{201C}', '\u{2018}', '\u{2014}', '\n'])
}

/// “Young Jerry” is not his father Jerry.
const GENERATIONS: &[&str] = &["elder", "junior", "senior", "young", "younger"];

/// Whether a word before a name tells two people of that name apart.
pub(crate) fn tells_apart(word: &str) -> bool {
    lists(GENERATIONS, word)
}

/// Words that follow a participle (“Leaning back”, “Taking his hat”) and seldom a name.
const AFTER_PARTICIPLE: &[&str] = &[
    "a",
    "across",
    "again",
    "against",
    "along",
    "an",
    "around",
    "aside",
    "away",
    "back",
    "closer",
    "down",
    "forward",
    "her",
    "herself",
    "him",
    "himself",
    "his",
    "into",
    "it",
    "its",
    "me",
    "my",
    "myself",
    "off",
    "out",
    "over",
    "round",
    "that",
    "the",
    "their",
    "them",
    "themselves",
    "this",
    "through",
    "to",
    "toward",
    "towards",
    "up",
    "upon",
    "with",
];

/// Whether the text before `end` is a participle that opens a clause, as in “Leaning back”.
fn acts(text: &str, end: usize) -> bool {
    let next = text[end..].trim_start();
    let next = &next[..next
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(next.len())];
    text[..end].ends_with("ing") && AFTER_PARTICIPLE.contains(&next)
}

/// A word that is more often lowercase than this character is mentioned is not part of a name,
/// unless it tells two people of one name apart.
pub(super) fn common_prefix(words: &WordTable<'_>, word: &str, mentions: usize) -> bool {
    !tells_apart(word) && words.lowercase_uses(word) >= 2 * mentions.max(1)
}

/// Pairs `[variant, name]`: `Poor Jane` or `Had Elizabeth` beside `Jane` or `Elizabeth`,
/// where the first word is an ordinary lowercase word and the rest is another character.
pub(crate) fn prefixed_variants(
    words: &WordTable<'_>,
    document: &DocumentAnalysis,
) -> Vec<[String; 2]> {
    let text = words.text();
    let mut names = BTreeMap::new();
    for character in &document.characters {
        for alias in &character.aliases {
            names.entry(alias.as_str()).or_insert(character.id.as_str());
        }
    }
    let mut counts = BTreeMap::new();
    for character in &document.characters {
        let [alias] = character.aliases.as_slice() else {
            continue;
        };
        let Some((first, rest)) = alias.split_once(' ') else {
            continue;
        };
        // “May Dunmore” opens with a name, though “may” is also an ordinary word.
        if names.contains_key(first) {
            continue;
        }
        if let Some(&target) = names.get(rest) {
            counts.insert(character.id.as_str(), (first, target, 0));
        }
    }
    if counts.is_empty() {
        return Vec::new();
    }
    // Later bare names may have resolved to the longer name.
    for m in &document.mentions {
        if let Some((first, _, count)) = counts.get_mut(m.id.as_str()) {
            *count += usize::from(text[m.span[0]..m.span[1]].starts_with(*first));
        }
    }
    document
        .characters
        .iter()
        .filter_map(|character| {
            let &(first, target, mentions) = counts.get(character.id.as_str())?;
            let adverb = first.ends_with("ly") && words.lowercase_uses(first) > 0;
            (adverb || common_prefix(words, first, mentions))
                .then(|| [character.id.clone(), target.to_owned()])
        })
        .collect()
}

/// Returns the IDs dropped.
pub(crate) fn drop_sentence_openers(
    words: &WordTable<'_>,
    document: &mut DocumentAnalysis,
) -> BTreeSet<String> {
    let text = words.text();
    let mut spans: BTreeMap<&str, Vec<[usize; 2]>> = BTreeMap::new();
    for m in document
        .mentions
        .iter()
        .filter(|m| m.kind == MentionKind::Name)
    {
        spans.entry(&m.id).or_default().push(m.span);
    }
    let profiles: BTreeMap<_, _> = document
        .characters
        .iter()
        .map(|c| (c.id.as_str(), c))
        .collect();
    let mut junk = BTreeSet::new();
    for (id, spans) in spans {
        let surface = &text[spans[0][0]..spans[0][1]];
        let name = match profiles.get(id).copied() {
            Some(CharacterProfile { aliases, .. }) => match aliases.as_slice() {
                [alias] => alias.as_str(),
                _ => continue,
            },
            None => surface,
        };
        if name.contains(char::is_whitespace) {
            continue;
        }
        // A real name is not also a common word written as often in lowercase.
        let common = words.lowercase_uses(name) >= spans.len();
        if (common && shouted(name))
            || spans
                .iter()
                .all(|&[start, end]| starts_clause(text, start) && (common || acts(text, end)))
        {
            junk.insert(id.to_string());
        }
    }
    if !junk.is_empty() {
        ids::rewrite_ids(document, &BTreeMap::new(), &junk);
    }
    junk
}

/// Settle mentions whose capitals say nothing about names, using the rest of the document: an
/// ordinary word that opens a sentence before a name (“Already Joe”, “Poor Harriet”) leaves the
/// mention, and shouted words no other text writes as a name are dropped.
pub(super) fn settle_capitals(
    sentences: &mut [Sentence<'_>],
    words: &WordTable<'_>,
    opts: &Options,
    pack: &LanguagePack,
) {
    let opening = |sentence: &Sentence<'_>, m: &EntityCandidate| {
        entities::opens_at(sentence.text, m.start, true)
    };
    let mut names = BTreeSet::new();
    let mut attested = BTreeSet::new();
    let mut inner = BTreeSet::new();
    let mut openings: BTreeMap<&str, usize> = BTreeMap::new();
    let mut loud = false;
    for sentence in sentences.iter() {
        for m in &sentence.named {
            if shouted(&m.text) {
                loud = true;
                continue;
            }
            names.insert(m.text.as_str());
            if m.text.split(' ').next_back().is_some_and(shouted) {
                loud = true;
                continue;
            }
            attested.insert(m.text.to_lowercase());
            if let Some((title, name)) = m.text.split_once(' ') {
                if lists(pack.honorifics, title) {
                    attested.insert(name.to_lowercase());
                }
            }
            if !opening(sentence, m) {
                inner.insert(m.text.as_str());
            } else if m.text.contains(' ') {
                *openings.entry(&m.text).or_default() += 1;
            }
        }
    }
    let leads: BTreeSet<String> = openings
        .into_iter()
        .filter(|(surface, count)| {
            let (lead, rest) = surface.split_once(' ').expect("two words");
            names.contains(rest)
                && !inner.contains(surface)
                && !inner.contains(lead)
                && !lists(pack.honorifics, lead)
                && !lists(pack.honorific_qualifiers, lead)
                && !opts.aliases.contains_key(*surface)
                && !opts
                    .cast
                    .iter()
                    .any(|member| member.aliases.iter().any(|alias| alias == surface))
                && common_prefix(words, lead, *count)
        })
        .map(|(surface, _)| surface.to_string())
        .collect();
    if leads.is_empty() && !loud {
        return;
    }
    for sentence in sentences {
        let text = sentence.text;
        sentence.named.retain_mut(|m| {
            if leads.contains(&m.text) {
                let len = m.text.split(' ').count();
                *m = m.narrowed(text, 1..len, &opts.aliases, pack);
            }
            if opts.aliases.contains_key(&m.text) || attested.contains(&m.text.to_lowercase()) {
                return true;
            }
            let [before, after] = beside_shouting(text, m);
            let words: Vec<&str> = m.text.split(' ').collect();
            if !shouted(&m.text) {
                // “Henry OUGHT TO KNOW” names Henry.
                let quiet = words
                    .iter()
                    .rposition(|w| !shouted(w) || is_numeral(w))
                    .map_or(0, |i| i + 1);
                let titled = words[..quiet].iter().all(|w| lists(pack.honorifics, w));
                if after && quiet < words.len() && !titled {
                    *m = m.narrowed(text, 0..quiet, &opts.aliases, pack);
                }
                return true;
            }
            if words.len() < 3 && !before && !after {
                return true;
            }
            let known = (1..words.len()).rev().find_map(|len| {
                (0..=words.len() - len)
                    .map(|i| i..i + len)
                    .find(|r| attested.contains(&words[r.clone()].join(" ").to_lowercase()))
            });
            match known {
                Some(range) => *m = m.narrowed(text, range, &opts.aliases, pack),
                None => return !before && !after,
            }
            true
        });
    }
}

const WIFE_TITLES: &[&str] = &["mrs", "madame", "mme"];

/// Give “Mrs. Charles Wexley” an identity apart from her husband's where the text also has a
/// “Mr. Charles Wexley”, “Mr. Charles” or “Mrs. Charles”. Titles otherwise leave a full name's
/// identity alone. “Mrs. Corwin” is nobody's short form where Dora Corwin has that surname.
pub(super) fn separate_wives(sentences: &mut [Sentence<'_>], opts: &Options, pack: &LanguagePack) {
    let split = |m: &EntityCandidate| {
        let lower = m.text.to_lowercase().replace('.', "");
        let (title, name) = lower.split_once(char::is_whitespace)?;
        Some((
            title.to_string(),
            name.split_whitespace().collect::<Vec<_>>().join("_"),
        ))
    };
    let mut husbands = BTreeSet::new();
    let mut wives: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (title, name) in sentences.iter().flat_map(|s| &s.named).filter_map(split) {
        if lists(MALE_TITLES, &title) {
            husbands.insert(name);
        } else if lists(WIFE_TITLES, &title) {
            let given = name.split('_').next().unwrap_or_default().to_string();
            wives.entry(given).or_default().insert(name);
        }
    }
    let names = || {
        sentences
            .iter()
            .flat_map(|s| &s.named)
            .map(|m| m.text.as_str())
    };
    let alone: BTreeSet<&str> = names().filter(|name| !name.contains(' ')).collect();
    let surnames: BTreeSet<String> = names()
        .filter_map(|name| name.split_once(' '))
        .filter(|(given, surname)| alone.contains(given) && !surname.contains(' '))
        .map(|(_, surname)| surname.to_lowercase())
        .collect();
    for m in sentences.iter_mut().flat_map(|s| &mut s.named) {
        let Some((title, name)) = split(m).filter(|(title, _)| lists(WIFE_TITLES, title)) else {
            continue;
        };
        let Some((given, _)) = name.split_once('_') else {
            continue;
        };
        if lists(pack.honorifics, given) || opts.aliases.contains_key(&m.text) {
            continue;
        }
        let short = wives.get(given).filter(|names| names.contains(given));
        if short.is_some_and(|names| names.len() == 2) && !surnames.contains(given) {
            m.normalized = format!("{title}_{given}");
        } else if short.is_some() || husbands.contains(&name) || husbands.contains(given) {
            m.normalized = format!("{title}_{name}");
        }
    }
}

/// Titles placed after a woman's name, or after the name of the man whose household is hers.
const WOMAN_AFTER: &[&str] = &["begum", "khanum", "khatun", "bibi", "hanim", "memsahib"];

/// Whether lowercase words name a lady of someone's household: “Yusuf Begum” is not
/// Yusuf.
pub(crate) fn is_lady<W: AsRef<str>>(words: &[W]) -> bool {
    matches!(words, [_, .., last] if WOMAN_AFTER.contains(&last.as_ref()))
}

/// Whether an identity is a wife's under her husband's full name.
pub(crate) fn is_wife(id: &str) -> bool {
    id.split_once('_')
        .is_some_and(|(title, name)| WIFE_TITLES.contains(&title) && name.contains('_'))
}

/// Whether an identity is a lady's under the surname of a house whose man may go by it alone:
/// “Carter” is not Mrs. Carter, though “Judith” is Lady Judith.
pub(crate) fn is_lady_of(id: &str, surname: &str) -> bool {
    id.split_once('_').is_some_and(|(title, name)| {
        name == surname
            && if WIFE_TITLES.contains(&title) {
                super::given::gender(surname) != Some(Gender::Feminine)
            } else {
                title == "lady" && !super::given::is_given_name(surname)
            }
    })
}

fn shouted(name: &str) -> bool {
    name.len() > 1 && !name.contains(char::is_lowercase)
}

fn is_numeral(word: &str) -> bool {
    word.bytes().all(|b| b"IVXLCDM".contains(&b))
}

/// Whether a name stands in a telegram, sign or heading, whose words are all in capitals.
pub(crate) fn in_shouting(text: &str, m: &EntityCandidate) -> bool {
    shouted(&m.text)
        && (!text.contains(char::is_lowercase) || beside_shouting(text, m).contains(&true))
}

/// Whether the words before and after a mention on its line are also in capitals.
fn beside_shouting(text: &str, m: &EntityCandidate) -> [bool; 2] {
    let loud = |word: Option<&str>| {
        word.is_some_and(|w| shouted(w.trim_matches(|c: char| !c.is_alphabetic())))
    };
    let before = text[..m.start].rsplit('\n').next().unwrap_or("");
    let after = text[m.end..].split('\n').next().unwrap_or("");
    [
        loud(before.split_whitespace().next_back()),
        loud(after.split_whitespace().next()),
    ]
}

/// Each German name that also appears with the genitive s, which takes no apostrophe, mapped to
/// the name: “Annas Bruder” to “Anna”. Only a form that always stands before a noun is a
/// genitive, so “Andreas” stays apart from “Andrea”, and “Thomas” without a “Thoma” stays itself.
pub(crate) fn genitive_variants(
    text: &str,
    document: &DocumentAnalysis,
    pack: &LanguagePack,
) -> BTreeMap<String, String> {
    let ids: BTreeSet<&str> = document
        .characters
        .iter()
        .map(|c| c.id.as_str())
        .chain(document.mentions.iter().map(|m| m.id.as_str()))
        .collect();
    let before_noun = |end: usize| {
        let rest = text.get(end..).unwrap_or_default().trim_start_matches(' ');
        let word = &rest[..rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len())];
        word.starts_with(char::is_uppercase) && super::nouns::has_noun_form(word, pack)
    };
    let genitive = |id: &str| {
        let mut uses = document.mentions.iter().filter(|m| m.id == id).peekable();
        uses.peek().is_some() && uses.all(|m| before_noun(m.span[1]))
    };
    ids.iter()
        .filter_map(|id| {
            let stem = id.strip_suffix('s')?;
            (stem.chars().count() >= 3 && ids.contains(stem) && genitive(id))
                .then(|| (id.to_string(), stem.to_string()))
        })
        .collect()
}

/// Pairs `[unmentioned, name]` for a character whose every mention resolved to one other, as when
/// “Nora” always means Nora Vale.
pub(crate) fn unmentioned_variants(text: &str, document: &DocumentAnalysis) -> Vec<[String; 2]> {
    let mentioned: BTreeSet<&str> = document.mentions.iter().map(|m| m.id.as_str()).collect();
    let mut missing = document
        .characters
        .iter()
        .filter(|c| !mentioned.contains(c.id.as_str()))
        .peekable();
    if missing.peek().is_none() {
        return Vec::new();
    }
    let mut owners = BTreeMap::new();
    for m in document
        .mentions
        .iter()
        .filter(|m| m.kind == MentionKind::Name)
    {
        let surface = entities::surface(&text[m.span[0]..m.span[1]]);
        let id = m.id.as_str();
        let owner = owners.entry(surface).or_insert(Some(id));
        if *owner != Some(id) {
            *owner = None;
        }
    }
    let known: BTreeSet<_> = document.characters.iter().map(|c| c.id.as_str()).collect();
    missing
        .filter_map(|character| {
            let mut matches = character
                .aliases
                .iter()
                .filter_map(|alias| owners.get(alias.as_str()));
            let &Some(owner) = matches.next()? else {
                return None;
            };
            (known.contains(owner) && matches.all(|id| *id == Some(owner)))
                .then(|| [character.id.clone(), owner.to_owned()])
        })
        .collect()
}

/// Drop characters that no mention, line, relative or fact refers to.
pub(crate) fn drop_unused<'f>(
    document: &mut DocumentAnalysis,
    opts: &Options,
    facts: impl Iterator<Item = &'f TripleCandidate>,
) {
    let mut used: BTreeSet<&str> = opts.cast.iter().map(|member| member.id.as_str()).collect();
    used.extend(facts.flat_map(|fact| [fact.subject.as_str(), fact.object.as_str()]));
    used.extend(document.mentions.iter().map(|m| m.id.as_str()));
    for line in &document.dialogue.lines {
        used.extend(line.speaker.as_deref());
        used.extend(line.listener.as_deref());
    }
    for character in &document.characters {
        used.extend(character.family.iter().map(|link| link.relative.as_str()));
    }
    let unused: BTreeSet<String> = document
        .characters
        .iter()
        .filter(|c| c.family.is_empty() && !used.contains(c.id.as_str()))
        .map(|c| c.id.clone())
        .collect();
    document.characters.retain(|c| !unused.contains(&c.id));
}

/// Give a character the text almost always writes with an article, such as “the Whistling Man”,
/// that form as an alias.
pub(crate) fn note_articles(text: &str, document: &mut DocumentAnalysis) {
    let mut uses: BTreeMap<&str, (usize, usize, &str)> = BTreeMap::new();
    for m in &document.mentions {
        let surface = &text[m.span[0]..m.span[1]];
        if m.kind != MentionKind::Name || !surface.contains(' ') || shouted(surface) {
            continue;
        }
        let before = text[..m.span[0]].trim_end();
        let article = before.len() < m.span[0]
            && before
                .rsplit(|c: char| !c.is_alphabetic())
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case("the"));
        let entry = uses.entry(&m.id).or_insert((0, 0, surface));
        entry.0 += 1;
        entry.1 += usize::from(article);
    }
    let articles: Vec<(String, String)> = uses
        .into_iter()
        .filter(|(_, (all, article, _))| *article > 1 && article * 4 >= all * 3)
        .map(|(id, (_, _, surface))| {
            (
                id.to_string(),
                format!("the {}", entities::surface(surface)),
            )
        })
        .collect();
    for (id, alias) in articles {
        if let Some(character) = document.characters.iter_mut().find(|c| c.id == id) {
            if !character
                .aliases
                .iter()
                .any(|a| a.eq_ignore_ascii_case(&alias))
            {
                character.aliases.push(alias);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{prefixed_variants, starts_clause, unmentioned_variants, WordTable};
    use crate::{analyze_document, CharacterMention, CharacterProfile, MentionKind, Options};

    fn profile(id: &str, alias: &str) -> CharacterProfile {
        CharacterProfile {
            id: id.to_owned(),
            aliases: vec![alias.to_owned()],
            gender: None,
            family: Vec::new(),
        }
    }

    #[test]
    fn aliases_keep_case_and_collapse_whitespace_between_emphasized_words() {
        assert_eq!(
            super::entities::surface(" *Nora*\u{2003}_de_\nVale "),
            "Nora de Vale"
        );
        assert_eq!(super::entities::surface("_Émilie_"), "Émilie");
        assert_eq!(super::entities::surface("* _ Vale"), "  Vale");
    }

    #[test]
    fn prefix_counts_exclude_bare_mentions_and_use_the_first_matching_profile() {
        let text = "poor poor Poor Jane Jane";
        let words = WordTable::new(text);
        let mut doc = analyze_document(text, &Options::default()).unwrap();
        doc.characters = vec![
            profile("long", "Poor Jane"),
            profile("z", "Jane"),
            profile("a", "Jane"),
        ];
        doc.mentions = [[10, 19], [20, 24]]
            .map(|span| CharacterMention {
                id: "long".into(),
                kind: MentionKind::Name,
                span,
                confidence: None,
            })
            .to_vec();
        assert_eq!(prefixed_variants(&words, &doc), [["long", "z"]]);
        doc.characters.push(profile("prefix", "Poor"));
        assert!(prefixed_variants(&words, &doc).is_empty());
    }

    #[test]
    fn a_shared_surface_cannot_redirect_an_unused_identity() {
        let text = "Nora _Nora_";
        let mut doc = analyze_document(text, &Options::default()).unwrap();
        doc.characters = vec![
            profile("unused", "Nora"),
            profile("a", "Nora Vale"),
            profile("b", "Nora West"),
        ];
        doc.mentions = [[0, 4], [5, 11]]
            .map(|span| CharacterMention {
                id: "a".into(),
                kind: MentionKind::Name,
                span,
                confidence: None,
            })
            .to_vec();
        assert_eq!(unmentioned_variants(text, &doc), [["unused", "a"]]);
        doc.mentions[1].id = "b".into();
        assert!(unmentioned_variants(text, &doc).is_empty());
    }

    #[test]
    fn a_participle_is_not_a_name() {
        let names = |text: &str| -> Vec<String> {
            let document = crate::analyze_document(text, &crate::Options::default()).unwrap();
            document.characters.into_iter().map(|c| c.id).collect()
        };
        assert_eq!(
            names("Nora sat down. Leaning back in her chair, she said, “Go on.”"),
            ["nora"]
        );
        assert_eq!(
            names("Nora sat down. Harding shut the door. “Go on,” said Harding."),
            ["harding", "nora"]
        );
    }

    #[test]
    fn clause_starts() {
        let text = "Nora left. Hush now, said Ana. We must hush.";
        assert!(starts_clause(text, text.find("Hush").unwrap()));
        assert!(!starts_clause(text, text.find("Ana").unwrap()));
    }
}
