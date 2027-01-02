mod cast;
mod forms;
mod groups;
mod links;
mod literals;
use super::{
    entities::{coreference::Document, identities, kinds::classify},
    read_scoped, Context, DocumentScope, Extra, QuoteMerging, Resolution, ResolutionTrace,
    WordTable,
};
use crate::{DocumentAnalysis, Options, Result};
pub use cast::{CastMention, CastReader, CastReading};
pub use forms::identity_tokens;
pub use groups::{group_mentions, MentionGroup};
pub use links::{LinkBasis, PronounObservation, PronounShape};
use std::collections::BTreeSet;

pub use super::entities::kinds::Kind as CandidateKind;

/// One proposed identity. Score and antecedent are absent for unweighted alias matches.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct IdentityCandidate {
    pub id: String,
    pub antecedent: Option<[usize; 2]>,
    pub confidence: Option<f32>,
    pub descriptive: bool,
}

/// Original source occurrence, including names outside the character list and unresolved pronouns.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct IdentityObservation {
    pub span: [usize; 2],
    pub kind: CandidateKind,
    pub pronoun: bool,
    pub quoted: bool,
    pub candidates: Vec<IdentityCandidate>,
}

/// An ordinary document read together with the underlying discovery observations.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct IdentityEvidence {
    pub document: DocumentAnalysis,
    pub observations: Vec<IdentityObservation>,
    /// Span-specific supplementary links for continuity and review. An empty ID is an abstention.
    pub pronouns: Vec<PronounObservation>,
    /// The discovery window ended before the source was exhausted.
    pub truncated: bool,
}

/// Read a document and retain the evidence used to review identity decisions.
///
/// # Errors
///
/// Propagates the document reader's errors, including cancellation.
pub fn analyze_with_identities_in(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<IdentityEvidence> {
    let mut observations = Vec::new();
    let document = read_scoped(
        WordTable::new(text),
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
        DocumentScope::Full,
        Some(Extra::Identities(&mut observations)),
    )?;
    fill_from_mentions(&document, &mut observations);
    context.proceed()?;
    let (pronouns, truncated) = links::review(text, opts, &document, &observations, context)?;
    Ok(IdentityEvidence {
        pronouns,
        truncated,
        document,
        observations,
    })
}

pub(super) fn observe(
    out: &mut Vec<IdentityObservation>,
    document: &Document<'_>,
    opts: &Options,
    pack: &super::LanguagePack,
    context: &Context,
) -> Result<()> {
    let members = identities::cast_forms(opts);
    let separate = identities::separations(opts);
    let mut claims = std::collections::BTreeMap::new();
    for sentence in &document.sentences {
        context.proceed()?;
        let absolute = |a, b| [sentence.start + a, sentence.start + b];
        for term in &sentence.named {
            let surface = identities::form(&term.text);
            let owners = claims.entry(surface.clone()).or_insert_with(|| {
                let own = BTreeSet::from([surface]);
                identities::claimants(&own, &members)
                    .into_iter()
                    .filter(|&i| !identities::keeps_apart(&own, &members[i], &separate))
                    .map(|i| opts.cast[i].id.clone())
                    .collect::<Vec<_>>()
            });
            out.push(IdentityObservation {
                span: absolute(term.start, term.end),
                kind: classify(sentence.text, term, &document.register, pack),
                pronoun: false,
                quoted: term.quoted,
                candidates: owners
                    .iter()
                    .map(|id| IdentityCandidate {
                        id: id.clone(),
                        antecedent: None,
                        confidence: None,
                        descriptive: false,
                    })
                    .collect(),
            });
        }
        for term in &sentence.pronouns {
            out.push(IdentityObservation {
                span: absolute(term.start, term.end),
                kind: CandidateKind::Unknown,
                pronoun: true,
                quoted: sentence.quotes.inside(term.start),
                candidates: Vec::new(),
            });
        }
    }
    out.sort_by_key(|item| item.span);
    Ok(())
}

pub(super) fn alternatives(items: &mut [IdentityObservation], trace: &ResolutionTrace) {
    for reference in &trace.referents {
        let start = items.partition_point(|item| item.span < reference.span);
        for item in items[start..]
            .iter_mut()
            .take_while(|item| item.span == reference.span)
            .filter(|item| item.pronoun)
        {
            item.candidates.extend(reference.possible.iter().map(
                |(id, descriptive, antecedent, _, chance)| IdentityCandidate {
                    id: id.clone(),
                    antecedent: *antecedent,
                    confidence: Some(*chance),
                    descriptive: *descriptive,
                },
            ));
        }
    }
}

fn fill_from_mentions(document: &DocumentAnalysis, observations: &mut Vec<IdentityObservation>) {
    let mut pending = Vec::new();
    for mention in &document.mentions {
        let start = observations.partition_point(|item| item.span < mention.span);
        let candidate = IdentityCandidate {
            id: mention.id.clone(),
            antecedent: None,
            confidence: mention.confidence,
            descriptive: mention.kind == crate::MentionKind::Description,
        };
        if let Some(item) = observations
            .get_mut(start)
            .filter(|item| item.span == mention.span)
        {
            if item.candidates.is_empty() {
                item.candidates.push(candidate);
            }
        } else {
            pending.push(IdentityObservation {
                span: mention.span,
                kind: CandidateKind::Person,
                pronoun: mention.kind == crate::MentionKind::Pronoun,
                quoted: document
                    .dialogue
                    .lines
                    .get(
                        document
                            .dialogue
                            .lines
                            .partition_point(|line| line.span[1] <= mention.span[0]),
                    )
                    .is_some_and(|line| {
                        line.spoken_spans
                            .iter()
                            .any(|&[a, b]| a <= mention.span[0] && mention.span[1] <= b)
                    }),
                candidates: vec![candidate],
            });
        }
    }
    if !pending.is_empty() {
        observations.append(&mut pending);
        observations.sort_by_key(|item| item.span);
    }
}
