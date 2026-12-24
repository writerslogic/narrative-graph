use std::collections::HashMap;

use super::page::{is_abbreviation, word_start, words, Span};
use crate::heuristic::dialogue::quotes::is_quote_mark;
use crate::{AddressTerm, DialogueLine, DocumentAnalysis, SpeechAct, TurnEvidence};

/// Tag verbs that say what the utterance does.
const ACT_VERBS: &[(&str, SpeechAct)] = &[
    ("asked", SpeechAct::Question),
    ("asks", SpeechAct::Question),
    ("inquired", SpeechAct::Question),
    ("enquired", SpeechAct::Question),
    ("questioned", SpeechAct::Question),
    ("begged", SpeechAct::Request),
    ("pleaded", SpeechAct::Request),
    ("implored", SpeechAct::Request),
    ("entreated", SpeechAct::Request),
    ("ordered", SpeechAct::Order),
    ("commanded", SpeechAct::Order),
    ("offered", SpeechAct::Offer),
    ("promised", SpeechAct::Promise),
    ("vowed", SpeechAct::Promise),
    ("threatened", SpeechAct::Threat),
    ("refused", SpeechAct::Refusal),
    ("agreed", SpeechAct::Agreement),
    ("assented", SpeechAct::Agreement),
    ("denied", SpeechAct::Denial),
    ("accused", SpeechAct::Accusation),
    ("apologized", SpeechAct::Apology),
    ("apologised", SpeechAct::Apology),
];

/// Openings and whole phrases that perform the act they name.
const ACT_PHRASES: &[(&str, SpeechAct)] = &[
    ("thank you", SpeechAct::Thanks),
    ("thanks", SpeechAct::Thanks),
    ("many thanks", SpeechAct::Thanks),
    ("i thank you", SpeechAct::Thanks),
    ("i beg your pardon", SpeechAct::Apology),
    ("i apologize", SpeechAct::Apology),
    ("i apologise", SpeechAct::Apology),
    ("i'm sorry", SpeechAct::Apology),
    ("i am sorry", SpeechAct::Apology),
    ("forgive me", SpeechAct::Apology),
    ("good morning", SpeechAct::Greeting),
    ("good evening", SpeechAct::Greeting),
    ("good afternoon", SpeechAct::Greeting),
    ("good day", SpeechAct::Greeting),
    ("how do you do", SpeechAct::Greeting),
    ("hello", SpeechAct::Greeting),
    ("good-bye", SpeechAct::Farewell),
    ("goodbye", SpeechAct::Farewell),
    ("good-by", SpeechAct::Farewell),
    ("good night", SpeechAct::Farewell),
    ("farewell", SpeechAct::Farewell),
    ("i promise", SpeechAct::Promise),
    ("i swear", SpeechAct::Promise),
    ("i give you my word", SpeechAct::Promise),
    ("please", SpeechAct::Request),
    ("i refuse", SpeechAct::Refusal),
    ("i won't", SpeechAct::Refusal),
    ("i will not", SpeechAct::Refusal),
];

/// Tag verbs that say how the utterance sounds.
const MANNER_VERBS: &[&str] = &[
    "whispered",
    "shouted",
    "yelled",
    "screamed",
    "shrieked",
    "murmured",
    "muttered",
    "mumbled",
    "growled",
    "snarled",
    "hissed",
    "roared",
    "bellowed",
    "sobbed",
    "sighed",
    "groaned",
    "moaned",
    "gasped",
    "laughed",
    "chuckled",
    "giggled",
    "stammered",
    "stuttered",
    "faltered",
    "snapped",
    "drawled",
    "grumbled",
    "wailed",
    "whined",
    "sneered",
    "panted",
    "croaked",
    "barked",
];

/// Words of address that name nobody in particular.
const TERMS: &[&str] = &[
    "sir",
    "madam",
    "ma'am",
    "madame",
    "monsieur",
    "mademoiselle",
    "miss",
    "my dear",
    "my dear sir",
    "my dear madam",
    "my dear fellow",
    "my dear boy",
    "my dear child",
    "my dear girl",
    "my love",
    "my darling",
    "my boy",
    "my child",
    "my friend",
    "my lord",
    "my lady",
    "my son",
    "my girl",
    "my good man",
    "your majesty",
    "your honor",
    "your honour",
    "your grace",
    "dear",
    "dearest",
    "darling",
    "sweetheart",
    "old man",
    "old fellow",
    "old chap",
    "old boy",
    "young man",
    "young lady",
    "gentlemen",
    "ladies",
    "boys",
    "girls",
    "mother",
    "father",
    "mamma",
    "mama",
    "papa",
    "mom",
    "mum",
    "dad",
    "daddy",
    "aunt",
    "uncle",
    "doctor",
    "captain",
    "colonel",
    "professor",
    "officer",
];

