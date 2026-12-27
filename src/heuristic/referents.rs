//! Who each “he” and “she” means, weighed over everyone the surrounding text mentions, including
//! people it never names.

use super::dialogue;
use super::entities::coreference::{
    is_character_profile_candidate, is_possible_person, Document, Sentence,
};
use super::entities::register::{classify, PronounClass};
use super::entities::{given, EntityCandidate};
use super::forest::{choose, REFERENTS};
use super::pack::{among, lists, LanguagePack};
use crate::types::{CharacterProfile, DialogueLine, Gender};
use crate::Result;
use std::collections::{BTreeMap, BTreeSet};

pub(super) mod listeners;

/// Evidence for one possible referent of one pronoun.
pub(super) const EVIDENCE: usize = 63;
/// How far back to look for people, in bytes, and how many to weigh.
const REACH: usize = 8_000;
const WEIGHED: usize = 12;

/// Someone a pronoun may mean.
pub(super) struct Possible {
    /// The canonical ID, or the noun for a person the text only describes.
    pub who: String,
    pub described: bool,
    /// The words that last mentioned them, before the pronoun.
    pub last: Option<[usize; 2]>,
    pub evidence: [f32; EVIDENCE],
    pub chance: f32,
}

pub(super) struct Referent {
    /// The sentence the pronoun is in, and its place there.
    pub sentence: usize,
    pub at: [usize; 2],
    pub text: &'static str,
    pub quoted: bool,
    pub possible: Vec<Possible>,
}

impl Referent {
    /// The likeliest named person and how likely, if nobody else is likelier.
    pub fn best(&self) -> Option<(&str, f32)> {
        self.possible
            .iter()
            .max_by(|a, b| a.chance.total_cmp(&b.chance))
            .filter(|p| !p.described)
            .map(|p| (p.who.as_str(), p.chance))
    }
}

/// What the text has established before anyone's pronouns are weighed.
pub(super) struct Setting<'a> {
    pub text: &'a str,
    pub document: &'a Document<'a>,
    pub mentions: &'a [Vec<EntityCandidate>],
    pub characters: &'a [CharacterProfile],
    pub joins: &'a BTreeMap<String, String>,
    /// Names the caller has said belong to someone.
    pub given: &'a BTreeMap<String, String>,
    pub pack: &'a LanguagePack,
}

/// Everyone the text mentions, and where.
pub(super) struct People<'a> {
    setting: Setting<'a>,
    people: Vec<Person>,
    /// In the order of the text.
    occurrences: Vec<Occurrence>,
    known: BTreeMap<String, usize>,
    /// The paragraph of each sentence.
    paragraphs: Vec<usize>,
}

struct Person {
    name: String,
    described: bool,
    /// What the text shows, and what the name or noun suggests.
    shown: Option<Gender>,
    named: Option<Gender>,
    mentions: usize,
}

struct Occurrence {
    start: usize,
    end: usize,
    who: usize,
    sentence: usize,
    /// Words between the start of the sentence and the mention.
    depth: usize,
    nominal: bool,
    quoted: bool,
    possessive: bool,
    toward: bool,
    /// What kind of word follows.
    next: f32,
}

struct Pronoun {
    sentence: usize,
    at: [usize; 2],
    text: &'static str,
    feminine: bool,
}

