//! Relations that a clause states however its words are arranged: “Marco, who had long admired
//! Elena”, “Elena was at last betrayed, in the end, by Marco”. The verbs are those of the phrase rules.

use super::{normalize_relation, RelationCandidate, Scope, Source, Stance};
use crate::heuristic::claims::Claim;
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{among, is_symmetric, lists, LanguagePack, PhraseRule, Slot};
use crate::types::{
    Factuality, Modality, Polarity, Proposition, PropositionKind, RelationshipState, SemanticRole,
};
use std::collections::BTreeMap;

/// A verb found through its arguments is a little less sure than one standing between two names.
const DISTANT: f32 = 0.04;

/// Words that keep a person after the verb from being its object.
const INDIRECT: &[&str] = &[
    "about", "after", "against", "as", "at", "before", "but", "by", "except", "for", "from", "if",
    "in", "into", "it", "like", "of", "on", "over", "save", "than", "that", "them", "till", "to",
    "until", "upon", "when", "while", "with", "without",
];

fn rule_for(verb: &str, pack: &LanguagePack) -> Option<&'static PhraseRule> {
    pack.phrase_rules.iter().find(|rule| {
        !rule.passive
            && matches!((rule.subject, rule.object), (Slot::Person, Slot::Person))
            && rule.phrases.iter().any(|p| p.eq_ignore_ascii_case(verb))
    })
}

#[allow(clippy::too_many_arguments)]
pub(in crate::heuristic) fn extract(
    text: &str,
    start: usize,
    entities: &[EntityCandidate],
    propositions: &[Proposition],
    pack: &LanguagePack,
    scope: &Scope<'_>,
    ontology: &BTreeMap<String, String>,
    stated: &mut Vec<RelationCandidate>,
) {
    for proposition in propositions {
        if matches!(
            proposition.kind,
            PropositionKind::State | PropositionKind::Communication
        ) {
            continue;
        }
        let [from, to] = proposition.predicate.map(|at| at - start);
        let verb = text[from..to].split_whitespace().next_back().unwrap_or("");
        let Some(rule) = rule_for(verb, pack) else {
            continue;
        };
        // The person must be what the phrase is about: “her uncle Victor”, not “the way you talk of
        // Victor”.
        let person = |roles: &[SemanticRole], whole: bool| {
            proposition
                .arguments
                .iter()
                .filter(|argument| roles.contains(&argument.role))
                .find_map(|argument| {
                    let id = argument.entity.as_ref()?;
                    let [a, b] = argument.span.map(|at| at - start);
                    entities.iter().find(|m| {
                        m.normalized == *id
                            && a <= m.start
                            && m.end <= b
                            && text[a..m.start].split_whitespace().count() <= 3
                            && (!whole || text[m.end..b].chars().all(|c| !c.is_alphanumeric()))
                            && Slot::Person.admits(super::kind_of(text, m, pack, scope))
                    })
                })
        };
        let (Some(subject), Some(object)) = (
            person(&[SemanticRole::Agent], false),
            person(
                &[
                    SemanticRole::Theme,
                    SemanticRole::Patient,
                    SemanticRole::Recipient,
                ],
                true,
            ),
        ) else {
            continue;
        };
        // “Obeyed, and Charles …” has another clause after the comma, and “Harry, he trusted Elena”
        // has another subject before the verb.
        let parted = |a: usize, b: usize| a < b && text[a..b].contains([',', ';', ':', '\u{2014}']);
        let resumed = subject.end < from
            && text[subject.end..from]
                .split(|c: char| !c.is_alphabetic())
                .any(|word| among(&["i", "he", "she", "we", "they", "you"], word));
        let more = to <= object.start && super::takes_more(verb, &text[object.end..], pack);
        // “Feared for William”, “dreaded all women except Nora”, “saved it for you”.
        let indirect = to <= object.start
            && text[to..object.start]
                .split(|c: char| !c.is_alphabetic())
                .any(|word| lists(INDIRECT, word));
        // “My esteemed Mr. Hale” esteems nobody, and “Lord love you” is only a wish.
        let before = text[..from].split_whitespace().next_back().unwrap_or("");
        let described = lists(pack.determiners, before)
            || lists(pack.possessive_pronouns, before)
            || among(&["your", "their"], before);
        let wished = from > subject.end
            && text[subject.end..from].trim().is_empty()
            && super::lacks_subject(verb, rule, text, subject);
        // “Nora said that Elena loved Victor” is not about Nora's love.
        let another = entities.iter().any(|m| {
            !m.pronoun
                && m.start >= subject.end
                && m.end <= from
                && !text[subject.end..m.start]
                    .trim()
                    .eq_ignore_ascii_case("and")
        });
        if described
            || another
            || wished
            || parted(to, object.start)
            || resumed
            || more
            || indirect
            || super::disbelieved_before(text, subject.start, pack)
        {
            continue;
        }
        let relation = normalize_relation(rule.relation, ontology);
        let symmetric = is_symmetric(rule.relation);
        let known = |r: &RelationCandidate| {
            r.relation == relation
                && (r.subject == subject.normalized && r.object == object.normalized
                    || symmetric
                        && r.subject == object.normalized
                        && r.object == subject.normalized)
        };
        if subject.normalized == object.normalized || stated.iter().any(known) {
            continue;
        }
        let span = [
            subject.start.min(object.start).min(from),
            subject.end.max(object.end).max(to),
        ];
        if !scope.quotes.contains_span(text, span[0], span[1]) {
            continue;
        }
        let stance = match (
            proposition.polarity,
            proposition.modality,
            proposition.factuality,
        ) {
            (Polarity::Denied, ..) => Stance::Denied,
            (_, Modality::Actual, Factuality::Asserted | Factuality::Reported) => Stance::Asserted,
            _ => Stance::Suspended,
        };
        stated.push(RelationCandidate {
            subject: subject.normalized.clone(),
            object: object.normalized.clone(),
            rule: rule.rule.replacen("phrase", "clause", 1),
            span,
            base: rule.base - DISTANT,
            gap: 0,
            stance,
            single_filler: pack.single_filler_relations.contains(&rule.relation),
            role: None,
            state: RelationshipState::from_relation(rule.relation),
            ends_state: false,
            symmetric,
            claim: Claim::default(),
            source: Some(Source {
                subject: [subject.start, subject.end],
                object: [object.start, object.end],
                cue: [from, to],
            }),
            relation,
        });
    }
}
