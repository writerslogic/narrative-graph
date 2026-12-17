pub(super) mod aggregate;
pub(super) mod attributes;
pub(super) mod clauses;
pub(super) mod cooccurrence;
pub(super) mod knowledge;
pub(super) mod objects;
use super::claims::Claim;
use super::dialogue::quotes::QuoteMap;
use super::entities::kinds::{classify, Kind};
use super::entities::register::Register;
use super::entities::EntityCandidate;
use super::pack::{among, is_symmetric, lists, LanguagePack, PhraseRule, Slot, VerbRule};
use crate::types::{Gender, RelationshipState, TripleCandidate};
use std::cell::OnceCell;
use std::collections::BTreeMap;

pub struct Scope<'a> {
    pub register: &'a Register,
    pub quotes: &'a QuoteMap,
    /// Whether every pronoun left among the mentions was weighed and found likely enough.
    pub weighed: bool,
    /// One-word names that the document writes in lowercase at least as often, and whether they
    /// only ever open a sentence.
    pub ordinary: &'a BTreeMap<String, bool>,
}

pub struct RelationCandidate {
    pub subject: String,
    pub relation: String,
    pub object: String,
    pub rule: String,
    pub span: [usize; 2],
    pub base: f32,
    pub gap: usize,
    pub stance: Stance,
    // Cardinality follows the source rule even when the caller remaps its relation label.
    pub single_filler: bool,
    pub role: Option<&'static str>,
    pub state: Option<RelationshipState>,
    pub ends_state: bool,
    // Like cardinality, symmetry follows the source rule rather than the caller's label.
    pub symmetric: bool,
    pub claim: Claim,
    /// Sentence-relative ranges of the subject, object and licensing words.
    pub source: Option<Source>,
}

#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub subject: [usize; 2],
    pub object: [usize; 2],
    pub cue: [usize; 2],
}

const MAX_GAP_BYTES: usize = 30;

pub fn extract_relations(
    text: &str,
    entities: &[EntityCandidate],
    ontology: &BTreeMap<String, String>,
    pack: &LanguagePack,
    scope: &Scope,
) -> Vec<RelationCandidate> {
    let mut relations = Vec::new();
    let mut scratch = String::new();
    let index = OnceCell::new();

    debug_assert!(entities.windows(2).all(|w| w[0].start <= w[1].start));

    for (i, subj) in entities.iter().enumerate() {
        for obj in &entities[i + 1..] {
            if obj.start >= subj.end && obj.start - subj.end > MAX_GAP_BYTES {
                break;
            }
            if subj.normalized == obj.normalized {
                continue;
            }
            if !scope.quotes.contains_span(text, subj.start, obj.end) {
                continue;
            }

            if let Some(m) =
                find_relation_pattern(text, subj, obj, pack, scope, &index, &mut scratch)
            {
                let (s, o) = if m.swapped { (obj, subj) } else { (subj, obj) };
                let state = RelationshipState::from_relation(&m.relation);
                let span_end = m.span_end.unwrap_or(obj.end);
                if span_end > obj.end && !scope.quotes.contains_span(text, obj.end, span_end) {
                    continue;
                }
                relations.push(RelationCandidate {
                    single_filler: pack.single_filler_relations.contains(&m.relation.as_str()),
                    symmetric: is_symmetric(&m.relation),
                    claim: Claim::default(),
                    source: Some(Source {
                        subject: [s.start, s.end],
                        object: [o.start, o.end],
                        cue: cue(text, [subj.end, obj.start], m.span_end, pack),
                    }),
                    role: m.role,
                    state,
                    ends_state: state.is_some()
                        && m.stance == Stance::Denied
                        && text[subj.end..span_end]
                            .to_ascii_lowercase()
                            .contains(" no longer "),
                    subject: s.normalized.clone(),
                    relation: normalize_relation(&m.relation, ontology),
                    object: o.normalized.clone(),
                    rule: m.rule,
                    span: [subj.start, span_end],
                    base: m.base,
                    gap: m.gap,
                    stance: m.stance,
                });
            }
        }
    }

    relations
}

/// The noun after a possessor, as in “was Ana's sister”, or the words between the mentions.
fn cue(text: &str, gap: [usize; 2], noun_end: Option<usize>, pack: &LanguagePack) -> [usize; 2] {
    if let Some(end) = noun_end {
        let start = text[..end]
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_alphabetic() || *c == '-')
            .last()
            .map_or(end, |(i, _)| i);
        return [start, end];
    }
    trimmed(
        text,
        [
            gap[0] + clitic_len(&text.as_bytes()[gap[0]..gap[1]], pack).unwrap_or(0),
            gap[1],
        ],
    )
}

pub(super) fn trimmed(text: &str, [start, end]: [usize; 2]) -> [usize; 2] {
    let edge = |c: char| c.is_whitespace() || c == ',';
    let source = &text[start..end];
    let kept = source.trim_matches(edge);
    if kept.is_empty() {
        return [start, end];
    }
    let start = start + source.len() - source.trim_start_matches(edge).len();
    [start, start + kept.len()]
}

struct PatternMatch {
    relation: String,
    rule: String,
    base: f32,
    gap: usize,
    swapped: bool,
    span_end: Option<usize>,
    stance: Stance,
    role: Option<&'static str>,
}

impl PatternMatch {
    fn new(relation: &str, rule: impl Into<String>, base: f32, gap: usize) -> Self {
        Self {
            relation: relation.to_string(),
            rule: rule.into(),
            base,
            gap,
            swapped: false,
            span_end: None,
            stance: Stance::Asserted,
            role: None,
        }
    }

