use super::{analyze_document_with_scope, Context, DocumentScope, QuoteMerging, Resolution};
use crate::{AggregateTriple, KnowledgeFact, Options, Result, TripleCandidate};
use std::collections::BTreeSet;

/// A supported speaker and live addressee with their source turn.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SupportedAddress {
    pub speaker: String,
    pub addressee: String,
    pub span: [usize; 2],
}

/// Relations and accompanying evidence in half-open UTF-8 byte offsets.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Extraction {
    /// Grouped relations, with all source spans including any flagged below.
    pub aggregates: Vec<AggregateTriple>,
    /// Denials that end a previously valid state.
    pub endings: Vec<TripleCandidate>,
    /// Each fact retains its actor, evidence span and proposition or topic span.
    pub knowledge: Vec<KnowledgeFact>,
    /// One entry per supported pair and turn, in source order.
    pub addresses: Vec<SupportedAddress>,
    /// Claim spans that mix narration and speech or different utterances.
    pub cross_voice_spans: BTreeSet<[usize; 2]>,
}

/// Extract relations, state endings, knowledge and supported addresses together.
///
/// # Errors
///
/// Returns reader errors for invalid input, cancellation or oversized documents.
pub fn extract_evidence(text: &str, opts: &Options) -> Result<Extraction> {
    extract_evidence_in(text, opts, &Context::default())
}

/// Extract evidence with the caller's cast, corrections and work limits.
///
/// # Errors
///
/// Returns the same validation and cancellation errors as the document reader.
pub fn extract_evidence_in(text: &str, opts: &Options, context: &Context) -> Result<Extraction> {
    let document = analyze_document_with_scope(
        text,
        opts,
        context,
        None,
        Resolution::default(),
        QuoteMerging::default(),
        false,
        None,
        DocumentScope::Evidence,
    )?;
    context.proceed()?;
    let addresses = document.supported_addresses();
    let cross_voice_spans = document.cross_voice_spans();
    Ok(Extraction {
        aggregates: document.analysis.aggregates,
        endings: document
            .timeline
            .into_iter()
            .map(|fact| fact.candidate)
            .collect(),
        knowledge: document.knowledge,
        addresses,
        cross_voice_spans,
    })
}

impl crate::DocumentAnalysis {
    /// Live pairs with enough attribution evidence to support a claim.
    /// Joint addressees share a turn span. Thoughts, writing, guesses and self-address are excluded.
    pub fn supported_addresses(&self) -> Vec<SupportedAddress> {
        let mut addresses = Vec::new();
        for line in &self.dialogue.lines {
            let Some(speaker) = &line.speaker else {
                continue;
            };
            for addressee in live_addressees(&self.story.voices, line) {
                if speaker != addressee {
                    addresses.push(SupportedAddress {
                        speaker: speaker.clone(),
                        addressee: addressee.clone(),
                        span: line.span,
                    });
                }
            }
        }
        addresses
    }

    /// Evidence ranges with a speech boundary strictly inside the claim.
    /// The spans of conversation edges deliberately include the reporting tag.
    pub fn cross_voice_spans(&self) -> BTreeSet<[usize; 2]> {
        let mut boundaries: Vec<_> = self
            .dialogue
            .spoken_passages()
            .flat_map(|(span, _)| span)
            .collect();
        boundaries.sort_unstable();
        boundaries.dedup();
        self.analysis
            .aggregates
            .iter()
            .filter(|fact| fact.relation != "speaks_to")
            .flat_map(|fact| &fact.spans)
            .chain(self.knowledge.iter().map(|fact| &fact.span))
            .filter(|span| crosses_voice(&boundaries, **span))
            .copied()
            .collect()
    }
}