/// Exclamations that look like names.
const OATHS: &[&str] = &[
    "great scott",
    "good lord",
    "good god",
    "my god",
    "lord",
    "god",
    "heavens",
    "good heavens",
    "christ",
    "jesus",
    "by george",
    "by jove",
    "jove",
];

pub(super) fn read(text: &str, document: &DocumentAnalysis) -> Vec<TurnEvidence> {
    let mut names: HashMap<String, Option<&str>> = HashMap::new();
    for person in &document.characters {
        for alias in &person.aliases {
            // An alias two people share names neither of them.
            names
                .entry(plain(alias))
                .and_modify(|id| {
                    if *id != Some(person.id.as_str()) {
                        *id = None;
                    }
                })
                .or_insert(Some(&person.id));
        }
    }
    document
        .dialogue
        .lines
        .iter()
        .filter_map(|line| turn(text, line, &names))
        .collect()
}

fn turn(
    text: &str,
    line: &DialogueLine,
    names: &HashMap<String, Option<&str>>,
) -> Option<TurnEvidence> {
    let (act, act_cue) = act(text, line).unzip();
    let turn = TurnEvidence {
        utterance: line.span,
        act,
        act_cue,
        manner: line.tag_span.map_or_else(Vec::new, |tag| manner(text, tag)),
        addressed: line
            .spoken_spans
            .iter()
            .flat_map(|&piece| addressed(text, piece, line, names))
            .collect(),
    };
    (turn.act.is_some() || !turn.manner.is_empty() || !turn.addressed.is_empty()).then_some(turn)
}

/// The tag's verb outranks the words spoken, and those outrank a closing question mark.
fn act(text: &str, line: &DialogueLine) -> Option<(SpeechAct, Span)> {
    if let Some(tag) = line.tag_span {
        for span in words(text, tag) {
            let word = text[span[0]..span[1]].to_ascii_lowercase();
            if let Some(&(_, act)) = ACT_VERBS.iter().find(|(verb, _)| *verb == word) {
                return Some((act, span));
            }
        }
    }
    let first = trimmed(text, *line.spoken_spans.first()?);
    let opening = plain(&text[first[0]..first[1]]);
    let spoken = ACT_PHRASES.iter().find(|(phrase, _)| {
        opening
            .strip_prefix(phrase)
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '\''))
    });
    if let Some(&(phrase, act)) = spoken {
        let count = phrase.split(' ').count();
        let end = words(text, first).nth(count - 1)?[1];
        return Some((act, [first[0], end]));
    }
    let last = trimmed(text, *line.spoken_spans.last()?);
    text[last[0]..last[1]]
        .ends_with('?')
        .then_some((SpeechAct::Question, [last[1] - 1, last[1]]))
}

/// Manner verbs, "-ly" adverbs and "in a ... voice/tone/whisper" inside the tag.
fn manner(text: &str, tag: Span) -> Vec<Span> {
    let tokens: Vec<Span> = words(text, [tag[0], clause_end(text, tag[1])]).collect();
    let word = |i: usize| text[tokens[i][0]..tokens[i][1]].to_ascii_lowercase();
    let mut found = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let here = word(i);
        if here == "in" || here == "with" {
            let voice = (i + 1..tokens.len().min(i + 7)).find(|&j| {
                matches!(
                    word(j).as_str(),
                    "voice" | "tone" | "tones" | "whisper" | "laugh" | "smile" | "sigh" | "sob"
                )
            });
            if let Some(end) = voice {
                found.push([tokens[i][0], tokens[end][1]]);
                i = end + 1;
                continue;
            }
        }
        if MANNER_VERBS.contains(&here.as_str()) || is_manner_adverb(&here) {
            found.push(tokens[i]);
        }
        i += 1;
    }
    found
}

/// The tag names only its subject and verb; the clause runs on to a stop, a quotation mark or the
/// word that opens another clause.
fn clause_end(text: &str, from: usize) -> usize {
    let rest = &text[from..];
    let stop = rest
        .find(|c: char| is_quote_mark(c) || matches!(c, '.' | ';' | ':' | '!' | '?' | '—' | '“'))
        .unwrap_or(rest.len());
    let stop = rest[..stop].find("\n\n").unwrap_or(stop);
    let end = words(text, [from, from + stop])
        .find(|&[a, b]| {
            matches!(
                &text[a..b],
                "and" | "as" | "when" | "while" | "but" | "who" | "that" | "because" | "for"
            )
        })
        .map_or(from + stop, |[a, _]| a);
    end
}