    fn swapped(self, swapped: bool) -> Self {
        Self { swapped, ..self }
    }

    fn stance(self, stance: Stance) -> Self {
        Self { stance, ..self }
    }

    fn span_end(self, span_end: usize) -> Self {
        Self {
            span_end: Some(span_end),
            ..self
        }
    }

    fn role(self, role: &'static str) -> Self {
        Self {
            role: Some(role),
            ..self
        }
    }
}

/// Case-insensitive (ASCII case only) whole-word search; non-ASCII needle
/// bytes compare exactly, so matches stay on char boundaries. A match preceded by
/// '-' is rejected so "half-brother" never matches the bare "brother"; listed
/// hyphenated nouns start with a letter and are matched whole.
fn find_ascii_ci_word(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    debug_assert!(!needle.is_empty());
    let (hay, needle) = (haystack.as_bytes(), needle.as_bytes());
    if hay.len() < needle.len() {
        return None;
    }

    (0..=hay.len() - needle.len())
        .find(|&i| {
            hay[i..i + needle.len()].eq_ignore_ascii_case(needle)
                && !hay
                    .get(i.wrapping_sub(1))
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'-')
                && !hay
                    .get(i + needle.len())
                    .is_some_and(u8::is_ascii_alphanumeric)
        })
        .map(|i| (i, i + needle.len()))
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    debug_assert!(needle.is_ascii() && !needle.is_empty());
    let needle = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|start| (start, start + needle.len()))
}

fn possessed_noun_phrase_len(rest: &str, pack: &LanguagePack) -> usize {
    let punct = rest
        .find([',', '.', ';', ':', '!', '?'])
        .unwrap_or(rest.len());
    let conjunction = find_ascii_ci(rest, pack.phrase_conjunction)
        .map(|(start, _)| start)
        .unwrap_or(rest.len());
    punct.min(conjunction)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stance {
    Asserted,
    Denied,
    Suspended,
}

fn has_infinitive(between: &str, pack: &LanguagePack) -> bool {
    between
        .split_whitespace()
        .any(|word| word == pack.infinitive_marker)
}

fn assertion_stance(between: &str, pack: &LanguagePack) -> Stance {
    let mut denied = false;

    for word in between.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'') {
        if pack.suspending_words.contains(&word) {
            return Stance::Suspended;
        }
        if word.ends_with(pack.negation_clitic) || pack.negators.contains(&word) {
            denied = true;
        }
    }

    if denied {
        Stance::Denied
    } else {
        Stance::Asserted
    }
}

fn suspended_before(text: &str, from: usize, pack: &LanguagePack) -> bool {
    text[..from]
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| {
            lists(pack.suspending_words, word) || word.eq_ignore_ascii_case(pack.infinitive_marker)
        })
}

pub(super) fn ends_in_question(text: &str, from: usize) -> bool {
    let tail = &text[from..];
    matches!(tail.find(['.', '!', '?']), Some(i) if tail[i..].starts_with('?'))
}

/// Each noun for a relation that heads this possessed phrase, with its span there.
fn possessed<'a>(
    phrase: &'a str,
    pack: &'a LanguagePack,
) -> impl Iterator<Item = (&'a (&'static str, &'static str, f32), [usize; 2])> {
    pack.possessive_nouns.iter().filter_map(move |entry| {
        let (start, end) = find_ascii_ci_word(phrase, entry.0)?;
        heads_possessed_phrase(phrase, start, end, pack).then_some((entry, [start, end]))
    })
}

fn heads_possessed_phrase(phrase: &str, start: usize, end: usize, pack: &LanguagePack) -> bool {
    let after = phrase[end..].trim();
    let closes = after.is_empty()
        || after
            .split(|c: char| !c.is_alphabetic())
            .next()
            .is_some_and(|word| lists(pack.possessive_tails, word));
    let before = &phrase.as_bytes()[..start];
    closes && (0..start).all(|at| clitic_len(&before[at..], pack).is_none())
}

fn reversed_possessive_phrase<'a>(between: &'a str, pack: &LanguagePack) -> Option<&'a str> {
    let rest = between.strip_prefix(pack.possessive_clitic)?;
    if !rest.starts_with(' ') {
        return None;
    }
    let (phrase, copula) = rest.trim().rsplit_once(' ')?;
    pack.possessive_copulas
        .contains(&copula)
        .then(|| phrase.trim_end())
}

fn is_possessive_link(between: &str, pack: &LanguagePack) -> bool {
    let trimmed = between.trim();
    if pack.possessive_copulas.contains(&trimmed) || is_appositive_link(between, pack) {
        return true;
    }

    match trimmed.split_once(' ') {
        Some((copula, negator)) => {
            pack.possessive_copulas.contains(&copula)
                && (pack.negators.contains(&negator) || negator == "no longer")
        }
        None => trimmed
            .strip_suffix(pack.negation_clitic)
            .is_some_and(|copula| pack.possessive_copulas.contains(&copula)),
    }
}

fn is_appositive_link(between: &str, pack: &LanguagePack) -> bool {
    let Some(rest) = between.trim_start().strip_prefix(',') else {
        return false;
    };
    rest.split_whitespace()
        .all(|word| pack.appositive_modifiers.contains(&word))
}

