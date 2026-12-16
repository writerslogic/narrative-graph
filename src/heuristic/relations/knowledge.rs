use crate::heuristic::claims::Claim;
use crate::heuristic::dialogue::quotes::is_quote_mark;
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{among, lists, LanguagePack, Slot};
use crate::heuristic::relations::cooccurrence::base;
use crate::heuristic::relations::{
    conditioned_before, kind_of, normalize_relation, opens_possessive, pronoun_fits_phrase,
    trimmed, RelationCandidate, Scope, Source, Stance,
};
use crate::types::{KnowledgeFact, KnowledgeKind};
use std::collections::BTreeMap;

pub(crate) fn tell_verb(word: &str) -> bool {
    among(&["tell", "tells", "told"], word)
}

pub(crate) fn extract(
    text: &str,
    offset: usize,
    mentions: &[EntityCandidate],
    pack: &LanguagePack,
    scope: &Scope<'_>,
    ontology: &BTreeMap<String, String>,
    mut facts: Option<&mut Vec<KnowledgeFact>>,
) -> Vec<RelationCandidate> {
    let mut relations = Vec::new();
    for (i, actor) in mentions.iter().enumerate() {
        let mut phrase = text[actor.end..].trim_start();
        let Some((verb, rest)) = phrase.split_once(char::is_whitespace) else {
            continue;
        };
        let Some(kind) = knowledge_verb(verb) else {
            continue;
        };
        if phrase.len() == text[actor.end..].len()
            || !pronoun_fits_phrase(text, actor, pack, true)
            || opens_possessive(text, actor.end, pack)
            || !Slot::Person.admits(kind_of(text, actor, pack, scope))
            || conditioned_before(text, actor.start, pack)
            || asked(text, actor.start)
            || [
                "everyone",
                "everybody",
                "somebody",
                "nobody",
                "anyone",
                "someone",
            ]
            .contains(&actor.normalized.as_str())
            || (i > 0
                && mentions[i - 1].end <= actor.start
                && text[mentions[i - 1].end..actor.start]
                    .trim()
                    .eq_ignore_ascii_case("and"))
        {
            continue;
        }
        phrase = rest.trim_start();
        let others = &mentions[i + 1..];
        let recipient = if kind == KnowledgeKind::Told {
            let at = text.len() - phrase.len();
            let Some(person) = others.iter().find(|m| {
                m.start == at
                    && m.normalized != actor.normalized
                    && !opens_possessive(text, m.end, pack)
                    && Slot::Person.admits(kind_of(text, m, pack, scope))
            }) else {
                continue;
            };
            phrase = text[person.end..].trim_start();
            Some(person)
        } else {
            None
        };
        let rest = match phrase.split_once(char::is_whitespace) {
            Some((marker, rest)) if among(&["about", "that"], marker) => rest,
            _ if kind == KnowledgeKind::Known
                && others.iter().any(|m| {
                    m.start == text.len() - phrase.len() && opens_complement(&text[m.end..])
                }) =>
            {
                phrase
            }
            _ => continue,
        };
        let rest = rest.trim_start();
        let start = text.len() - rest.len();
        let content = rest
            .split(';')
            .next()
            .unwrap_or("")
            .split(is_quote_mark)
            .next()
            .unwrap_or("")
            .trim_end();
        if content.is_empty() || content.ends_with('?') {
            continue;
        }
        let content = content.trim_end_matches(['.', '!']).trim_end();
        let end = start + content.len();
        if content.is_empty() || !scope.quotes.contains_span(text, actor.start, end) {
            continue;
        }
        let topic = others.iter().find(|m| {
            m.start >= start
                && m.end <= end
                && !(m.pronoun && lists(pack.neuter_pronouns, &m.text))
                && !lists(pack.temporal_names, &m.text)
                && (m.start == start || text[start..m.start].trim().eq_ignore_ascii_case("the"))
        });
        let span = [actor.start, end];
        let mut emit = |object: &EntityCandidate, label: &str, rule: &str| {
            if actor.normalized != object.normalized {
                relations.push(RelationCandidate {
                    subject: actor.normalized.clone(),
                    object: object.normalized.clone(),
                    relation: normalize_relation(label, ontology),
                    rule: rule.to_string(),
                    span,
                    base: base::PHRASE_FACTUAL,
                    gap: object.start - actor.end,
                    stance: Stance::Asserted,
                    single_filler: false,
                    role: None,
                    state: None,
                    ends_state: false,
                    symmetric: false,
                    claim: Claim::default(),
                    source: Some(Source {
                        subject: [actor.start, actor.end],
                        object: [object.start, object.end],
                        cue: trimmed(text, [actor.end, start.min(object.start)]),
                    }),
                });
            }
        };
        if let Some(recipient) = recipient {
            emit(recipient, "speaks_to", "phrase-told-recipient");
        }
        if let Some(topic) = topic {
            let (label, rule) = match kind {
                KnowledgeKind::Learned => ("learned_about", "phrase-learned-about"),
                KnowledgeKind::Known => ("knows_about", "phrase-knows-about"),
                KnowledgeKind::Told => ("told_about", "phrase-told-topic"),
            };
            emit(topic, label, rule);
        }
        if let Some(facts) = facts.as_deref_mut() {
            facts.push(KnowledgeFact {
                kind,
                actor: actor.normalized.clone(),
                recipient: recipient.map(|m| m.normalized.clone()),
                topic: topic.map(|m| m.normalized.clone()),
                span: [offset + actor.start, offset + end],
                content: [offset + start, offset + end],
            });
        }
    }
    relations
}