/// Nouns for people who may never be named, by the pronoun they take.
pub(super) const MEN: &[&str] = &[
    "bachelor",
    "baron",
    "bishop",
    "blacksmith",
    "boy",
    "bridegroom",
    "brother",
    "butler",
    "captain",
    "chap",
    "clergyman",
    "clerk",
    "coachman",
    "colonel",
    "constable",
    "count",
    "driver",
    "duke",
    "farmer",
    "father",
    "fellow",
    "footman",
    "gentleman",
    "grandfather",
    "groom",
    "headmaster",
    "host",
    "husband",
    "inspector",
    "king",
    "lad",
    "landlord",
    "lord",
    "man",
    "master",
    "miller",
    "monk",
    "nephew",
    "parson",
    "peasant",
    "policeman",
    "porter",
    "priest",
    "prince",
    "sailor",
    "schoolmaster",
    "sergeant",
    "soldier",
    "son",
    "squire",
    "stepfather",
    "uncle",
    "vicar",
    "waiter",
    "widower",
];
pub(super) const WOMEN: &[&str] = &[
    "actress",
    "aunt",
    "bride",
    "cook",
    "countess",
    "daughter",
    "duchess",
    "girl",
    "governess",
    "grandmother",
    "heroine",
    "hostess",
    "housekeeper",
    "housemaid",
    "lady",
    "landlady",
    "lass",
    "maid",
    "maiden",
    "mistress",
    "mother",
    "niece",
    "nun",
    "nurse",
    "princess",
    "queen",
    "seamstress",
    "sister",
    "spinster",
    "stepmother",
    "waitress",
    "widow",
    "wife",
    "woman",
];
const EITHER: &[&str] = &[
    "artist",
    "author",
    "baby",
    "child",
    "companion",
    "cousin",
    "creature",
    "detective",
    "doctor",
    "friend",
    "guest",
    "infant",
    "invalid",
    "judge",
    "lawyer",
    "lodger",
    "lover",
    "minister",
    "murderer",
    "neighbor",
    "neighbour",
    "newcomer",
    "officer",
    "orphan",
    "painter",
    "passenger",
    "patient",
    "person",
    "poet",
    "prisoner",
    "pupil",
    "servant",
    "speaker",
    "stranger",
    "student",
    "surgeon",
    "teacher",
    "thief",
    "traveler",
    "traveller",
    "visitor",
    "writer",
];
/// Words that open a description of a person.
const OPENERS: &[&str; 14] = &[
    "a", "an", "another", "her", "his", "my", "one", "our", "some", "that", "the", "their", "this",
    "your",
];
const JOINING: &[&str; 28] = &[
    "after", "although", "and", "as", "because", "before", "but", "for", "how", "if", "nor", "or",
    "since", "so", "than", "that", "then", "though", "till", "until", "what", "when", "where",
    "whether", "which", "while", "who", "yet",
];
const PLACING: &[&str; 20] = &[
    "about", "against", "at", "behind", "beside", "between", "by", "from", "in", "into", "near",
    "of", "on", "over", "to", "toward", "towards", "under", "upon", "with",
];
/// Words that cannot open what “her” possesses, so “her” before them is an object.
const AFTER_OBJECT: &[&str] = &[
    "a",
    "about",
    "after",
    "again",
    "against",
    "all",
    "an",
    "and",
    "any",
    "as",
    "at",
    "away",
    "because",
    "before",
    "beside",
    "but",
    "by",
    "down",
    "for",
    "from",
    "her",
    "here",
    "his",
    "how",
    "if",
    "in",
    "into",
    "its",
    "like",
    "my",
    "not",
    "nothing",
    "now",
    "of",
    "off",
    "on",
    "once",
    "or",
    "our",
    "out",
    "over",
    "so",
    "some",
    "something",
    "than",
    "that",
    "the",
    "their",
    "then",
    "there",
    "these",
    "this",
    "those",
    "through",
    "till",
    "to",
    "too",
    "toward",
    "towards",
    "under",
    "until",
    "up",
    "upon",
    "what",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "who",
    "why",
    "with",
    "without",
    "your",
];

fn word_class(word: Option<&str>) -> f32 {
    match word {
        None => 0.0,
        Some(word) if word.ends_with([',', ';', ':', '-', '—']) => 4.0,
        Some(word) if among(JOINING, word) => 1.0,
        Some(word) if among(PLACING, word) => 2.0,
        Some(_) => 3.0,
    }
}

/// Punctuation and words that open a clause, counted in the words between two mentions.
fn clauses_between(between: &str) -> [f32; 2] {
    let breaks = between
        .chars()
        .filter(|c| {
            matches!(c, ',' | ';' | ':' | '—' | '(' | ')') || dialogue::quotes::is_speech_mark(*c)
        })
        .count();
    let clauses = between
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| among(JOINING, word))
        .count();
    [capped(breaks, 4), capped(clauses, 4)]
}

fn log(distance: usize) -> f32 {
    (1.0 + distance as f32).log2()
}

fn capped(count: usize, cap: usize) -> f32 {
    count.min(cap) as f32
}

