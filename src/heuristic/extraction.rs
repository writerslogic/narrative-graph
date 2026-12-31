use super::{analyze_document_with_scope, Context, DocumentScope, QuoteMerging, Resolution};
use crate::{AggregateTriple, KnowledgeFact, Options, Result, TripleCandidate};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Borrowed attribution for a turn, including guesses and abstentions.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SupportedTurn<'a> {
    /// The raw candidates, confidence, source pieces, supplied attribution and reporting tag.
    pub line: &'a crate::DialogueLine,
    /// Uniquely matched speech, writing or thought evidence.
    pub voice: Option<&'a crate::VoiceEvidence>,
    /// Position in the source document's voice list, including nonverbal frames.
    pub voice_index: Option<usize>,
    /// Several equal frames support different interpretations of this line.
    pub disputed_voice: bool,
    /// An independently supported live speaker.
    pub speaker: Option<&'a str>,
    /// Independently supported live listeners, including a joint audience.
    pub addressees: &'a [String],
}

/// A supported speaker and live addressee with their source turn.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct SupportedAddress {
    pub speaker: String,
    pub addressee: String,
    pub span: [usize; 2],
}

/// Relations and accompanying evidence in half-open UTF-8 byte offsets.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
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
    Ok(project(Cow::Owned(document)))
}

fn project(document: Cow<'_, crate::DocumentAnalysis>) -> Extraction {
    let addresses = document.supported_addresses();
    let cross_voice_spans = document.cross_voice_spans();
    let (aggregates, endings, knowledge) = match document {
        Cow::Owned(compact) => (
            compact.analysis.aggregates,
            compact
                .timeline
                .into_iter()
                .map(|fact| fact.candidate)
                .collect(),
            compact.knowledge,
        ),
        Cow::Borrowed(full) => (
            full.analysis.aggregates.clone(),
            full.timeline
                .iter()
                .filter(|fact| fact.is_state_ending())
                .map(|fact| fact.candidate.clone())
                .collect(),
            full.knowledge.clone(),
        ),
    };
    Extraction {
        aggregates,
        endings,
        knowledge,
        addresses,
        cross_voice_spans,
    }
}

pub(super) fn state_ending(ends_state: bool, polarity: crate::Polarity) -> bool {
    ends_state && polarity == crate::Polarity::Denied
}

impl crate::FactOccurrence {
    /// True for an explicit end to a previous state.
    pub fn is_state_ending(&self) -> bool {
        state_ending(self.ends_state, self.polarity)
    }
}

impl crate::DocumentAnalysis {
    /// Project compact evidence without reading the source again.
    pub fn evidence(&self) -> Extraction {
        project(Cow::Borrowed(self))
    }