/// Whether an auxiliary before the actor makes a question: “how can I tell you that …”.
fn asked(text: &str, from: usize) -> bool {
    text[..from]
        .split_whitespace()
        .next_back()
        .is_some_and(|word| {
            among(
                &[
                    "can", "could", "did", "do", "does", "had", "may", "might", "must", "shall",
                    "should", "will", "would",
                ],
                word,
            )
        })
}

/// Whether a clause goes on after its subject: “is lying”, “and Harry are inseparable”.
pub(crate) fn opens_complement(after_topic: &str) -> bool {
    if let Some(clitic) = after_topic.strip_prefix(['\'', '’']) {
        let clitic = clitic.split(|c: char| !c.is_alphabetic()).next();
        return clitic.is_some_and(|c| matches!(c, "ll" | "d" | "re" | "ve" | "m"));
    }
    let clause = after_topic.split([',', '.', ';', ':', '!', '?']).next();
    let mut words = clause.unwrap_or("").split_whitespace();
    let Some(mut word) = words.next() else {
        return false;
    };
    if among(&["and", "or"], word) {
        let Some(other) = words.next().filter(|w| !is_finite(w)) else {
            return false;
        };
        if among(&["i", "he", "she", "it", "we", "you", "they"], other) {
            return false;
        }
        let Some(verb) = words.take(2).find(|w| is_finite(w)) else {
            return false;
        };
        word = verb;
    }
    is_finite(word) || is_past(word)
}

/// Whether a word after a known person can only be what they did: “I know Matthew gave me it”.
fn is_past(word: &str) -> bool {
    const IRREGULAR: &[&str] = &[
        "became", "began", "bought", "brought", "came", "chose", "felt", "found", "gave", "got",
        "heard", "held", "kept", "knew", "left", "lost", "made", "meant", "met", "paid", "ran",
        "said", "sat", "saw", "sent", "spent", "spoke", "stood", "thought", "told", "took", "went",
        "wrote",
    ];
    word.len() > 4 && word.ends_with("ed") || IRREGULAR.contains(&word)
}

fn is_finite(word: &str) -> bool {
    let word = word
        .trim_matches(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
        .to_lowercase();
    let positive = word
        .strip_suffix("n't")
        .or_else(|| word.strip_suffix("n’t"))
        .unwrap_or(&word);
    [
        "is", "are", "was", "were", "had", "has", "have", "will", "wo", "would", "could", "shall",
        "should", "does", "do", "did", "might", "must", "ca", "can",
    ]
    .contains(&positive)
}

fn knowledge_verb(word: &str) -> Option<KnowledgeKind> {
    let matches = |forms: &[&str]| lists(forms, word);
    if tell_verb(word) {
        Some(KnowledgeKind::Told)
    } else if matches(&["learned", "learnt", "learns"]) {
        Some(KnowledgeKind::Learned)
    } else if matches(&["knows", "knew", "know"]) {
        Some(KnowledgeKind::Known)
    } else {
        None
    }
}