fn flag(value: bool) -> f32 {
    f32::from(u8::from(value))
}

/// Descriptions such as “an old gentleman” or “her mother”, as their start, noun and end.
fn descriptions(text: &str) -> impl Iterator<Item = (usize, &str, usize)> {
    let mut opener: Option<usize> = None;
    let mut since = 0;
    let mut end = 0;
    text.split(|c: char| !c.is_alphabetic() && c != '-')
        .filter(|word| !word.is_empty())
        .filter_map(move |word| {
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            let adjoining = text[end..start].chars().all(char::is_whitespace);
            end = start + word.len();
            if among(OPENERS, word) {
                opener = Some(start);
                since = 0;
                return None;
            }
            let open = opener.filter(|_| adjoining && word.starts_with(char::is_lowercase))?;
            if [MEN, WOMEN, EITHER]
                .iter()
                .any(|nouns| nouns.binary_search(&word).is_ok())
            {
                opener = None;
                return Some((open, word, end));
            }
            since += 1;
            if since > 3 {
                opener = None;
            }
            None
        })
}

impl<'a> People<'a> {
    pub fn gather(setting: Setting<'a>) -> Self {
        let mut people: Vec<Person> = Vec::new();
        let mut known = BTreeMap::<String, usize>::new();
        let kept = |id: &'a str| setting.joins.get(id).map_or(id, String::as_str);
        let newcomer = |id: &str| Person {
            shown: None,
            named: given::gender(id),
            name: id.to_string(),
            described: false,
            mentions: 0,
        };
        for profile in setting.characters {
            let id = kept(&profile.id);
            let at = known.get(id).copied().unwrap_or_else(|| {
                people.push(newcomer(id));
                known.insert(id.to_string(), people.len() - 1);
                people.len() - 1
            });
            people[at].shown = people[at].shown.or(profile.gender);
        }
        let mut described = BTreeMap::<&str, usize>::new();
        let given: BTreeSet<&str> = setting.given.values().map(String::as_str).collect();
        let mut occurrences = Vec::new();
        for (i, (sentence, mentions)) in setting
            .document
            .sentences
            .iter()
            .zip(setting.mentions)
            .enumerate()
        {
            let first = occurrences.len();
            let text = sentence.text;
            for mention in mentions.iter().chain(sentence.descriptions()) {
                if mention.pronoun
                    || !known.contains_key(kept(&mention.normalized))
                        && !given.contains(mention.normalized.as_str())
                        && !is_character_profile_candidate(
                            text,
                            mention,
                            &setting.document.register,
                            setting.pack,
                        )
                    || !is_possible_person(text, mention, &setting.document.register, setting.pack)
                {
                    continue;
                }
                let id = kept(&mention.normalized);
                let who = known.get(id).copied().unwrap_or_else(|| {
                    people.push(newcomer(id));
                    known.insert(id.to_string(), people.len() - 1);
                    people.len() - 1
                });
                let nominal = mention.text.starts_with(char::is_lowercase)
                    || mention.text.starts_with("The ")
                    || mention.text.starts_with("A ");
                occurrences.push(Self::occurrence(
                    sentence,
                    i,
                    [mention.start, mention.end],
                    who,
                    nominal,
                ));
            }
            for (start, noun, end) in descriptions(text) {
                let at = sentence.start;
                if occurrences[first..]
                    .iter()
                    .any(|o: &Occurrence| o.start < at + end && at + start < o.end)
                {
                    continue;
                }
                let who = *described.entry(noun).or_insert_with(|| {
                    people.push(Person {
                        name: noun.to_string(),
                        described: true,
                        shown: None,
                        named: if MEN.binary_search(&noun).is_ok() {
                            Some(Gender::Masculine)
                        } else if WOMEN.binary_search(&noun).is_ok() {
                            Some(Gender::Feminine)
                        } else {
                            None
                        },
                        mentions: 0,
                    });
                    people.len() - 1
                });
                occurrences.push(Self::occurrence(sentence, i, [start, end], who, true));
            }
            occurrences[first..].sort_by_key(|o| o.start);
        }
        for occurrence in &mut occurrences {
            people[occurrence.who].mentions += 1;
            occurrence.toward = setting.text[..occurrence.start]
                .trim_end()
                .rsplit(|c: char| !c.is_alphabetic())
                .next()
                .is_some_and(|word| lists(listeners::TOWARD, word));
        }
        let mut paragraph = 0;
        let paragraphs = setting
            .document
            .sentences
            .iter()
            .map(|s| {
                paragraph += usize::from(s.paragraph_start);
                paragraph
            })
            .collect();
        Self {
            setting,
            people,
            occurrences,
            known,
            paragraphs,
        }
    }