fn of_genitive_noun<'a>(between: &'a str, pack: &LanguagePack) -> Option<&'a str> {
    let trimmed = between.trim();
    let rest = match trimmed.strip_prefix(',') {
        Some(rest) => rest,
        None => {
            let (link, rest) = trimmed.split_once(' ')?;
            pack.possessive_copulas.contains(&link).then_some(rest)?
        }
    };

    let mut words = rest.split_whitespace();
    let link = words.next_back()?;
    // “Dorin is brother to Lord Corwin.”
    if !pack.is_genitive_link(link) && (pack.genitive_link, link) != ("of", "to") {
        return None;
    }
    let mut noun = words.next_back()?;
    if !pack.elisions.is_empty() {
        // “l'oncle de Marc”
        noun = noun.rsplit(['\'', '\u{2019}']).next().unwrap_or(noun);
    }
    words
        .all(|word| pack.appositive_modifiers.contains(&word) || pack.negators.contains(&word))
        .then_some(noun)
}

pub(super) fn opens_possessive(text: &str, from: usize, pack: &LanguagePack) -> bool {
    clitic_len(&text.as_bytes()[from..], pack).is_some()
}

pub(super) fn clitic_len(bytes: &[u8], pack: &LanguagePack) -> Option<usize> {
    let clitic = pack.possessive_clitic.as_bytes();
    if bytes
        .get(..clitic.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(clitic))
    {
        return Some(clitic.len());
    }
    const CURLY: &[u8] = "\u{2019}".as_bytes();
    let rest = &clitic[1..];
    (bytes.starts_with(CURLY)
        && bytes
            .get(CURLY.len()..CURLY.len() + rest.len())
            .is_some_and(|tail| tail.eq_ignore_ascii_case(rest)))
    .then_some(CURLY.len() + rest.len())
}

/// Lowercase `text` into `out` with straight apostrophes.
fn fold_into(out: &mut String, text: &str) {
    out.clear();
    for c in text.chars() {
        if c == '\u{2019}' {
            out.push('\'');
        } else {
            out.extend(c.to_lowercase());
        }
    }
}

fn find_relation_pattern<'a>(
    text: &'a str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &'a LanguagePack,
    scope: &Scope,
    index: &OnceCell<SentenceIndex<'a>>,
    scratch: &mut String,
) -> Option<PatternMatch> {
    // Use source offsets directly. Nested mentions can overlap and their byte gap could underflow.
    if subj.end > obj.start
        || super::entities::coreference::genitive_head(text, subj.start, pack).is_some()
    {
        return None;
    }

    let (start, end) = (subj.end, obj.start);
    let gap = end - start;

    if gap > MAX_GAP_BYTES {
        return None;
    }

    fold_into(scratch, &text[start..end]);
    let between = scratch.as_str();

    let index = || index.get_or_init(|| SentenceIndex::new(text, pack));
    let stance = match assertion_stance(between, pack) {
        Stance::Denied if index().suspended_before(subj.start) => Stance::Suspended,
        other => other,
    };
    if stance == Stance::Suspended || index().ends_in_question(obj.end) {
        return None;
    }

    let found = match_pair(text, subj, obj, pack, scope, between, gap, stance)?;
    // In “Marjorie and Allan, Brenda's mother, Tony's aunt”, the mother is another guest.
    let holder = if found.swapped { obj } else { subj };
    let title = holder.normalized.split('_').next().unwrap_or("");
    let gender = if pack.masculine_titles.contains(&title) {
        Some(Gender::Masculine)
    } else if pack.feminine_titles.contains(&title) {
        Some(Gender::Feminine)
    } else if between.contains(',') {
        super::entities::given::gender(&holder.normalized)
    } else {
        // “Will is Elena's sister” says so outright.
        None
    };
    if found.role.is_some()
        && [subj, obj]
            .iter()
            .any(|m| kind_of(text, m, pack, scope) == Kind::Place)
    {
        return None;
    }
    if [subj, obj]
        .iter()
        .any(|m| super::entities::is_dated(text, m.start, &m.text, pack))
    {
        return None;
    }
    let unlike = found
        .role
        .and_then(super::entities::coreference::role_gender)
        .zip(gender)
        .is_some_and(|(role, name)| role != name);
    (!unlike
        && !index().conditioned_before(subj.start)
        && !disbelieved_before(text, subj.start, pack))
    .then_some(found)
}

#[allow(clippy::too_many_arguments)]
fn match_pair(
    text: &str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &LanguagePack,
    scope: &Scope,
    between: &str,
    gap: usize,
    stance: Stance,
) -> Option<PatternMatch> {
    // “To” in a matched phrase can be a preposition rather than an infinitive marker.
    let kin = between.ends_with(" to ") && of_genitive_noun(between, pack).is_some();
    if kin || !has_infinitive(between, pack) {
        if let Some(m) = match_rules(text, subj, obj, pack, between, gap) {
            return Some(m.stance(stance));
        }
    }

    if !usable_mention(subj, pack) || !usable_mention(obj, pack) {
        return None;
    }
    let found = match_pronoun_possessive(text, subj, obj, pack, scope, between, gap)
        .or_else(|| match_kin_prefix(text, subj, obj, pack, scope, between, gap))
        .or_else(|| match_plural_pair(text, subj, obj, pack, scope, between, gap))
        .or_else(|| match_phrase_rules(text, subj, obj, pack, scope, between, gap))?;
    // The negator in “A and B are not sisters” falls after both mentions.
    Some(match found.stance {
        Stance::Asserted => found.stance(stance),
        _ => found,
    })
}

/// Prefix and tail facts about one sentence, answered by search instead of a scan per query.
/// Each method returns what the free function of the same name returns for `text`.
struct SentenceIndex<'a> {
    text: &'a str,
    pack: &'a LanguagePack,
    /// The word lists hold no empty entry, so empty split segments never match.
    searchable: bool,
    terminators: Vec<usize>,
    clause_ends: Vec<usize>,
    dash_ends: Vec<usize>,
    letters: Runs,
    alphanumerics: Runs,
}

