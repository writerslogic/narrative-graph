mod claims;
mod turns;
pub use claims::{BindingBasis, ClaimContext, IdentityDecision};
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    DialogueResponse, DocumentAnalysis, NarrativeGraphError, Proposition, PropositionKind,
    PropositionLink, PropositionLinkKind, Result, SemanticRole,
};

/// A revision of one caller-owned passage in the original document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub struct SourcePassage {
    pub id: String,
    pub revision: u64,
    /// Half-open UTF-8 byte range in the source document.
    pub span: [usize; 2],
}

/// A document span with an owner index and passage-local offsets when contained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct EvidenceAnchor {
    pub span: [usize; 2],
    /// Index into the returned `passages` array, if fully contained.
    pub owner: Option<usize>,
    pub local: Option<[usize; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum RelationEvidence {
    Connective,
    ClauseAttachment,
    ComparisonOfCalendarAnchors,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct OwnedProposition<'a> {
    pub proposition: &'a Proposition,
    pub predicate: EvidenceAnchor,
    pub clause: EvidenceAnchor,
    /// Anchors correspond to the proposition's argument order.
    pub arguments: Vec<EvidenceAnchor>,
    pub qualifiers: Vec<EvidenceAnchor>,
    pub utterance: Option<EvidenceAnchor>,
    /// Comparison key for the stated content, independent of occurrence and stance.
    pub content_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct OwnedPropositionLink<'a> {
    pub link: &'a PropositionLink,
    pub from: EvidenceAnchor,
    pub to: EvidenceAnchor,
    pub cue: EvidenceAnchor,
    pub evidence: RelationEvidence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct OwnedDialogueResponse<'a> {
    pub response: &'a DialogueResponse,
    pub utterance: EvidenceAnchor,
    pub antecedent: EvidenceAnchor,
    pub cue: EvidenceAnchor,
    pub argument: Option<EvidenceAnchor>,
    pub replacement: Option<EvidenceAnchor>,
}

/// An earlier, independently asserted state that matches a transition's named prior state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct EarlierStateMatch {
    pub state: EvidenceAnchor,
    pub transition: EvidenceAnchor,
    pub ordering_cue: EvidenceAnchor,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct EvidenceCoverage {
    pub cross_passage_links: usize,
    pub unowned_predicates: usize,
    pub unowned_clauses: usize,
    pub unowned_arguments: usize,
    pub unowned_qualifiers: usize,
    pub unowned_utterances: usize,
    pub unowned_link_anchors: usize,
    pub unowned_response_anchors: usize,
    pub cross_passage_responses: usize,
    pub unresolved_participants: usize,
    pub unattributed_quoted_propositions: usize,
}

/// An occurrence-preserving view over document evidence partitioned into passages.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PropositionEvidence<'a> {
    pub passages: &'a [SourcePassage],
    pub propositions: Vec<OwnedProposition<'a>>,
    pub relations: Vec<OwnedPropositionLink<'a>>,
    pub responses: Vec<OwnedDialogueResponse<'a>>,
    pub coverage: EvidenceCoverage,
    pub earlier_state_matches: Vec<EarlierStateMatch>,
}