fn live_addressees<'a>(
    voices: &'a [crate::VoiceEvidence],
    line: &'a crate::DialogueLine,
) -> &'a [String] {
    use crate::{VoiceMode, VoiceResolution, VoiceRoleKind};
    if line
        .confidence
        .is_some_and(|chance| chance < crate::WORTH_QUOTING)
    {
        return &[];
    }
    let first = voices.partition_point(|voice| voice.span < line.span);
    let Some(voice) = voices.get(first).filter(|voice| voice.span == line.span) else {
        return if line.is_surely_attributed() {
            line.listener.as_slice()
        } else {
            &[]
        };
    };
    if voices
        .get(first + 1)
        .is_some_and(|next| next.span == line.span)
        || !matches!(voice.mode, VoiceMode::DirectSpeech | VoiceMode::ReadAloud)
    {
        return &[];
    }
    let mut roles = voice
        .roles
        .iter()
        .filter(|role| role.kind == VoiceRoleKind::LiveAddressee);
    let (Some(role), None) = (roles.next(), roles.next()) else {
        return &[];
    };
    let VoiceResolution::Known { characters } = &role.resolution else {
        return &[];
    };
    let explicit = role.evidence.len() == characters.len()
        && role.evidence.iter().all(|&[a, b]| {
            a < b
                && voice
                    .content
                    .iter()
                    .any(|&[start, end]| start < a && b < end)
        });
    if explicit || line.is_surely_attributed() {
        characters
    } else {
        &[]
    }
}

impl Extraction {
    /// Whether this denial span ends a relationship rather than denying it outright.
    pub fn ends(&self, subject: &str, relation: &str, object: &str, span: [usize; 2]) -> bool {
        self.endings.iter().any(|c| {
            c.span == span && c.subject == subject && c.relation == relation && c.object == object
        })
    }
}

fn crosses_voice(boundaries: &[usize], [start, end]: [usize; 2]) -> bool {
    let first = boundaries.partition_point(|&at| at <= start);
    boundaries.get(first).is_some_and(|&at| at < end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze_document, Polarity};

    #[test]
    fn evidence_matches_document_and_preserves_source_ranges() {
        let text = "Éva learned that Hugo had lied. Mara knew that the letter was forged. Elena was no longer Marco's friend.";
        let opts = Options::default();
        let full = analyze_document(text, &opts).unwrap();
        let read = extract_evidence(text, &opts).unwrap();
        assert_eq!(read.aggregates, full.analysis.aggregates);
        assert_eq!(read.knowledge, full.knowledge);
        assert_eq!(read.addresses, full.supported_addresses());
        assert_eq!(read.cross_voice_spans, full.cross_voice_spans());
        assert!(read.knowledge.iter().any(|fact| {
            let [a, b] = fact.content;
            text[a..b].contains("the letter was forged")
        }));
        assert_eq!(
            read.endings,
            full.timeline
                .into_iter()
                .filter(|f| f.ends_state && f.polarity == Polarity::Denied)
                .map(|f| f.candidate)
                .collect::<Vec<_>>()
        );
        assert!(!read.endings.is_empty());
    }

    #[test]
    fn addresses_keep_joint_listeners_and_exclude_nonvocal_lines() {
        let text = "Cathy Earnshaw and Heathcliff entered. Ellen looked up. “Cathy, Heathcliff, look here,” Ellen said.";
        let read = extract_evidence(text, &Options::default()).unwrap();
        assert_eq!(read.addresses.len(), 2, "{:?}", read.addresses);
        assert!(read
            .addresses
            .iter()
            .all(|pair| pair.speaker == "ellen" && pair.addressee != pair.speaker));
        assert!(
            extract_evidence("Mara thought, “Go, Elena.”", &Options::default())
                .unwrap()
                .addresses
                .is_empty()
        );
    }

    #[test]
    fn a_claim_crossing_from_speech_to_narration_is_flagged_at_its_source() {
        let text = "Éva waited. “Iris is Marco’s sister,” Mara said. “Elena is here.”";
        let mut full = analyze_document(text, &Options::default()).unwrap();
        let spoken = full.dialogue.spoken_passages().next().unwrap().0;
        let fact = full
            .analysis
            .aggregates
            .iter_mut()
            .find(|f| f.relation == "sister_of")
            .unwrap();
        let inside = fact.spans[0];
        let mixed = [inside[0], text.find(" said.").unwrap()];
        assert!(mixed[1] > spoken[1]);
        fact.spans.push(mixed);
        assert_eq!(full.cross_voice_spans(), BTreeSet::from([mixed]));
    }

    #[test]
    fn claims_touching_a_boundary_stay_in_one_voice() {
        let edges = [4, 12, 16, 22];
        for (span, crosses) in [
            ([0, 4], false),
            ([4, 12], false),
            ([5, 11], false),
            ([3, 5], true),
            ([10, 17], true),
            ([12, 16], false),
            ([0, 23], true),
        ] {
            assert_eq!(crosses_voice(&edges, span), crosses);
        }
    }
}