    /// Observe both roles independently, in source order, including unresolved turns.
    pub fn supported_turns(&self) -> impl Iterator<Item = SupportedTurn<'_>> {
        let voices = &self.story.voices;
        self.dialogue.lines.iter().map(move |line| {
            let exact = frames_at(voices, line.span);
            let matching = match line.spoken_spans.as_slice() {
                [piece] if exact.is_empty() => {
                    let end = voices.partition_point(|v| v.span[0] <= piece[0]);
                    let start = voices[..end].partition_point(|v| {
                        v.span[0] < piece[0].saturating_sub(char::MAX.len_utf8())
                    });
                    &voices[start..end]
                }
                _ => exact,
            };
            let mut frames = matching.iter().filter(|v| {
                v.span == line.span
                    || line.spoken_spans.first().is_some_and(|piece| {
                        v.content
                            .iter()
                            .any(|span| span[0] <= piece[0] && span[1] >= piece[1])
                    })
            });
            let first = frames.next();
            let disputed_voice = frames.next().is_some();
            let voice = first.filter(|_| !disputed_voice);
            let live = !disputed_voice
                && voice.map_or(true, |frame| {
                    matches!(
                        frame.mode,
                        crate::VoiceMode::DirectSpeech | crate::VoiceMode::ReadAloud
                    )
                });
            let speaker = if live {
                live_speaker(voice, line)
            } else {
                None
            };
            let addressees = if live {
                live_addressees(voice, line)
            } else {
                &[]
            };
            SupportedTurn {
                line,
                voice,
                disputed_voice,
                voice_index: voice.map(|frame| voices.partition_point(|v| v.span < frame.span)),
                speaker,
                addressees,
            }
        })
    }

    /// Live pairs with enough attribution evidence to support a claim.
    /// Joint addressees share a turn span. Thoughts, writing, guesses and self-address are excluded.
    pub fn supported_addresses(&self) -> Vec<SupportedAddress> {
        let mut addresses = Vec::new();
        for turn in self.supported_turns() {
            let Some(speaker) = turn.speaker else {
                continue;
            };
            for addressee in turn.addressees {
                if speaker != addressee {
                    addresses.push(SupportedAddress {
                        speaker: speaker.to_owned(),
                        addressee: addressee.clone(),
                        span: turn.line.span,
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

fn frames_at(voices: &[crate::VoiceEvidence], span: [usize; 2]) -> &[crate::VoiceEvidence] {
    let start = voices.partition_point(|voice| voice.span < span);
    let end = voices.partition_point(|voice| voice.span <= span);
    &voices[start..end]
}

fn live_speaker<'a>(
    voice: Option<&'a crate::VoiceEvidence>,
    line: &'a crate::DialogueLine,
) -> Option<&'a str> {
    use crate::{VoiceResolution, VoiceRoleKind};
    let frame = voice.and_then(|v| {
        v.roles
            .iter()
            .find(|role| role.kind == VoiceRoleKind::Animator)
    });
    let explicit = match frame.map(|role| &role.resolution) {
        Some(VoiceResolution::Known { characters }) => match characters.as_slice() {
            [id] => Some(id.as_str()),
            _ => return None,
        },
        Some(
            VoiceResolution::Ambiguous { .. }
            | VoiceResolution::NotApplicable
            | VoiceResolution::Absent,
        ) => return None,
        _ => None,
    };
    if voice.is_some_and(|v| v.mode == crate::VoiceMode::ReadAloud) && !line.supplied {
        return explicit;
    }
    line.speaker.as_deref().filter(|speaker| {
        explicit.map_or(true, |id| id == *speaker)
            && line.confidence.map_or(true, |chance| {
                (crate::WORTH_QUOTING..=1.0).contains(&chance)
            })
    })
}

fn live_addressees<'a>(
    voice: Option<&'a crate::VoiceEvidence>,
    line: &'a crate::DialogueLine,
) -> &'a [String] {
    use crate::{VoiceResolution, VoiceRoleKind};
    let reliable = line.listener_confidence.map_or(true, |chance| {
        (crate::WORTH_QUOTING..=1.0).contains(&chance)
    });
    let Some(voice) = voice else {
        return if reliable {
            line.listener.as_slice()
        } else {
            &[]
        };
    };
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
    if explicit || reliable {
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
        assert_eq!(full.evidence(), read);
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
    fn projection_preserves_corrections_and_selection_without_reader_work() {
        let text = "Éva saw Hugo. “Leave now.” Elena was no longer Marco's friend. Éva was never Hugo's friend.";
        let start = text.find("Leave now.").unwrap();
        let context = Context::default().with_resolved_speakers(vec![crate::ResolvedSpeaker {
            quote: [start, start + "Leave now.".len()],
            speaker: "Éva".into(),
            confidence: 1.0,
        }]);
        for selection in [
            crate::Selection::Standard,
            crate::Selection::HighPrecision,
            crate::Selection::Discovery,
        ] {
            let opts = Options {
                selection,
                ..Options::default()
            };
            let full = crate::analyze_document_in(text, &opts, &context).unwrap();
            let compact = extract_evidence_in(text, &opts, &context).unwrap();
            let before = super::super::READS.with(std::cell::Cell::get);
            assert_eq!(full.evidence(), compact);
            assert_eq!(super::super::READS.with(std::cell::Cell::get), before);
        }
    }

    #[test]
    fn addresses_keep_joint_listeners_and_exclude_nonvocal_lines() {
        let text = "Cathy Earnshaw and Heathcliff entered. Ellen looked up. “Cathy, Heathcliff, look here,” Ellen said.";
        let read = extract_evidence(text, &Options::default()).unwrap();
        let document = analyze_document(text, &Options::default()).unwrap();
        let turn = document.supported_turns().next().unwrap();
        assert_eq!(turn.addressees.len(), 2);
        assert_eq!(turn.speaker, Some("ellen"));
        assert_eq!(document.evidence(), read);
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