impl DocumentAnalysis {
    /// Validate document offsets, confidence values and linked evidence on the supplied UTF-8 text.
    /// A caller restoring a saved read must also match the source revision and extraction settings.
    ///
    /// # Errors
    ///
    /// Rejects malformed spans, links, attributions and out-of-range confidence values.
    pub fn validate_ranges(&self, text: &str) -> Result<()> {
        let check = |span| {
            valid(text, span)
                .then_some(())
                .ok_or(NarrativeGraphError::InvalidEvidenceSpan(span))
        };
        let nested = |outer, inner| {
            check(outer)?;
            if !contains(outer, inner) {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(inner));
            }
            check(inner)
        };
        self.validate_turns(text)?;
        for candidate in self
            .analysis
            .candidates
            .iter()
            .chain(self.timeline.iter().map(|f| &f.candidate))
        {
            check(candidate.span)?;
            confidence(candidate.confidence)?;
        }
        for aggregate in self.analysis.aggregates.iter().chain(
            self.analysis
                .conflicts
                .iter()
                .flat_map(|c| [&c.left, &c.right]),
        ) {
            confidence(aggregate.confidence)?;
            if aggregate.spans.is_empty() {
                return Err(NarrativeGraphError::InvalidReaderEvidence);
            }
            aggregate.spans.iter().copied().try_for_each(check)?;
        }
        for fact in &self.timeline {
            if let Some(value) = fact.calibrated_confidence {
                confidence(value)?;
            }
            if let Some(e) = &fact.evidence {
                nested(e.sentence, e.cue)?;
                for entity in [&e.subject, &e.object] {
                    nested(e.sentence, entity.span)?;
                    if let Some(value) = entity.supplied {
                        confidence(value)?;
                    }
                }
            }
        }
        for event in &self.events {
            nested(event.span, event.trigger)?;
        }
        for fact in &self.knowledge {
            nested(fact.span, fact.content)?;
        }
        for lock in &self.locks {
            check(lock.object_span)?;
            nested(lock.span, lock.trigger)?;
        }
        for transfer in &self.transfers {
            check(transfer.object_span)?;
            nested(transfer.span, transfer.trigger)?;
        }
        for attribute in &self.attributes {
            nested(attribute.span, attribute.value_span)?;
        }
        self.checked_predicates(text)?;
        Ok(())
    }

    fn checked_predicates(&self, text: &str) -> Result<BTreeMap<[usize; 2], &Proposition>> {
        use NarrativeGraphError::InvalidEvidenceSpan;
        let mut predicates = BTreeMap::new();
        for p in &self.propositions {
            for span in [p.span, p.predicate]
                .into_iter()
                .chain(p.utterance)
                .chain(p.arguments.iter().map(|a| a.span))
                .chain(p.qualifiers.iter().map(|q| q.cue))
            {
                if !valid(text, span) {
                    return Err(InvalidEvidenceSpan(span));
                }
            }
            if !contains(p.span, p.predicate) || predicates.insert(p.predicate, p).is_some() {
                return Err(InvalidEvidenceSpan(p.predicate));
            }
        }
        for link in &self.proposition_links {
            if link.from == link.to || !predicates.contains_key(&link.from) {
                return Err(InvalidEvidenceSpan(link.from));
            }
            if !predicates.contains_key(&link.to) {
                return Err(InvalidEvidenceSpan(link.to));
            }
            if !valid(text, link.cue) {
                return Err(InvalidEvidenceSpan(link.cue));
            }
        }
        for response in &self.dialogue.responses {
            let utterance = response.utterance;
            if !valid(text, utterance) {
                return Err(InvalidEvidenceSpan(utterance));
            }
            let line = self
                .dialogue
                .lines
                .binary_search_by_key(&utterance, |l| l.span)
                .map(|i| &self.dialogue.lines[i])
                .map_err(|_| InvalidEvidenceSpan(utterance))?;
            let is_spoken = |span| {
                line.spoken_spans
                    .iter()
                    .any(|piece| contains(utterance, *piece) && contains(*piece, span))
            };
            if !predicates
                .get(&response.antecedent)
                .and_then(|p| p.utterance)
                .is_some_and(|piece| {
                    contains(piece, response.antecedent) && piece[1] <= utterance[0]
                })
            {
                return Err(InvalidEvidenceSpan(response.antecedent));
            }
            for span in
                std::iter::once(response.cue).chain(response.argument.iter().map(|a| a.span))
            {
                if !valid(text, span) || !is_spoken(span) {
                    return Err(InvalidEvidenceSpan(span));
                }
            }
            if let Some(span) = response.replacement {
                if !predicates
                    .get(&span)
                    .and_then(|p| p.utterance)
                    .is_some_and(|piece| {
                        line.spoken_spans.contains(&piece)
                            && contains(piece, span)
                            && contains(utterance, piece)
                    })
                {
                    return Err(InvalidEvidenceSpan(span));
                }
            }
        }
        Ok(predicates)
    }

    /// Locate each proposition and link anchor in ordered, nonoverlapping source passages.
    ///
    /// # Errors
    ///
    /// Returns an error if a source range is invalid or a relation endpoint lacks a proposition.
    pub fn proposition_evidence<'a>(
        &'a self,
        text: &str,
        passages: &'a [SourcePassage],
    ) -> Result<PropositionEvidence<'a>> {
        validate_passages(text, passages)?;
        let predicates = self.checked_predicates(text)?;
        let locate = |span: [usize; 2]| {
            let i = passages.partition_point(|p| p.span[1] <= span[0]);
            let placement = passages.get(i).filter(|p| contains(p.span, span));
            EvidenceAnchor {
                span,
                owner: placement.map(|_| i),
                local: placement.map(|p| span.map(|offset| offset - p.span[0])),
            }
        };
        let mut coverage = EvidenceCoverage::default();
        let mut propositions = Vec::with_capacity(self.propositions.len());
        for proposition in &self.propositions {
            let predicate = locate(proposition.predicate);
            let clause = locate(proposition.span);
            let arguments: Vec<_> = proposition
                .arguments
                .iter()
                .map(|arg| locate(arg.span))
                .collect();
            let utterance = proposition.utterance.map(locate);
            let qualifiers: Vec<_> = proposition
                .qualifiers
                .iter()
                .map(|q| locate(q.cue))
                .collect();
            coverage.unowned_qualifiers += qualifiers.iter().filter(|a| a.owner.is_none()).count();
            coverage.unowned_predicates += usize::from(predicate.owner.is_none());
            coverage.unowned_clauses += usize::from(clause.owner.is_none());
            coverage.unowned_arguments += arguments.iter().filter(|a| a.owner.is_none()).count();
            coverage.unowned_utterances +=
                usize::from(utterance.is_some_and(|a| a.owner.is_none()));
            coverage.unattributed_quoted_propositions +=
                usize::from(utterance.is_some() && proposition.speaker.is_none());
            coverage.unresolved_participants += proposition
                .arguments
                .iter()
                .filter(|arg| {
                    arg.entity.is_none()
                        && matches!(
                            arg.role,
                            SemanticRole::Agent
                                | SemanticRole::Patient
                                | SemanticRole::Recipient
                                | SemanticRole::Experiencer
                                | SemanticRole::Subject
                                | SemanticRole::Speaker
                        )
                })
                .count();
            propositions.push(OwnedProposition {
                proposition,
                predicate,
                clause,
                arguments,
                qualifiers,
                utterance,
                content_key: proposition.canonical_key(text),
            });
        }
        let mut relations = Vec::with_capacity(self.proposition_links.len());
        let ordering: BTreeSet<_> = self
            .proposition_links
            .iter()
            .filter(|l| l.kind == PropositionLinkKind::Before)
            .map(|l| (l.from, l.to))
            .collect();
        let mut earlier_state_matches = Vec::new();
        let mut observed_matches = BTreeSet::new();
        for link in &self.proposition_links {
            let (state, transition) = (predicates[&link.from], predicates[&link.to]);
            let (from, to) = (locate(link.from), locate(link.to));
            let cue = locate(link.cue);
            coverage.cross_passage_links +=
                usize::from(matches!((from.owner, to.owner), (Some(a), Some(b)) if a != b));
            coverage.unowned_link_anchors += [from, to, cue]
                .iter()
                .filter(|anchor| anchor.owner.is_none())
                .count();
            let evidence = if link.kind == PropositionLinkKind::Before
                && crate::heuristic::calendar_relation(text, state, transition).as_ref()
                    == Some(link)
            {
                RelationEvidence::ComparisonOfCalendarAnchors
            } else if matches!(
                link.kind,
                PropositionLinkKind::Content | PropositionLinkKind::Purpose
            ) && link.cue == link.from
            {
                RelationEvidence::ClauseAttachment
            } else {
                RelationEvidence::Connective
            };
            if link.kind == PropositionLinkKind::Before
                && !ordering.contains(&(link.to, link.from))
                && independent_prior(text, state, transition)
                && observed_matches.insert((link.from, link.to))
            {
                earlier_state_matches.push(EarlierStateMatch {
                    state: from,
                    transition: to,
                    ordering_cue: cue,
                });
            }
            relations.push(OwnedPropositionLink {
                link,
                from,
                to,
                cue,
                evidence,
            });
        }
        let mut responses = Vec::with_capacity(self.dialogue.responses.len());
        for response in &self.dialogue.responses {
            let utterance = locate(response.utterance);
            let antecedent = locate(response.antecedent);
            let cue = locate(response.cue);
            let argument = response.argument.as_ref().map(|a| locate(a.span));
            let replacement = response.replacement.map(locate);
            coverage.unowned_response_anchors += [
                Some(utterance),
                Some(antecedent),
                Some(cue),
                argument,
                replacement,
            ]
            .into_iter()
            .flatten()
            .filter(|a| a.owner.is_none())
            .count();
            coverage.cross_passage_responses +=
                usize::from(matches!((antecedent.owner, cue.owner), (Some(a), Some(b)) if a != b));
            responses.push(OwnedDialogueResponse {
                response,
                utterance,
                antecedent,
                cue,
                argument,
                replacement,
            });
        }
        Ok(PropositionEvidence {
            passages,
            propositions,
            relations,
            responses,
            coverage,
            earlier_state_matches,
        })
    }
}

