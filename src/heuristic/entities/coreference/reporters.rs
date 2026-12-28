mod repeated;

use super::{
    description_head, description_mention, is_family_role, role_gender, words, Document,
    ReportedSpeaker, Sentence,
};
use crate::heuristic::{
    dialogue,
    entities::EntityCandidate,
    pack::{lists, LanguagePack},
};
use crate::types::{CharacterProfile, FamilyLink};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const NON_PERSON: &[&str] = &[
    "voice", "reply", "answer", "song", "saying", "sound", "sign", "notice", "letter", "note",
    "book", "label", "chorus", "bell", "clock", "paper", "message", "little", "moment", "moments",
    "pause", "silence", "time", "while", "word", "words",
];

/// “With a smile replied” names how, not who.
const ADVERBIAL_PREPOSITIONS: &[&str] = &[
    "after", "at", "before", "by", "for", "from", "in", "on", "through", "under", "upon", "with",
];

/// People named by what they are to somebody else: `said his visitor`.
const COMPANIONS: &[&str] = &[
    "man",
    "maid",
    "friend",
    "companion",
    "visitor",
    "host",
    "hostess",
    "guest",
    "master",
    "mistress",
    "partner",
    "neighbor",
    "neighbour",
    "servant",
    "guide",
    "captor",
    "employer",
    "assistant",
    "teacher",
    "nurse",
    "valet",
    "rival",
    "lover",
    "colleague",
    "comrade",
    "patient",
    "client",
    "secretary",
    "landlady",
    "landlord",
];

const DEGREES: &[&str] = &["almost", "quite", "rather", "somewhat", "very"];

const BARE_STOPWORDS: &[&str] = &[
    "someone",
    "somebody",
    "nobody",
    "everyone",
    "everybody",
    "nothing",
    "something",
    "then",
    "again",
    "there",
    "here",
    "not",
    "so",
    "aloud",
    "back",
    "instead",
    "once",
    "only",
    "out",
    "together",
    "too",
];

const PHRASE_BOUNDARIES: &[&str] = &[
    "and", "or", "of", "in", "on", "at", "to", "who", "with", "was", "had", "he", "she", "about",
    "it", "a", "the", "my",
];

const ACTOR_VERBS: &[&str] = &[
    "knelt",
    "nodded",
    "shrugged",
    "frowned",
    "smiled",
    "laughed",
    "coughed",
    "beckoned",
    "whispered",
    "grinned",
];

/// Words that go on after the speaker is named, where another adjective would not: `said the girl,
/// her lips tense`, `answered the boatmen and chuckled`.
const AFTER_SPEAKER: &[&str] = &[
    "a", "after", "an", "and", "as", "at", "but", "by", "for", "from", "he", "her", "his", "in",
    "not", "now", "of", "on", "she", "still", "the", "then", "to", "under", "when", "which",
    "while", "who", "whom", "whose", "with", "without",
];

/// How many sentences away from speech somebody described may still take part in it.
const REACH: usize = 3;

const DEFINITE: &[&str] = &["the", "this", "that"];

const INDEFINITE: &[&str] = &[
    "a", "an", "another", "one", "both", "several", "some", "two", "three",
];

/// Several people who speak as one: `cried the crowd`.
const GATHERINGS: &[&str] = &[
    "audience", "children", "chorus", "company", "crowd", "folk", "folks", "group", "mob", "party",
    "people", "throng",
];

/// Whether a noun names a person: callings, kin and the nouns whose commonest sense in WordNet is
/// a person, also as the last part of a compound such as `camel-driver`.
fn person_noun(word: &str) -> bool {
    static PEOPLE: OnceLock<BTreeSet<&str>> = OnceLock::new();
    let people = PEOPLE.get_or_init(|| include_str!("reporters/people.txt").lines().collect());
    people.contains(word)
        || word
            .rsplit_once('-')
            .is_some_and(|(_, last)| people.contains(last) || last.ends_with("man"))
}

fn person_nouns(word: &str) -> bool {
    GATHERINGS.contains(&word)
        || word.ends_with("men")
        || word
            .strip_suffix("ies")
            .is_some_and(|stem| person_noun(&format!("{stem}y")))
        || word.strip_suffix('s').is_some_and(person_noun)
        || word.strip_suffix("es").is_some_and(person_noun)
}