/// Maximal runs of word characters, with a running count of those a predicate flags.
struct Runs {
    spans: Vec<(usize, usize)>,
    flagged: Vec<usize>,
}

impl Runs {
    fn new(text: &str, is_word: fn(char) -> bool, flag: impl Fn(&str) -> bool) -> Self {
        let mut spans = Vec::new();
        let mut open = None;
        for (i, c) in text.char_indices() {
            match (is_word(c), open) {
                (true, None) => open = Some(i),
                (false, Some(s)) => {
                    spans.push((s, i));
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(s) = open {
            spans.push((s, text.len()));
        }
        let mut flagged = vec![0];
        for &(s, e) in &spans {
            flagged.push(flagged[flagged.len() - 1] + usize::from(flag(&text[s..e])));
        }
        Self { spans, flagged }
    }

    /// Runs wholly before `to`, and the run cut by it, if any.
    fn ending_by(&self, to: usize) -> (usize, Option<(usize, usize)>) {
        let whole = self.spans.partition_point(|&(_, e)| e <= to);
        let cut = self.spans.get(whole).copied().filter(|&(s, _)| s < to);
        (whole, cut)
    }
}

impl<'a> SentenceIndex<'a> {
    fn new(text: &'a str, pack: &'a LanguagePack) -> Self {
        let searchable = !pack.suspending_words.contains(&"") && !pack.infinitive_marker.is_empty();
        let mut terminators = Vec::new();
        let mut clause_ends = Vec::new();
        let mut dash_ends = Vec::new();
        for (i, c) in text.char_indices() {
            if matches!(c, '.' | '!' | '?') {
                terminators.push(i);
            }
            if CLAUSE_BREAKS.contains(&c) {
                clause_ends.push(i + c.len_utf8());
            }
        }
        // Overlapping pairs ("---") each end a clause, as `rfind` sees them.
        dash_ends.extend(
            text.as_bytes()
                .windows(2)
                .enumerate()
                .filter(|(_, pair)| *pair == b"--")
                .map(|(i, _)| i + 2),
        );
        Self {
            text,
            pack,
            searchable,
            terminators,
            clause_ends,
            dash_ends,
            letters: Runs::new(text, char::is_alphabetic, |word| {
                let lower = word.to_lowercase();
                lower == word && pack.suspending_words.contains(&lower.as_str())
            }),
            alphanumerics: Runs::new(
                text,
                |c| c.is_ascii_alphanumeric(),
                |word| {
                    let lower = word.to_lowercase();
                    pack.suspending_words.contains(&lower.as_str())
                        || lower == pack.infinitive_marker
                },
            ),
        }
    }

    fn suspended_before(&self, from: usize) -> bool {
        if !self.searchable {
            return suspended_before(self.text, from, self.pack);
        }
        let (whole, cut) = self.alphanumerics.ending_by(from);
        if self.alphanumerics.flagged[whole] > 0 {
            return true;
        }
        cut.is_some_and(|(start, _)| {
            let lower = self.text[start..from].to_lowercase();
            self.pack.suspending_words.contains(&lower.as_str())
                || lower == self.pack.infinitive_marker
        })
    }

    fn ends_in_question(&self, from: usize) -> bool {
        self.terminators
            .get(self.terminators.partition_point(|&i| i < from))
            .is_some_and(|&i| self.text[i..].starts_with('?'))
    }

    fn conditioned_before(&self, from: usize) -> bool {
        if !self.searchable {
            return conditioned_before(self.text, from, self.pack);
        }
        let last_end = |ends: &[usize]| {
            ends.partition_point(|&e| e <= from)
                .checked_sub(1)
                .map(|i| ends[i])
        };
        let clause_start = last_end(&self.clause_ends)
            .max(last_end(&self.dash_ends))
            .unwrap_or(0);
        let suspends = |word: &str, first: bool| {
            let lower = word.to_lowercase();
            self.pack.suspending_words.contains(&lower.as_str())
                && (word == lower || (first && lower != "may"))
        };
        // The first segment is a word only when a run of letters opens the clause.
        let first = self
            .letters
            .spans
            .get(
                self.letters
                    .spans
                    .partition_point(|&(s, _)| s < clause_start),
            )
            .filter(|&&(s, _)| s == clause_start && s < from);
        let opener = first.map_or("", |&(s, e)| &self.text[s..e.min(from)]);
        if suspends(opener, true) {
            return true;
        }
        let letters = &self.letters;
        let (whole, cut) = letters.ending_by(from);
        let after = letters.spans.partition_point(|&(s, _)| s <= clause_start);
        if whole > after && letters.flagged[whole] > letters.flagged[after] {
            return true;
        }
        cut.is_some_and(|(start, _)| {
            start > clause_start && suspends(&self.text[start..from], false)
        })
    }
}

const CLAUSE_BREAKS: [char; 7] = [
    ';', ':', '\u{2014}', '"', '\u{201C}', '\u{201D}', '\u{2018}',
];

pub(super) fn conditioned_before(text: &str, from: usize, pack: &LanguagePack) -> bool {
    let prefix = &text[..from];
    let clause_start = prefix
        .rfind([
            ';', ':', '\u{2014}', '"', '\u{201C}', '\u{201D}', '\u{2018}',
        ])
        .map(|i| i + prefix[i..].chars().next().map_or(1, char::len_utf8))
        .max(prefix.rfind("--").map(|i| i + 2))
        .unwrap_or(0);
    text[clause_start..from]
        .split(|c: char| !c.is_alphabetic())
        .enumerate()
        .any(|(index, word)| {
            lists(pack.suspending_words, word)
                && (!word.contains(char::is_uppercase)
                    || (index == 0 && !word.eq_ignore_ascii_case("may")))
        })
}

fn usable_mention(entity: &EntityCandidate, pack: &LanguagePack) -> bool {
    !(entity.pronoun && lists(pack.plural_pronouns, &entity.text))
}

// An object pronoun must close its phrase. In “kissed her cheek”, “her” is possessive.
pub(super) fn pronoun_fits_phrase(
    text: &str,
    entity: &EntityCandidate,
    pack: &LanguagePack,
    subject: bool,
) -> bool {
    if !entity.pronoun {
        return true;
    }
    let word = entity.text.as_str();
    if among(&["my", "his", "their", "its", "our"], word) {
        return false;
    }
    if subject {
        word.eq_ignore_ascii_case("i") || lists(pack.subject_pronouns, word)
    } else {
        !among(&["i", "he", "she", "we", "they"], word)
            && object_pronoun_ends_phrase(text, entity.end, pack)
    }
}

fn object_pronoun_ends_phrase(text: &str, from: usize, pack: &LanguagePack) -> bool {
    let rest = text[from..].trim_start();
    match rest.chars().next() {
        None => true,
        Some(c) if !c.is_alphabetic() => true,
        Some(_) => {
            let end = rest
                .find(|c: char| !c.is_alphabetic())
                .unwrap_or(rest.len());
            lists(pack.object_followers, &rest[..end])
        }
    }
}

/// What a mention names, where a relation needs a person and nothing but its capital says so.
pub(super) fn kind_of(
    text: &str,
    entity: &EntityCandidate,
    pack: &LanguagePack,
    scope: &Scope,
) -> Kind {
    match classify(text, entity, scope.register, pack) {
        Kind::Person | Kind::Unknown
            if !entity.pronoun && scope.register.is_setting(&entity.normalized) =>
        {
            Kind::Place
        }
        Kind::Unknown if scope.ordinary.contains_key(&entity.normalized) => Kind::Thing,
        Kind::Person if scope.ordinary.get(&entity.normalized) == Some(&true) => Kind::Thing,
        kind => kind,
    }
}

fn window_tokens(between: &str) -> Option<Vec<&str>> {
    if between
        .chars()
        .any(|c| !(c.is_alphabetic() || c.is_whitespace() || matches!(c, ',' | '\'' | '-')))
    {
        return None;
    }
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, c) in between
        .char_indices()
        .chain(std::iter::once((between.len(), ' ')))
    {
        if c.is_whitespace() || c == ',' {
            if let Some(from) = start.take() {
                tokens.push(&between[from..index]);
            }
            if c == ',' {
                tokens.push(",");
            }
        } else {
            start.get_or_insert(index);
        }
    }
    Some(tokens)
}

fn match_phrase_rules(
    text: &str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &LanguagePack,
    scope: &Scope,
    between: &str,
    gap: usize,
) -> Option<PatternMatch> {
    if !pronoun_fits_phrase(text, subj, pack, true) || !pronoun_fits_phrase(text, obj, pack, false)
    {
        return None;
    }
    let mut tokens = window_tokens(between)?;
    if tokens.first() == Some(&",") {
        if !matches!(tokens.get(1), Some(&"who") | Some(&"whom")) {
            return None;
        }
        tokens.drain(..2);
    }
    while tokens
        .last()
        .is_some_and(|w| pack.phrase_trailers.contains(w))
    {
        tokens.pop();
    }
    if tokens.is_empty() || tokens.contains(&",") {
        return None;
    }

    if opens_possessive(text, obj.end, pack) {
        return None;
    }

    let (subject_kind, object_kind) = (
        kind_of(text, subj, pack, scope),
        kind_of(text, obj, pack, scope),
    );
    for split in 0..tokens.len() {
        if !tokens[..split]
            .iter()
            .all(|w| pack.phrase_fillers.contains(w))
        {
            break;
        }
        let rest = tokens[split..].join(" ");
        for rule in pack.phrase_rules {
            if !rule.phrases.contains(&rest.as_str()) {
                continue;
            }
            if !rule.subject.admits(subject_kind) || !rule.object.admits(object_kind) {
                continue;
            }
            if rule.relation == "knows" && knowledge::opens_complement(&text[obj.end..]) {
                continue;
            }
            let after = &text[obj.end..];
            if !rule.passive && takes_more(&rest, after, pack)
                || !rule.passive
                    && !tokens[..split].iter().any(|w| w.starts_with("d"))
                    && lacks_subject(&rest, rule, text, subj)
                || split == 0 && rest.starts_with("in ") && after.starts_with('!')
                || rule.relation == "spouse_of"
                    && text[..subj.start]
                        .split_whitespace()
                        .next_back()
                        .is_some_and(|w| among(&["before", "until", "till"], w))
            {
                continue;
            }
            return Some(
                PatternMatch::new(rule.relation, rule.rule, rule.base, gap).swapped(rule.passive),
            );
        }
    }
    None
}

/// Whether what follows the person changes what the verb says: “saved her that errand”, “taught me
/// to be vain”, “beat him by five”, “struck me as sulky”, “proposed to her that they should go”.
fn takes_more(verb: &str, after: &str, pack: &LanguagePack) -> bool {
    let mut words = after.split_whitespace();
    let next = words.next().unwrap_or("");
    match verb.split(' ').next_back().unwrap_or("") {
        "saved" | "saves" | "save" => {
            after.starts_with(' ')
                && (lists(pack.determiners, next)
                    || among(&["that", "this", "some", "any", "much", "trouble"], next))
        }
        "taught" | "teaches" | "teach" => {
            among(&["to", "that", "how", "what", "not"], next)
                || next == "a" && words.next().is_some_and(|word| word.starts_with("lesson"))
        }
        "beat" | "beats" => among(&["by", "at", "to", "in"], next),
        "struck" | "strikes" | "strike" | "slapped" | "slaps"
            if [
                " on the back",
                " on the shoulder",
                " on his back",
                " on his shoulder",
            ]
            .iter()
            .any(|friendly| after.starts_with(friendly)) =>
        {
            true
        }
        "raised" | "raises" | "raise" => among(&["in", "up", "from", "out", "to", "onto"], next),
        "struck" | "strikes" | "strike" => {
            after
                .split(['.', ';', '!', '?'])
                .next()
                .is_some_and(|rest| rest.contains(" as being "))
                || next == "as"
                    && words.next().is_some_and(|word| {
                        word.starts_with(char::is_lowercase)
                            && !among(&["the", "his", "her", "their", "if"], word)
                            && !lists(pack.subject_pronouns, word)
                    })
        }
        "to" if verb.starts_with("propose") => {
            among(&["that", "to", "a", "an", "some", "another"], next)
        }
        _ => false,
    }
}

/// Whether a phrase opens with a verb form that “he” or one named person cannot take, as in
/// “Fanny live with me!” or “see Nora help Dev”.
fn lacks_subject(phrase: &str, rule: &PhraseRule, text: &str, subj: &EntityCandidate) -> bool {
    let (verb, _) = phrase.split_once(' ').unwrap_or((phrase, ""));
    let inflected = rule.phrases.iter().any(|other| {
        let other = other.split(' ').next().unwrap_or("");
        other
            .strip_prefix(verb)
            .is_some_and(|end| matches!(end, "s" | "es"))
    });
    let alone = if subj.pronoun {
        among(&["he", "she"], &subj.text)
    } else {
        !text[..subj.start].trim_end().ends_with(" and")
    };
    inflected && alone
}

/// Whether the words before a clause deny it or only suppose it, as in “do not fancy that” and “in
/// case”.
fn disbelieved_before(text: &str, from: usize, pack: &LanguagePack) -> bool {
    let before = text[..from].trim_end();
    if [" in case", " as though", " lest", " not that", "Not that"]
        .iter()
        .any(|supposed| before.ends_with(supposed))
    {
        return true;
    }
    let opening = before.strip_suffix(" that").unwrap_or(before);
    if ["Suppose", "Supposing", " supposing"]
        .iter()
        .any(|supposed| opening.ends_with(supposed))
    {
        return true;
    }
    let mut words = before
        .split_whitespace()
        .rev()
        .take_while(|word| !word.ends_with(['.', ';', ':', '!', '?']))
        .skip_while(|word| *word == "that");
    words.next().is_some_and(|verb| {
        among(
            &[
                "fancy", "think", "believe", "suppose", "imagine", "pretend", "say",
            ],
            verb,
        )
    }) && words.take(2).any(|word| {
        lists(pack.negators, word) || word.ends_with("n't") || word.ends_with("n\u{2019}t")
    })
}

fn match_plural_pair(
    text: &str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &LanguagePack,
    scope: &Scope,
    between: &str,
    gap: usize,
) -> Option<PatternMatch> {
    if between.trim() != pack.phrase_conjunction.trim() || subj.pronoun || obj.pronoun {
        return None;
    }
    // Pairwise extraction would attribute a three-person subject to just its last two members.
    if text[..subj.start].trim_end().ends_with(',') {
        return None;
    }
    let mut words = text[obj.end..]
        .split(|c: char| !c.is_alphabetic() && c != '\'')
        .filter(|w| !w.is_empty())
        .peekable();
    let copula = words.next()?;
    let perfect = among(&["had", "have"], copula);
    if !lists(pack.plural_copulas, copula)
        && !(perfect && words.next_if(|w| w.eq_ignore_ascii_case("been")).is_some())
    {
        return None;
    }
    let mut word = words.next()?;
    let mut denied = false;
    if lists(pack.negators, word) {
        denied = true;
        let no_longer = word.eq_ignore_ascii_case("no");
        word = words.next()?;
        if no_longer && word.eq_ignore_ascii_case("longer") {
            word = words.next()?;
        }
    }
    let mut skipped = 0;
    while skipped < 2
        && pack
            .appositive_modifiers
            .iter()
            .chain(pack.plural_modifiers)
            .any(|m| word.eq_ignore_ascii_case(m))
    {
        word = words.next()?;
        skipped += 1;
    }
    let (_, relation, base) = pack
        .plural_nouns
        .iter()
        .find(|(noun, _, _)| word.eq_ignore_ascii_case(noun))?;
    if !Slot::Person.admits(kind_of(text, subj, pack, scope))
        || !Slot::Person.admits(kind_of(text, obj, pack, scope))
    {
        return None;
    }
    let end = word.as_ptr() as usize - text.as_ptr() as usize + word.len();
    let mut found = PatternMatch::new(
        relation,
        format!("plural-{}-pattern", word.to_ascii_lowercase()),
        *base,
        gap,
    )
    .span_end(end);
    if let Some((role, _, _)) = pack.possessive_nouns.iter().find(|(role, name, _)| {
        name == relation
            && word
                .strip_suffix(['s', 'S'])
                .is_some_and(|w| w.eq_ignore_ascii_case(role))
    }) {
        found = found.role(role);
    }
    if denied {
        found = found.stance(Stance::Denied);
    }
    Some(found)
}

fn match_kin_prefix(
    text: &str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &LanguagePack,
    scope: &Scope,
    between: &str,
    gap: usize,
) -> Option<PatternMatch> {
    let pronoun_possessor = subj.pronoun && lists(pack.possessive_pronouns, &subj.text);
    let rest = if pronoun_possessor {
        between
    } else if subj.pronoun {
        return None;
    } else {
        between.strip_prefix(pack.possessive_clitic)?
    };
    if !rest.starts_with(' ') {
        return None;
    }
    if rest.trim_end().ends_with(',')
        && !text[obj.end..]
            .trim_start()
            .starts_with([',', '.', ';', '?', '!', '”', '"'])
    {
        return None;
    }
    let tokens = window_tokens(rest.trim_end_matches([' ', ',']))?;
    let (noun, modifiers) = tokens.split_last()?;
    if tokens.contains(&",")
        || !modifiers
            .iter()
            .all(|w| pack.appositive_modifiers.contains(w))
    {
        return None;
    }
    let (role, relation, base) = pack.possessive_nouns.iter().find(|(n, _, _)| n == noun)?;
    if obj.pronoun {
        return None;
    }
    if !Slot::Person.admits(kind_of(text, subj, pack, scope))
        || !Slot::Person.admits(kind_of(text, obj, pack, scope))
    {
        return None;
    }
    if pronoun_possessor && !possessor_is_sure(subj, scope, pack) {
        return None;
    }
    if pronoun_possessor
        && !super::entities::coreference::role_gender_agrees(scope.register, &obj.normalized, role)
    {
        return None;
    }
    let base = if pronoun_possessor {
        base - 0.12
    } else {
        *base
    };
    Some(
        PatternMatch::new(relation, format!("kin-prefix-{noun}-pattern"), base, gap)
            .role(role)
            .swapped(true),
    )
}

fn match_pronoun_possessive(
    text: &str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &LanguagePack,
    scope: &Scope,
    between: &str,
    gap: usize,
) -> Option<PatternMatch> {
    if !obj.pronoun
        || subj.pronoun
        || !lists(pack.possessive_pronouns, &obj.text)
        || !(between == " " || is_possessive_link(between, pack))
    {
        return None;
    }
    let rest = &text[obj.end..];
    let phrase = &rest[..possessed_noun_phrase_len(rest, pack)];
    if !phrase.starts_with(' ') {
        return None;
    }
    if !Slot::Person.admits(kind_of(text, subj, pack, scope)) {
        return None;
    }
    if !possessor_is_sure(obj, scope, pack) {
        return None;
    }
    for ((noun, relation, base), [noun_start, noun_end]) in possessed(phrase, pack) {
        if !phrase[..noun_start]
            .split_whitespace()
            .all(|w| lists(pack.appositive_modifiers, w))
        {
            continue;
        }
        let base = if is_first_person(obj, pack) {
            *base
        } else {
            base - 0.12
        };
        return Some(
            PatternMatch::new(relation, format!("pronoun-{noun}-pattern"), base, gap)
                .role(noun)
                .span_end(obj.end + noun_end),
        );
    }
    None
}

fn is_first_person(entity: &EntityCandidate, pack: &LanguagePack) -> bool {
    lists(pack.first_person_pronouns, &entity.text)
}

fn possessor_is_sure(pronoun: &EntityCandidate, scope: &Scope, pack: &LanguagePack) -> bool {
    scope.weighed
        || is_first_person(pronoun, pack)
        || scope
            .register
            .allows(&pronoun.text, &pronoun.normalized, pack)
}

fn match_rules(
    text: &str,
    subj: &EntityCandidate,
    obj: &EntityCandidate,
    pack: &LanguagePack,
    between: &str,
    gap: usize,
) -> Option<PatternMatch> {
    let after_obj = &text[obj.end..];
    let bytes = after_obj.as_bytes();
    let clitic_len = clitic_len(bytes, pack).unwrap_or(0);
    let possessive = clitic_len > 0 && matches!(bytes.get(clitic_len), Some(b' ') | Some(b'.'));

    if possessive && is_possessive_link(between, pack) {
        let rest = &after_obj[clitic_len..];
        let phrase = &rest[..possessed_noun_phrase_len(rest, pack)];
        let phrase_start = obj.end + clitic_len;

        if let Some(((noun, relation, base), [_, noun_end])) = possessed(phrase, pack).next() {
            return Some(
                PatternMatch::new(relation, format!("possessive-{noun}-pattern"), *base, gap)
                    .role(noun)
                    .span_end(phrase_start + noun_end),
            );
        }
    }

    if let Some(noun) = of_genitive_noun(between, pack) {
        // “A friend of her brother-in-law” is not her friend.
        if !opens_possessive(text, obj.end, pack)
            && (!obj.pronoun || object_pronoun_ends_phrase(text, obj.end, pack))
        {
            if let Some((role, relation, base)) =
                pack.possessive_nouns.iter().find(|(n, _, _)| *n == noun)
            {
                return Some(
                    PatternMatch::new(relation, format!("of-genitive-{noun}-pattern"), *base, gap)
                        .role(role),
                );
            }
        }
    }

    // A second possessive in “Elena's mother was Marco's sister” makes Marco the possessor.
    if let Some(phrase) = reversed_possessive_phrase(between, pack) {
        if !opens_possessive(text, obj.end, pack) {
            if let Some(((noun, relation, base), _)) = possessed(phrase, pack).next() {
                return Some(
                    PatternMatch::new(relation, format!("possessive-{noun}-pattern"), *base, gap)
                        .role(noun)
                        .swapped(true),
                );
            }
        }
    }

    if opens_possessive(text, subj.end, pack)
        || opens_possessive(text, obj.end, pack)
        || super::entities::coreference::genitive_head(text, obj.start, pack).is_some()
        || !pronoun_fits_phrase(text, subj, pack, true)
        || !pronoun_fits_phrase(text, obj, pack, false)
    {
        return None;
    }
    if let Some(m) = match_verb_rules(between, pack.verb_rules, gap) {
        return Some(m);
    }
    if between.contains(pack.relative_opener) {
        if let Some(m) = match_verb_rules(between, pack.relative_rules, gap) {
            return Some(m);
        }
    }

    None
}

fn match_verb_rules(between: &str, rules: &[VerbRule], gap: usize) -> Option<PatternMatch> {
    rules
        .iter()
        .find(|rule| {
            between.contains(rule.marker)
                && rule.also.map_or(true, |also| between.contains(also))
                && !(rule.marker.trim_start() == "work" && is_employment_sought(between))
        })
        .map(|rule| {
            let passive = rule
                .passive_marker
                .is_some_and(|marker| between.contains(marker));
            PatternMatch::new(rule.relation, rule.rule, rule.base, gap).swapped(passive)
        })
}

/// Whether “work” is what someone wants, finds or does, as in “had wanted work at Oniton”.
fn is_employment_sought(between: &str) -> bool {
    const HELPERS: &[&str] = &[
        "to", "do", "does", "did", "not", "will", "would", "can", "could", "must", "who", "all",
        "both", "still", "also", "now",
    ];
    let mut before = "";
    for word in between.split_whitespace() {
        if word == "work" {
            return !(before.is_empty()
                || before.ends_with("ly")
                || before.ends_with("n't")
                || HELPERS.contains(&before));
        }
        before = word;
    }
    false
}

/// Whether a person's title allows their part in a family: “my aunt Bertram” is not Mr. Bertram,
/// though the shared surname may have joined them.
pub fn suits_title(fact: &TripleCandidate, pack: &LanguagePack) -> bool {
    let title = fact.subject.split('_').next().unwrap_or("");
    let role = fact
        .relation
        .strip_suffix("_of")
        .and_then(|role| super::entities::coreference::role_gender(&role.replace('_', "-")));
    match role {
        Some(Gender::Feminine) => !pack.masculine_titles.contains(&title),
        Some(Gender::Masculine) => !pack.feminine_titles.contains(&title),
        None => true,
    }
}

/// Map a relation through the caller's ontology, falling back to the original label.
pub fn normalize_relation(rel: &str, ontology: &BTreeMap<String, String>) -> String {
    if ontology.is_empty() {
        return rel.to_string();
    }
    let rel_lower = rel.to_lowercase();

    if let Some(canonical) = ontology.get(&rel_lower) {
        canonical.clone()
    } else {
        rel.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heuristic::pack::ENGLISH;

    #[test]
    fn sentence_index_matches_the_prefix_scans_at_every_position() {
        let texts = [
            "",
            "If Ana left, Bo stayed; unless Cy may go: Di would not.",
            "Ana said \"if Bo comes\" and Cy\u{201C}might go\u{201D}then Di--may leave.",
            "May Ana come? Ana may. Whether Bo --- should---could leave\u{2014}if so.",
            "to go to Ana, who wants to know whether Bo is here! Does Cy?",
            "ifx xif IF If iF mayor MAY May\u{2018}may\u{2019}should",
            "Zoë would \u{0130}f if Ünless to Ana: if. Bo? Cy! Di.",
            "a--b---c----d; e:f\"g\u{201C}h\u{201D}i\u{2018}j if k",
            "Ana, Bo, Cy, Di, Ed, Flo",
            "no terminators and would not end",
        ];
        for text in texts {
            let index = SentenceIndex::new(text, &ENGLISH);
            assert!(index.searchable);
            for from in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                assert_eq!(
                    index.conditioned_before(from),
                    conditioned_before(text, from, &ENGLISH),
                    "conditioned {text:?} from {from}"
                );
                assert_eq!(
                    index.suspended_before(from),
                    suspended_before(text, from, &ENGLISH),
                    "suspended {text:?} from {from}"
                );
                assert_eq!(
                    index.ends_in_question(from),
                    ends_in_question(text, from),
                    "question {text:?} from {from}"
                );
            }
        }
    }
}

#[cfg(test)]
mod timing {
    use super::*;
    use crate::heuristic::pack::ENGLISH;

    /// Wall-clock only; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn extract_relations_on_an_unpunctuated_name_list() {
        for names in [10_000usize, 20_000, 40_000] {
            let list: Vec<String> = (0..names)
                .map(|mut n| {
                    let mut name = String::from("Q");
                    for _ in 0..4 {
                        name.push((b'a' + (n % 26) as u8) as char);
                        n /= 26;
                    }
                    name
                })
                .collect();
            let text = format!("The roster reads {}", list.join(", "));
            let entities = crate::heuristic::extract_entities(&text, &BTreeMap::new());
            let register = Register::default();
            let quotes = QuoteMap::default();
            let ordinary = BTreeMap::new();
            let scope = Scope {
                ordinary: &ordinary,
                register: &register,
                quotes: &quotes,
                weighed: false,
            };
            let started = std::time::Instant::now();
            let found = extract_relations(&text, &entities, &BTreeMap::new(), &ENGLISH, &scope);
            eprintln!(
                "extract_relations: {} mentions, {} relations, {:?}",
                entities.len(),
                found.len(),
                started.elapsed()
            );
        }
    }
}