fn contains(outer: [usize; 2], inner: [usize; 2]) -> bool {
    outer[0] <= inner[0] && inner[1] <= outer[1]
}

fn valid(text: &str, [start, end]: [usize; 2]) -> bool {
    start < end && text.get(start..end).is_some()
}

fn confidence(value: f32) -> Result<()> {
    (0.0..=1.0)
        .contains(&value)
        .then_some(())
        .ok_or(NarrativeGraphError::InvalidEvidenceConfidence(value))
}

fn independent_prior(text: &str, state: &Proposition, transition: &Proposition) -> bool {
    if state.kind != PropositionKind::State
        || transition.kind != PropositionKind::StateChange
        || !state.is_positive_narrator_assertion()
        || !transition.is_positive_narrator_assertion()
        || !state
            .arguments
            .iter()
            .any(|a| Some(a.role) == state.holder_role() && a.entity.is_some())
    {
        return false;
    }
    state
        .state_key(text, SemanticRole::State)
        .is_some_and(|key| {
            transition.state_key(text, SemanticRole::Source).as_deref() == Some(&key)
        })
}

pub(crate) fn validate_passages(text: &str, passages: &[SourcePassage]) -> Result<()> {
    let mut end = 0;
    let mut labels = BTreeSet::new();
    for (i, p) in passages.iter().enumerate() {
        if p.span[0] < end
            || !valid(text, p.span)
            || p.id.is_empty()
            || !labels.insert((&p.id, p.revision))
        {
            return Err(NarrativeGraphError::InvalidPassage(i));
        }
        end = p.span[1];
    }
    Ok(())
}
