use super::{contains, valid};
use crate::{
    DocumentAnalysis, NarrativeGraphError, Proposition, PropositionKind, PropositionLink,
    PropositionLinkKind, Result, SemanticRole, VoiceEvidence,
};
use std::borrow::Cow;
use std::collections::BTreeMap;

type Span = [usize; 2];

/// An assignment or rejection of an exact surface form, scoped to this input.
#[derive(Debug, Clone, Copy)]
pub struct IdentityDecision<'a> {
    pub surface: &'a str,
    /// A canonical ID, or none for an explicit rejection.
    pub entity: Option<&'a str>,
}

/// Source of a resolved participant, or the reason for abstaining.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "snake_case")
)]
pub enum BindingBasis {
    Argument,
    Mention,
    Assigned,
    Rejected,
    Disputed,
    Unresolved,
}

/// One source observation, prior to any judgment about the truth of the claim.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ClaimContext<'a> {
    /// Includes the polarity, modality, factuality, temporal cues and participants.
    pub proposition: Cow<'a, Proposition>,
    /// The smallest enclosing voice piece, when uniquely determined.
    pub voice: Option<&'a VoiceEvidence>,
    /// Calendar cue and inclusive YYYYMMDD bounds, without assigning narrative order.
    pub calendar: Option<(Span, [u32; 2])>,
    pub disputed_voice: bool,
    /// Unique reporting or mental predicate, with its source cue.
    pub governor: Option<&'a PropositionLink>,
    /// Unique embedded assertion, with its attachment cue.
    pub content: Option<&'a PropositionLink>,
    pub disputed_scope: bool,
    /// Index in the proposition's arguments, when exactly one state holder occurs.
    pub holder: Option<usize>,
    pub basis: BindingBasis,
}

impl Proposition {
    /// The role affected by a state or a state transition.
    pub fn holder_role(&self) -> Option<SemanticRole> {
        use SemanticRole::{Agent, Patient, Subject};
        if !matches!(
            self.kind,
            PropositionKind::State | PropositionKind::StateChange
        ) {
            return None;
        }
        [Patient, Subject, Agent]
            .into_iter()
            .find(|role| self.arguments.iter().any(|a| a.role == *role))
    }
}

#[derive(Default)]
struct Scope<'a> {
    governor: Option<&'a PropositionLink>,
    content: Option<&'a PropositionLink>,
    disputed: bool,
}

fn attach<'a>(slot: &mut Option<&'a PropositionLink>, link: &'a PropositionLink) -> bool {
    match slot {
        None => {
            *slot = Some(link);
            false
        }
        Some(prior) => **prior != *link,
    }
}

impl DocumentAnalysis {
    /// Frame the document's claims in predicate order using exact UTF-8 source anchors.
    ///
    /// # Errors
    ///
    /// Rejects invalid anchors, missing link endpoints or inconsistent identity decisions.
    pub fn claim_context<'a>(
        &'a self,
        text: &str,
        decisions: &'a [IdentityDecision<'a>],
    ) -> Result<Vec<ClaimContext<'a>>> {
        let checked = self.proposition_evidence(text, &[])?;
        let mut assignments = BTreeMap::new();
        for decision in decisions {
            if decision.surface.is_empty()
                || decision.entity.is_some_and(|id| {
                    id.trim().is_empty() || id.len() > 256 || id.chars().any(char::is_control)
                })
                || assignments
                    .insert(decision.surface, decision.entity)
                    .is_some_and(|old| old != decision.entity)
            {
                return Err(NarrativeGraphError::InvalidReaderEvidence);
            }
        }
        let mut mentions = BTreeMap::new();
        for m in &self.mentions {
            if !valid(text, m.span) {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(m.span));
            }
            let entity = m
                .confidence
                .map_or(true, |p| (crate::WORTH_QUOTING..=1.0).contains(&p))
                .then_some(m.id.as_str());
            mentions
                .entry(m.span)
                .and_modify(|prev| {
                    if *prev != entity {
                        *prev = None;
                    }
                })
                .or_insert(entity);
        }
        let mut scopes = BTreeMap::<Span, Scope<'_>>::new();
        for edge in checked.relations {
            let link = edge.link;
            if link.kind == PropositionLinkKind::Content {
                let parent = scopes.entry(link.from).or_default();
                parent.disputed |= attach(&mut parent.content, link);
                let nested = scopes.entry(link.to).or_default();
                nested.disputed |= attach(&mut nested.governor, link);
            }
        }
        let mut pieces = Vec::new();
        for voice in &self.story.voices {
            for span in voice.spans() {
                if !valid(text, span) {
                    return Err(NarrativeGraphError::InvalidEvidenceSpan(span));
                }
            }
            for &piece in &voice.content {
                if !contains(voice.span, piece) {
                    return Err(NarrativeGraphError::InvalidEvidenceSpan(piece));
                }
                pieces.push((piece, 0, voice));
            }
        }
        pieces.sort_unstable_by_key(|entry| entry.0);
        let mut end = 0;
        for (span, prefix, _) in &mut pieces {
            end = end.max(span[1]);
            *prefix = end;
        }
        let mut claims = Vec::with_capacity(checked.propositions.len());
        for item in checked.propositions {
            let p = item.proposition;
            let [a, b] = p.predicate;
            let mut width = usize::MAX;
            let mut voice = None;
            let mut disputed_voice = false;
            let first = pieces.partition_point(|entry| entry.1 < b);
            for &(span, _, frame) in pieces[first..].iter().take_while(|e| e.0[0] <= a) {
                if span[1] < b {
                    continue;
                }
                let size = if Some(frame.span) == p.utterance {
                    0
                } else {
                    span[1] - span[0]
                };
                if size < width {
                    voice = Some(frame);
                    width = size;
                    disputed_voice = false;
                } else if size == width && voice.is_some_and(|v| !std::ptr::eq(v, frame)) {
                    disputed_voice = true;
                }
            }
            let scope = scopes.remove(&p.predicate).unwrap_or_default();
            let mut bound = Cow::Borrowed(p);
            let mut basis = BindingBasis::Unresolved;
            let holder = p.holder_role().and_then(|role| {
                let mut matches = p
                    .arguments
                    .iter()
                    .enumerate()
                    .filter(|(_, arg)| arg.role == role);
                let (index, arg) = matches.next()?;
                if matches.next().is_some() {
                    return None;
                }
                let original = arg.entity.as_deref();
                let value = match assignments.get(&text[arg.span[0]..arg.span[1]]) {
                    Some(Some(id)) => {
                        basis = BindingBasis::Assigned;
                        Some(*id)
                    }
                    Some(None) => {
                        basis = BindingBasis::Rejected;
                        None
                    }
                    None => match mentions.get(&arg.span) {
                        Some(Some(id)) if original.map_or(true, |old| old == *id) => {
                            basis = BindingBasis::Mention;
                            Some(*id)
                        }
                        Some(_) => {
                            basis = BindingBasis::Disputed;
                            None
                        }
                        None => {
                            if original.is_some() {
                                basis = BindingBasis::Argument;
                            }
                            original
                        }
                    },
                };
                if original != value {
                    bound.to_mut().arguments[index].entity = value.map(str::to_owned);
                }
                Some(index)
            });
            claims.push(ClaimContext {
                calendar: p.calendar_bounds(text),
                proposition: bound,
                voice: if disputed_voice { None } else { voice },
                disputed_voice,
                governor: scope.governor.filter(|_| !scope.disputed),
                content: scope.content.filter(|_| !scope.disputed),
                disputed_scope: scope.disputed,
                holder,
                basis,
            });
        }
        Ok(claims)
    }
}