struct Nominal {
    profile: CharacterProfile,
    mentions: Vec<(usize, EntityCandidate)>,
    established: bool,
}

impl Document<'_> {
    pub(in crate::heuristic) fn nominal_participants(
        &self,
        mentions: &[Vec<EntityCandidate>],
        pack: &LanguagePack,
        inside_single_quote: impl Fn([usize; 2]) -> bool,
    ) -> Vec<ReportedSpeaker> {
        let mut groups: BTreeMap<String, Option<Nominal>> = BTreeMap::new();
        let lexical_names: BTreeSet<_> = self
            .sentences
            .iter()
            .flat_map(|s| {
                s.named.iter().filter(|m| {
                    !m.quoted && !inside_single_quote([s.start + m.start, s.start + m.end])
                })
            })
            .map(|m| m.normalized.as_str())
            .collect();
        let mut bare_reports: BTreeMap<&str, Vec<(usize, usize, usize)>> = BTreeMap::new();
        for (i, (s, row)) in self.sentences.iter().zip(mentions).enumerate() {
            let around = i.saturating_sub(REACH)..(i + REACH + 1).min(self.sentences.len());
            if self.sentences[around]
                .iter()
                .all(|s| s.quotes.ranges().is_empty())
            {
                continue;
            }
            for (mut a, det) in words(s.text) {
                if s.quotes.inside(a) || inside_single_quote([s.start + a, s.start + a + det.len()])
                {
                    continue;
                }
                let det_end = a + det.len();
                let tail = &s.text[det_end..];
                let possessive = tail
                    .strip_prefix("’s")
                    .or_else(|| tail.strip_prefix("'s"))
                    .filter(|rest| rest.starts_with(char::is_whitespace));
                let my = det.eq_ignore_ascii_case("my");
                let third = det.eq_ignore_ascii_case("her") || det.eq_ignore_ascii_case("his");
                let owner = if my || third {
                    row.iter()
                        .find(|m| {
                            m.pronoun
                                && m.start == a
                                && m.end == det_end
                                && (!my || Some(m.normalized.as_str()) == self.narrator())
                                && (!third
                                    || self.sentences[i.saturating_sub(1)..=i].iter().any(|s| {
                                        s.named.iter().any(|n| {
                                            n.normalized == m.normalized
                                                && !n.quoted
                                                && !inside_single_quote([
                                                    s.start + n.start,
                                                    s.start + n.end,
                                                ])
                                        })
                                    }))
                        })
                        .map(|m| m.normalized.as_str())
                } else if possessive.is_some() && det.starts_with(char::is_uppercase) {
                    let name = row
                        .iter()
                        .find(|m| !m.quoted && !m.pronoun && m.start <= a && m.end == det_end);
                    Some(name.map_or(det, |m| {
                        a = m.start;
                        m.normalized.as_str()
                    }))
                } else {
                    None
                };
                let kin = owner.is_some();
                let among = |list: &[&str]| list.iter().any(|w| det.eq_ignore_ascii_case(w));
                let definite = among(DEFINITE);
                if !kin && !definite && !among(INDEFINITE) {
                    if bare_report(s, row, a, det, pack) {
                        bare_reports.entry(det).or_default().push((i, a, det_end));
                    }
                    continue;
                }
                let head_start = possessive.map_or(det_end, |rest| s.text.len() - rest.len());
                let title = definite
                    .then(|| reported_title(s, a, head_start, pack))
                    .flatten();
                let Some((head, end, grounded)) =
                    title.or_else(|| participant_phrase(s, a, head_start, kin, pack))
                else {
                    continue;
                };
                if owner.is_some_and(|id| self.roles.contains_key(&(id.to_string(), head))) {
                    continue;
                }
                if row.iter().any(|m| {
                    let unresolved = title.is_some()
                        && a <= m.start
                        && m.end <= end
                        && !self.aliases.contains_key(&m.normalized);
                    m.start < end
                        && a < m.end
                        && !unresolved
                        && !(kin && m.start == a && m.end == det_end)
                }) {
                    continue;
                }
                let surface = s.text[a..end]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let id = match owner {
                    Some(_) if my => format!("my {head}"),
                    Some(owner) => format!("{}'s {head}", owner.to_lowercase()),
                    None => format!("the {}", surface[det.len()..].trim().to_lowercase()),
                };
                if self.descriptions.contains_key(&id) {
                    continue;
                }
                let group = groups.entry(id.clone()).or_insert_with(|| {
                    Some(Nominal {
                        profile: CharacterProfile {
                            id,
                            aliases: Vec::new(),
                            gender: role_gender(head),
                            family: owner
                                .filter(|o| {
                                    is_family_role(head)
                                        && (self.narrator() == Some(o)
                                            || self.aliases.contains_key(*o))
                                })
                                .map(|o| FamilyLink {
                                    role: head.to_string(),
                                    relative: o.to_string(),
                                })
                                .into_iter()
                                .collect(),
                        },
                        mentions: Vec::new(),
                        established: false,
                    })
                });
                let Some(participant) = group else { continue };
                // A second indefinite may introduce another bearer of the same role, so it is not
                // taken as a mention of the first.
                if !kin && !participant.mentions.is_empty() && !definite {
                    continue;
                }
                participant.established |= grounded;
                if !kin {
                    let name = surface[det.len()..].trim().to_string();
                    if !participant.profile.aliases.contains(&name) {
                        participant.profile.aliases.push(name);
                    }
                }
                if !participant.profile.aliases.contains(&surface) {
                    participant.profile.aliases.push(surface);
                }
                let mention = description_mention(s, a, end, &participant.profile.id);
                participant.mentions.push((i, mention));
            }
        }
        for (role, reports) in bare_reports {
            if (reports.len() < 2 && !lexical_names.contains(role))
                || self.descriptions.contains_key(&format!("the {role}"))
            {
                continue;
            }
            let id = role.to_string();
            let mentions = reports
                .into_iter()
                .map(|(i, a, b)| (i, description_mention(&self.sentences[i], a, b, role)))
                .collect();
            groups.entry(id.clone()).or_insert_with(|| {
                Some(Nominal {
                    profile: CharacterProfile {
                        id,
                        aliases: vec![role.to_string()],
                        gender: role_gender(role),
                        family: Vec::new(),
                    },
                    mentions,
                    established: true,
                })
            });
        }
        repeated::link(self, mentions, pack, inside_single_quote, &mut groups);
        groups
            .into_values()
            .flatten()
            .filter(|g| g.established)
            .map(|g| ReportedSpeaker {
                profile: g.profile,
                mentions: g.mentions,
            })
            .collect()
    }
}