    fn identity(&self, id: &str) -> Option<usize> {
        let id = self.setting.joins.get(id).map_or(id, String::as_str);
        self.known.get(id).copied()
    }

    /// The speaker and listener of each line.
    fn parties(&self, lines: &[DialogueLine]) -> Vec<[Option<usize>; 2]> {
        lines
            .iter()
            .map(|line| [&line.speaker, &line.listener].map(|id| self.identity(id.as_deref()?)))
            .collect()
    }

    fn occurrence(
        sentence: &Sentence<'_>,
        i: usize,
        [start, end]: [usize; 2],
        who: usize,
        nominal: bool,
    ) -> Occurrence {
        let rest = &sentence.text[end..];
        Occurrence {
            start: sentence.start + start,
            end: sentence.start + end,
            who,
            sentence: i,
            depth: sentence.text[..start].split_whitespace().count(),
            nominal,
            quoted: sentence.quotes.inside(start),
            possessive: ["'s", "’s"].iter().any(|s| rest.starts_with(s)),
            toward: false,
            next: if rest.starts_with(' ') {
                word_class(rest.split_whitespace().next())
            } else {
                0.0
            },
        }
    }

    /// Weigh every “he” and “she” of the text, in order.
    pub fn referents(&self, lines: &[DialogueLine], threads: usize) -> Result<Vec<Referent>> {
        let Setting { document, pack, .. } = self.setting;
        let mut pronouns = Vec::new();
        for (i, sentence) in document.sentences.iter().enumerate() {
            for pronoun in &sentence.pronouns {
                let feminine = match classify(pronoun.text, pack) {
                    Some(PronounClass::Masculine) => false,
                    Some(PronounClass::Feminine) => true,
                    _ => continue,
                };
                pronouns.push(Pronoun {
                    sentence: i,
                    at: [sentence.start + pronoun.start, sentence.start + pronoun.end],
                    text: pronoun.text,
                    feminine,
                });
            }
        }
        let mut spoken: Vec<([usize; 2], usize)> = lines
            .iter()
            .enumerate()
            .flat_map(|(i, line)| line.spoken_spans.iter().map(move |&span| (span, i)))
            .collect();
        spoken.sort_unstable();
        let text = Text {
            setting: &self.setting,
            lines,
            people: &self.people,
            occurrences: &self.occurrences,
            pronouns: &pronouns,
            paragraphs: &self.paragraphs,
            spoken: &spoken,
            speakers: self.parties(lines),
            narrator: self.known.get("narrator").copied(),
        };
        let parts = crate::parallel::ranges(pronouns.len(), threads, |range| {
            let mut rows = Vec::new();
            let mut found: Vec<Referent> = range.map(|p| text.referent(p)).collect();
            for referent in &found {
                rows.extend(referent.possible.iter().map(|p| p.evidence));
            }
            let mut scores = &mut REFERENTS.scores(&rows)[..];
            for referent in &mut found {
                let (own, rest) = scores.split_at_mut(referent.possible.len());
                choose(own);
                for (possible, &mut chance) in referent.possible.iter_mut().zip(own) {
                    possible.chance = chance;
                }
                scores = rest;
            }
            Ok(found)
        })?;
        Ok(parts.into_iter().flatten().collect())
    }
}

struct Text<'a> {
    setting: &'a Setting<'a>,
    lines: &'a [DialogueLine],
    people: &'a [Person],
    occurrences: &'a [Occurrence],
    pronouns: &'a [Pronoun],
    paragraphs: &'a [usize],
    /// The quotations in order, each with its line.
    spoken: &'a [([usize; 2], usize)],
    /// The speaker and listener of each line.
    speakers: Vec<[Option<usize>; 2]>,
    narrator: Option<usize>,
}

