//! Whether the text puts a relation forward as fact, as someone's statement, or only as a thought.

use super::dialogue::OpenQuotations;
use super::entities::coreference::Sentence;
use super::entities::EntityCandidate;
use super::pack::lists;
use super::relations::RelationCandidate;
use super::{events, Emitted};
use crate::types::{
    DialogueLine, Factuality, Modality, Polarity, Proposition, PropositionKind, PropositionLink,
    PropositionLinkKind, SemanticRole,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Claim {
    pub factuality: Factuality,
    pub modality: Modality,
    pub speaker: Option<String>,
}

impl Default for Claim {
    fn default() -> Self {
        Self {
            factuality: Factuality::Asserted,
            modality: Modality::Actual,
            speaker: None,
        }
    }
}

impl Claim {
    pub fn holds(&self) -> bool {
        matches!(self.factuality, Factuality::Asserted | Factuality::Reported)
            && !matches!(
                self.modality,
                Modality::Possible | Modality::Conditional | Modality::Intended
            )
    }

    fn unreal(modality: Modality) -> Self {
        Self {
            factuality: Factuality::Embedded,
            modality,
            speaker: None,
        }
    }
}

const PERCEIVES: &[&str] = &[
    "saw",
    "see",
    "sees",
    "noticed",
    "notices",
    "observed",
    "found",
    "proved",
    "revealed",
    "showed",
    "understood",
    "recognized",
    "recognised",
    "forgot",
];
const DISPUTES: &[&str] = &["deny", "denies", "denied"];
const LIES: &[&str] = &["lied", "lies", "lie"];

/// Set the claim of each sentence-relative relation from the clause that states it.
pub(super) fn read(
    sentence: &Sentence<'_>,
    entities: &[EntityCandidate],
    relations: &mut [RelationCandidate],
) {
    if relations.is_empty() {
        return;
    }
    let text = sentence.text;
    let mut propositions = Vec::new();
    let mut links = Vec::new();
    events::Reader::new(&[]).extract(
        text,
        0,
        entities,
        &sentence.quotes,
        &mut propositions,
        &mut links,
    );
    let source = cited_source(text, entities);
    for relation in relations {
        relation.claim = claim(text, relation, &propositions, &links);
        if let Some(source) = &source {
            if relation.claim.factuality == Factuality::Asserted {
                relation.claim.factuality = Factuality::Reported;
                relation.claim.speaker.clone_from(source);
            }
        }
        if relation.claim.factuality == Factuality::Asserted
            && sentence.quotes.inside(relation.span[0])
        {
            relation.claim.factuality = Factuality::Reported;
        }
    }
}

/// Whom a sentence cites with “according to”, if it does: a character, or someone unidentified.
fn cited_source(text: &str, entities: &[EntityCandidate]) -> Option<Option<String>> {
    const CITES: &str = "according to ";
    let at = text
        .as_bytes()
        .windows(CITES.len())
        .position(|w| w.eq_ignore_ascii_case(CITES.as_bytes()))?
        + CITES.len();
    Some(
        entities
            .iter()
            .find(|m| m.start == at)
            .map(|m| m.normalized.clone()),
    )
}

fn claim(
    text: &str,
    relation: &RelationCandidate,
    propositions: &[Proposition],
    links: &[PropositionLink],
) -> Claim {
    let [start, end] = relation.span;
    // A relation outside its clause's predicate, as in “thought Ana's sister Nora was late”, is
    // presupposed rather than thought.
    let stated = propositions
        .iter()
        .filter(|p| start <= p.predicate[0] && p.predicate[1] <= end)
        .min_by_key(|p| p.predicate);
    if let Some(stated) = stated {
        return governed(text, stated, propositions, links, 0);
    }
    if !["phrase-", "verb-"]
        .iter()
        .any(|family| relation.rule.starts_with(family))
    {
        return Claim::default();
    }
    // The clause reader can fold “imagined Ana loved Nora” into one predicate.
    propositions
        .iter()
        .find(|p| {
            p.predicate[1] <= start && matches!(text[p.predicate[1]..start].trim(), "" | "that")
        })
        .map_or_else(Claim::default, |governor| {
            under(text, governor, Modality::Actual, propositions, links, 0)
        })
}

const MAX_DEPTH: usize = 8;

fn governed(
    text: &str,
    stated: &Proposition,
    propositions: &[Proposition],
    links: &[PropositionLink],
    depth: usize,
) -> Claim {
    if matches!(
        stated.factuality,
        Factuality::Question | Factuality::Directive
    ) {
        return Claim::default();
    }
    if stated.factuality != Factuality::Embedded {
        return Claim {
            factuality: stated.factuality,
            modality: stated.modality,
            speaker: None,
        };
    }
    let governor = links
        .iter()
        .find(|l| l.kind == PropositionLinkKind::Content && l.to == stated.predicate)
        .and_then(|l| propositions.iter().find(|p| p.predicate == l.from));
    match governor {
        Some(governor) if depth < MAX_DEPTH => under(
            text,
            governor,
            stated.modality,
            propositions,
            links,
            depth + 1,
        ),
        _ => Claim::unreal(stated.modality),
    }
}

/// The claim made by a clause that `governor` takes as its content.
fn under(
    text: &str,
    governor: &Proposition,
    modality: Modality,
    propositions: &[Proposition],
    links: &[PropositionLink],
    depth: usize,
) -> Claim {
    let word = &text[governor.predicate[0]..governor.predicate[1]];
    let is = |list: &[&str]| lists(list, word);
    let outer = governed(text, governor, propositions, links, depth);
    let affirmed = outer.holds() && governor.polarity == Polarity::Asserted;
    match governor.kind {
        // “Did not know that” still presupposes what follows.
        PropositionKind::Knowledge if outer.holds() => Claim { modality, ..outer },
        _ if affirmed && is(PERCEIVES) => Claim { modality, ..outer },
        PropositionKind::Communication if affirmed && !is(DISPUTES) && !is(LIES) => Claim {
            factuality: Factuality::Reported,
            modality,
            speaker: governor
                .arguments
                .iter()
                .find(|a| a.role == SemanticRole::Speaker)
                .and_then(|a| a.entity.clone()),
        },
        _ => Claim::unreal(modality),
    }
}

/// Attribute facts stated inside a quotation to the line's speaker. What the narration calls a lie
/// does not hold.
pub(super) fn attribute(text: &str, facts: &mut [Emitted], lines: &[DialogueLine]) {
    facts.sort_by_key(|fact| fact.candidate.span);
    let mut quotations = OpenQuotations::new(lines);
    for fact in facts {
        let [start, end] = fact.candidate.span;
        let open = quotations.at(start);
        if super::dialogue::is_rule(&fact.candidate.rule) {
            continue;
        }
        let Some((_, line)) = open.iter().rev().find(|(span, _)| span[1] >= end) else {
            continue;
        };
        let lied = line.tag_span.is_some_and(|[start, end]| {
            text[start..end]
                .split(|c: char| !c.is_alphabetic())
                .any(|word| lists(LIES, word))
        });
        if lied {
            fact.claim.factuality = Factuality::Embedded;
        } else if fact.claim.factuality == Factuality::Asserted {
            fact.claim.factuality = Factuality::Reported;
        }
        if fact.claim.speaker.is_none() {
            fact.claim.speaker.clone_from(&line.speaker);
        }
    }
}