/// A speaker the narration reports by a capitalized title alone: `asked the Professor`.
fn reported_title<'a>(
    s: &Sentence<'a>,
    start: usize,
    det_end: usize,
    pack: &LanguagePack,
) -> Option<(&'a str, usize, bool)> {
    let mut previous = det_end;
    let mut title = None;
    for (offset, word) in words(&s.text[det_end..]).take(4) {
        let a = det_end + offset;
        let spaced = a > previous && s.text[previous..a].chars().all(char::is_whitespace);
        if !spaced || !word.starts_with(char::is_uppercase) {
            break;
        }
        previous = a + word.len();
        title = Some(word);
    }
    let head = title?;
    dialogue::names_quoted_speaker(s.text, [start, previous], &s.quotes, pack)
        .then_some((head, previous, true))
}

fn participant_phrase<'a>(
    s: &Sentence<'a>,
    start: usize,
    det_end: usize,
    kin: bool,
    pack: &LanguagePack,
) -> Option<(&'a str, usize, bool)> {
    let text = s.text;
    let tail = &text[det_end..];
    let mut before = text[..start].split_whitespace().rev();
    let preceding = before.next().unwrap_or_default();
    let earlier = before.next();
    let addressed = matches!(
        (preceding, earlier),
        ("of", Some("asked"))
            | ("to", Some("spoke" | "speaking" | "called"))
            | ("asked" | "addressed", _)
    );
    let inverted = pack.speech_verbs.contains(&preceding);
    // “He added a warning” has its subject before the verb, so the phrase is what was said.
    let governed = lists(ADVERBIAL_PREPOSITIONS, preceding)
        || inverted
            && earlier.is_some_and(|w| w.ends_with(char::is_alphabetic) && !w.ends_with("ly"));
    let known_end = description_head(text, det_end, pack, false).map(|(_, end)| end);
    let mut previous = det_end;
    for (i, (offset, word)) in words(tail).take(4).enumerate() {
        let a = det_end + offset;
        if a == previous
            || !text[previous..a].chars().all(char::is_whitespace)
            || !word.chars().all(|c| c.is_lowercase() || c == '-')
            || word.ends_with("ly")
            || DEGREES.contains(&word)
            || PHRASE_BOUNDARIES.contains(&word)
            || pack.sentence_openers.contains(&word)
        {
            break;
        }
        let end = a + word.len();
        let rest = text[end..].trim_start();
        let next = rest
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or("");
        let direct = dialogue::names_quoted_speaker(text, [start, end], &s.quotes, pack);
        let acting = ACTOR_VERBS.contains(&next);
        if kin {
            return (i == 0 && (is_family_role(word) || COMPANIONS.contains(&word))).then_some((
                word,
                end,
                direct
                    || acting
                    || pack.speech_verbs.contains(&next)
                    || matches!(next, "looked" | "told" | "handed" | "invited"),
            ));
        }
        let known = known_end == Some(end);
        let role =
            known || word.ends_with("man") || word.ends_with("keeper") || word.ends_with("maid");
        let adverb_report = next.ends_with("ly")
            && dialogue::names_quoted_speaker(
                text,
                [start, text.len() - rest.len() + next.len()],
                &s.quotes,
                pack,
            );
        let titled = matches!(next, "called" | "entitled")
            && !inverted
            && rest[next.len()..]
                .trim_start()
                .starts_with(crate::heuristic::dialogue::quotes::is_speech_mark);
        let person = role || person_noun(word);
        // In “the boy scout” the last noun is the person.
        let compound = i < 3
            && text[end..].starts_with(' ')
            && (person_noun(next) || next.ends_with("man"))
            && !next.ends_with("ing")
            && !next.ends_with("ed");
        if !NON_PERSON.contains(&word)
            && !titled
            && !compound
            && (person || addressed || !governed)
            && !matches!(word, "other" | "same" | "first" | "second" | "last" | "own")
        {
            let follows_comma = rest.strip_prefix(',').map(str::trim_start);
            let clause = follows_comma.map_or(true, |tail| {
                let next = words(tail).next().map_or("", |(_, word)| word);
                tail.starts_with(['“', '"', '‘', '\''])
                    || AFTER_SPEAKER.contains(&next)
                    || next.ends_with("ing")
                    || next.ends_with("ly")
            });
            if person
                || adverb_report
                || acting
                || (direct
                    && (!inverted
                        || (next.is_empty() && clause)
                        || next.ends_with("ly")
                        || person_nouns(word) && AFTER_SPEAKER.contains(&next)))
            {
                let mut close = end;
                if addressed && role && matches!(next, "at" | "in" | "behind" | "by") {
                    if let Some(stop) =
                        rest.find(|c: char| !c.is_alphabetic() && !c.is_whitespace() && c != '-')
                    {
                        let prep = &rest[..stop];
                        let n = prep.split_whitespace().count();
                        if (2..=5).contains(&n)
                            && !prep
                                .split_whitespace()
                                .any(|w| matches!(w, "and" | "who" | "was" | "had"))
                        {
                            close = text.len() - rest.len() + prep.trim_end().len();
                        }
                    }
                }
                return Some((word, close, true));
            }
        }
        previous = end;
    }
    None
}

fn bare_report(
    s: &Sentence<'_>,
    row: &[EntityCandidate],
    start: usize,
    word: &str,
    pack: &LanguagePack,
) -> bool {
    let end = start + word.len();
    s.text[..start]
        .trim_end()
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .is_some_and(|v| pack.speech_verbs.contains(&v))
        && word.chars().all(char::is_lowercase)
        && !pack.speech_verbs.contains(&word)
        && !pack.sentence_openers.contains(&word)
        && !matches!(word, "twice" | "thrice")
        && !pack.determiners.contains(&word)
        && !pack.pronouns.contains(&word)
        && !BARE_STOPWORDS.contains(&word)
        && !word.ends_with("ly")
        && !row
            .iter()
            .any(|m| m.start < end && start < m.end && m.normalized != word)
        && !s.text[end..].trim_start().starts_with(char::is_uppercase)
        && !NON_PERSON.contains(&word)
        && dialogue::names_quoted_speaker(s.text, [start, end], &s.quotes, pack)
}