#[derive(Default)]
struct Seen {
    who: usize,
    /// The latest mention before the pronoun, and people mentioned since.
    last: Option<usize>,
    in_sentence: usize,
    in_paragraph: usize,
    near: usize,
    wide: usize,
    after: Option<usize>,
}

impl Text<'_> {
    fn referent(&self, p: usize) -> Referent {
        let pronoun = &self.pronouns[p];
        let [start, end] = pronoun.at;
        let sentences = &self.setting.document.sentences;
        let sentence = &sentences[pronoun.sentence];
        let sentence_end = sentence.start + sentence.text.len();
        let paragraph = self.paragraphs[pronoun.sentence];
        let lines = self.lines;

        let quote = self.spoken.partition_point(|(span, _)| span[0] <= start);
        let inside = quote
            .checked_sub(1)
            .map(|q| self.spoken[q])
            .filter(|(span, _)| span[1] > start)
            .map(|(_, line)| line);
        // Lines come in source order, so the neighbours stand beside the insertion point.
        let after = lines.partition_point(|line| line.span[0] < start);
        let around = after.saturating_sub(2)..(after + 2).min(lines.len());
        let tag = around.clone().find(|&l| {
            lines[l]
                .tag_span
                .is_some_and(|[a, b]| a <= start && start < b)
        });
        let before_line = (after.saturating_sub(3)..after)
            .rev()
            .find(|&l| lines[l].span[1] <= start && Some(l) != inside);
        let next_line = (after < lines.len()).then_some(after);
        let here = |line: &usize| {
            let at = lines[*line].span[0];
            let s = sentences
                .partition_point(|s| s.start <= at)
                .saturating_sub(1);
            self.paragraphs[s] == paragraph
        };
        let before_here = before_line.filter(here);
        let next_here = next_line.filter(here);

        let first_after = self.occurrences.partition_point(|o| o.start < start);
        let mut found: Vec<Seen> = Vec::with_capacity(WEIGHED);
        let mut first_in_paragraph = None;
        let mut sentence_first = None;
        let mut previous_first = None;
        for o in (0..first_after).rev() {
            let occurrence = &self.occurrences[o];
            if start - occurrence.start > REACH {
                break;
            }
            if occurrence.end > start {
                continue;
            }
            let at = match found.iter().position(|seen| seen.who == occurrence.who) {
                Some(at) => at,
                None if found.len() < WEIGHED => {
                    found.push(Seen {
                        who: occurrence.who,
                        last: Some(o),
                        ..Seen::default()
                    });
                    found.len() - 1
                }
                None if start - occurrence.start > 5_000 => break,
                None => continue,
            };
            let seen = &mut found[at];
            let distance = start - occurrence.start;
            seen.near += usize::from(distance <= 1_000);
            seen.wide += usize::from(distance <= 5_000);
            if occurrence.sentence == pronoun.sentence {
                seen.in_sentence += 1;
                sentence_first = Some(occurrence.who);
            } else if occurrence.sentence + 1 == pronoun.sentence {
                previous_first = Some(occurrence.who);
            }
            if self.paragraphs[occurrence.sentence] == paragraph {
                seen.in_paragraph += 1;
                if !occurrence.quoted {
                    first_in_paragraph = Some(occurrence.who);
                }
            }
        }
        let recent = found.len();
        let add = |found: &mut Vec<Seen>, who: usize| match found.iter().position(|s| s.who == who)
        {
            Some(at) => at,
            None => {
                found.push(Seen {
                    who,
                    ..Seen::default()
                });
                found.len() - 1
            }
        };
        for occurrence in self.occurrences[first_after..]
            .iter()
            .take_while(|o| o.start < sentence_end)
            .filter(|o| o.start >= end)
            .take(3)
        {
            let at = add(&mut found, occurrence.who);
            found[at].after.get_or_insert(occurrence.start - end);
        }
        for line in [inside, tag, before_line, next_line].into_iter().flatten() {
            for who in self.speakers[line].into_iter().flatten() {
                add(&mut found, who);
            }
        }
        // A narrator says “I”, so outside speech nobody calls them “he”.
        let narrator = self.narrator;
        let mut place = 0;
        let mut kept = 0;
        found.retain(|seen| {
            let keep = Some(seen.who) != narrator || inside.is_some();
            kept += usize::from(keep && place < recent);
            place += 1;
            keep
        });
        let recent = kept;

        let wanted = if pronoun.feminine {
            Gender::Feminine
        } else {
            Gender::Masculine
        };
        let agrees = |gender: Option<Gender>| match gender {
            None => 0.0,
            Some(gender) if gender == wanted => 1.0,
            Some(_) => -1.0f32,
        };
        let agreement: Vec<[f32; 3]> = found
            .iter()
            .map(|seen| {
                let person = &self.people[seen.who];
                let (shown, named) = (agrees(person.shown), agrees(person.named));
                [if named == 0.0 { shown } else { named }, shown, named]
            })
            .collect();

        let text = sentence.text;
        let offset = start - sentence.start;
        let before = &text[..offset];
        let rest = &text[end - sentence.start..];
        let following = rest
            .starts_with(char::is_whitespace)
            .then(|| rest.split_whitespace().next())
            .flatten()
            .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()));
        let form = match pronoun.text {
            "he" | "she" => 0.0,
            "him" => 1.0,
            "his" | "hers" => 2.0,
            "her" if following.is_some_and(|w| !w.is_empty() && !lists(AFTER_OBJECT, w)) => 2.0,
            "her" => 1.0,
            _ => 3.0,
        };
        let speaks = following.is_some_and(|w| lists(self.setting.pack.speech_verbs, w));
        let depth = before.split_whitespace().count();
        let placed = word_class(before.split_whitespace().next_back());
        let earlier = |feminine: bool| {
            self.pronouns[..p]
                .iter()
                .rev()
                .take_while(move |other| start - other.at[0] <= REACH / 2)
                .filter(move |other| other.feminine == feminine)
        };
        let last_like = self.pronouns[..p]
            .iter()
            .rev()
            .take(200)
            .find(|other| other.feminine == pronoun.feminine);
        let like_in_sentence = earlier(pronoun.feminine)
            .take_while(|other| other.sentence == pronoun.sentence)
            .count();
        let like_in_paragraph = earlier(pronoun.feminine)
            .take_while(|other| self.paragraphs[other.sentence] == paragraph)
            .count();
        let rule = self.setting.mentions[pronoun.sentence]
            .iter()
            .find(|m| m.pronoun && m.start == offset)
            .map(|m| {
                let id = m.normalized.as_str();
                self.setting.joins.get(id).map_or(id, String::as_str)
            });
        let role = |line: Option<usize>, who: usize| match line {
            None => [0.0, 0.0],
            Some(line) => {
                let [speaker, listener] = self.speakers[line];
                let sure = lines[line].confidence.unwrap_or(0.5);
                [
                    match speaker {
                        Some(speaker) if speaker == who => sure,
                        Some(_) => -sure,
                        None => 0.0,
                    },
                    flag(listener == Some(who)),
                ]
            }
        };
        let total = self.occurrences.len().max(1);
        let latest = found.first().and_then(|seen| seen.last);

        let possible = found
            .iter()
            .enumerate()
            .map(|(rank, seen)| {
                let person = &self.people[seen.who];
                let [agreement_here, shown, named] = agreement[rank];
                let nearer = &found[..rank.min(recent)];
                let mut e = [0.0f32; EVIDENCE];
                if let Some(last) = seen.last.map(|o| &self.occurrences[o]) {
                    let same = last.sentence == pronoun.sentence;
                    e[..14].copy_from_slice(&[
                        log(start - last.end),
                        capped(pronoun.sentence - last.sentence, 10),
                        capped(paragraph - self.paragraphs[last.sentence], 10),
                        rank as f32,
                        agreement[..rank].iter().filter(|a| a[0] >= 0.0).count() as f32,
                        agreement[..rank].iter().filter(|a| a[0] > 0.0).count() as f32,
                        flag(last.nominal),
                        capped(last.depth, 10),
                        flag(last.quoted),
                        flag(last.possessive),
                        flag(same),
                        if same {
                            capped(
                                text[last.end - sentence.start..offset]
                                    .split_whitespace()
                                    .count(),
                                20,
                            )
                        } else {
                            30.0
                        },
                        capped(
                            earlier(pronoun.feminine)
                                .take_while(|o| o.at[0] > last.end)
                                .count(),
                            20,
                        ),
                        capped(
                            earlier(!pronoun.feminine)
                                .take_while(|o| o.at[0] > last.end)
                                .count(),
                            20,
                        ),
                    ]);
                    e[59] = last.next;
                    let [breaks, clauses] = if same {
                        clauses_between(&text[last.end - sentence.start..offset])
                    } else {
                        [4.0, 4.0]
                    };
                    // “Iris told her” is not about Iris, though “Iris took it with her” is.
                    let shares_clause = same
                        && form == 1.0
                        && breaks + clauses == 0.0
                        && !last.possessive
                        && seen.last == latest
                        && placed != 2.0
                        && (1..=4).contains(
                            &text[last.end - sentence.start..offset]
                                .split_whitespace()
                                .count(),
                        );
                    e[60..63].copy_from_slice(&[breaks, clauses, flag(shares_clause)]);
                } else {
                    e[..14].copy_from_slice(&[
                        20.0, 11.0, 11.0, 12.0, 12.0, 12.0, -1.0, -1.0, -1.0, -1.0, 0.0, 40.0,
                        -1.0, -1.0,
                    ]);
                    e[59] = -1.0;
                    e[60..63].copy_from_slice(&[5.0, 5.0, 0.0]);
                }
                let [speaking, hearing] = role(inside, seen.who);
                let [tagged, tagged_to] = role(tag, seen.who);
                let [before_here_by, before_here_to] = role(before_here, seen.who);
                let [next_here_by, next_here_to] = role(next_here, seen.who);
                let [before_by, before_to] = role(before_line, seen.who);
                let [next_by, next_to] = role(next_line, seen.who);
                e[14..59].copy_from_slice(&[
                    agreement_here,
                    seen.in_sentence as f32,
                    seen.in_paragraph as f32,
                    seen.near as f32,
                    seen.wide as f32,
                    log(person.mentions),
                    person.mentions as f32 / total as f32,
                    flag(first_in_paragraph == Some(seen.who)),
                    seen.after.map_or(-1.0, log),
                    speaking,
                    hearing,
                    tagged,
                    tagged_to,
                    before_here_by,
                    before_here_to,
                    next_here_by,
                    next_here_to,
                    before_by,
                    before_to,
                    next_by,
                    next_to,
                    form,
                    flag(pronoun.feminine),
                    flag(inside.is_some()),
                    placed,
                    capped(depth, 20),
                    flag(tag.is_some()),
                    flag(before_here.is_some()),
                    flag(next_here.is_some()),
                    found.len() as f32,
                    agreement.iter().filter(|a| a[0] >= 0.0).count() as f32,
                    agreement.iter().filter(|a| a[0] > 0.0).count() as f32,
                    last_like.map_or(20.0, |other| log(start - other.at[0])),
                    capped(like_in_sentence, 10),
                    capped(like_in_paragraph, 10),
                    flag(Some(seen.who) == narrator),
                    shown,
                    named,
                    flag(person.described),
                    nearer
                        .iter()
                        .filter(|other| self.people[other.who].described)
                        .count() as f32,
                    match rule {
                        Some(rule) if rule == person.name && !person.described => 1.0,
                        Some(_) => -1.0,
                        None => 0.0,
                    },
                    flag(sentence_first == Some(seen.who)),
                    flag(previous_first == Some(seen.who)),
                    flag(speaks),
                    flag(sentence.paragraph_start),
                ]);
                Possible {
                    who: person.name.clone(),
                    described: person.described,
                    last: seen
                        .last
                        .map(|o| [self.occurrences[o].start, self.occurrences[o].end]),
                    evidence: e,
                    chance: 0.0,
                }
            })
            .collect();
        Referent {
            sentence: pronoun.sentence,
            at: pronoun.at,
            text: pronoun.text,
            quoted: inside.is_some(),
            possible,
        }
    }
}