fn is_manner_adverb(word: &str) -> bool {
    word.len() > 4
        && word.ends_with("ly")
        && !matches!(
            word,
            "only"
                | "early"
                | "really"
                | "nearly"
                | "hardly"
                | "scarcely"
                | "merely"
                | "finally"
                | "simply"
                | "family"
                | "lately"
                | "presently"
                | "immediately"
                | "instantly"
                | "suddenly"
                | "shortly"
                | "lonely"
                | "lovely"
                | "elderly"
                | "friendly"
                | "ugly"
                | "certainly"
                | "probably"
                | "possibly"
                | "evidently"
                | "apparently"
                | "partly"
                | "mostly"
                | "recently"
                | "directly"
                | "reply"
                | "homely"
                | "kindly-faced"
        )
}

/// A term of address stands between commas or the ends of the utterance's sentences.
fn addressed(
    text: &str,
    piece: Span,
    line: &DialogueLine,
    names: &HashMap<String, Option<&str>>,
) -> Vec<AddressTerm> {
    let [start, end] = trimmed(text, piece);
    let spoken = &text[start..end];
    let mut found = Vec::new();
    let mut from = 0;
    let mut opened_by_comma = false;
    let marks = spoken
        .char_indices()
        .filter(|&(at, c)| {
            matches!(c, ',' | '!' | '?' | ';' | '—')
                || c == '.' && !is_abbreviation(&spoken[word_start(spoken, 0, at)..at])
        })
        .map(|(at, c)| (at, c, at + c.len_utf8()))
        .chain([(spoken.len(), '.', spoken.len())]);
    for (at, mark, next) in marks {
        let inner = spoken[from..at].trim();
        let oath = OATHS.contains(&plain(inner).as_str());
        // A phrase set off on both sides, by a comma on at least one of them.
        if !inner.is_empty() && !oath && (opened_by_comma || matches!(mark, ',' | '!')) {
            let offset =
                start + from + (spoken[from..at].len() - spoken[from..at].trim_start().len());
            let key = plain(inner);
            let known = names.get(&key).copied();
            let capital = inner.starts_with(char::is_uppercase);
            let named = known
                .flatten()
                .filter(|&id| capital && Some(id) != line.speaker.as_deref());
            if named.is_some() || TERMS.contains(&key.as_str()) {
                found.push(AddressTerm {
                    span: [offset, offset + inner.len()],
                    character: named.map(str::to_owned).or_else(|| line.listener.clone()),
                    named: named.is_some(),
                });
            }
        }
        opened_by_comma = mark == ',';
        from = next;
    }
    found
}

/// Lowercase, with straight apostrophes and single spaces.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(
            word.chars()
                .map(|c| if c == '’' { '\'' } else { c })
                .flat_map(char::to_lowercase),
        );
    }
    out
}

fn trimmed(text: &str, [start, end]: Span) -> Span {
    let edge = |c: char| c.is_whitespace() || is_quote_mark(c) || matches!(c, '‘' | '’' | '\'');
    let left = text[start..end].trim_start_matches(edge);
    let start = end - left.len();
    [start, start + left.trim_end_matches(edge).len()]
}

#[cfg(test)]
mod tests {
    use crate::{analyze_document, Options, SpeechAct};

    #[test]
    fn turns_carry_exact_words_and_the_person_addressed() {
        let text = "Mary Hale and Tom Reed stood in the hall.\n\n\"Where have you been, Tom?\" Mary asked angrily.\n\n\"I beg your pardon, my dear,\" Tom whispered in a low voice.\n\n\"The rain has stopped,\" said Mary.\n";
        let document = analyze_document(text, &Options::default()).unwrap();
        let at = |[a, b]: [usize; 2]| &text[a..b];
        let turns = &document.story.turns;
        assert_eq!(turns.len(), 2, "{turns:?}");
        assert_eq!(turns[0].act, Some(SpeechAct::Question));
        assert_eq!(at(turns[0].act_cue.unwrap()), "asked");
        assert_eq!(at(turns[0].manner[0]), "angrily");
        assert_eq!(at(turns[0].addressed[0].span), "Tom");
        assert!(turns[0].addressed[0].named);
        assert_eq!(turns[1].act, Some(SpeechAct::Apology));
        assert_eq!(
            turns[1].manner.iter().map(|&s| at(s)).collect::<Vec<_>>(),
            ["whispered", "in a low voice"]
        );
        assert_eq!(at(turns[1].addressed[0].span), "my dear");
        assert!(!turns[1].addressed[0].named);
    }
}
