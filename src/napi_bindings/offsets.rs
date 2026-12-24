use crate::types::{AggregateTriple, DocumentAnalysis};
use std::collections::BTreeMap;

pub(super) enum Utf16ToBytes {
    Identity(usize),
    Table(Vec<Option<usize>>),
}

impl Utf16ToBytes {
    pub(super) fn new(text: &str) -> Self {
        if text.is_ascii() {
            return Self::Identity(text.len());
        }
        let mut bytes = Vec::with_capacity(text.len() + 1);
        for (byte, c) in text.char_indices() {
            bytes.push(Some(byte));
            if c.len_utf16() == 2 {
                bytes.push(None);
            }
        }
        bytes.push(Some(text.len()));
        Self::Table(bytes)
    }

    pub(super) fn byte(&self, unit: f64) -> Option<usize> {
        (unit >= 0.0 && unit.fract() == 0.0)
            .then(|| match self {
                Self::Identity(len) => (unit <= *len as f64).then_some(unit as usize),
                Self::Table(bytes) => bytes.get(unit as usize).copied().flatten(),
            })
            .flatten()
    }

    pub(super) fn span(&self, units: &[f64]) -> Option<[usize; 2]> {
        let &[start, end] = units else {
            return None;
        };
        self.byte(start)
            .zip(self.byte(end))
            .map(|(start, end)| [start, end])
    }
}

pub(super) enum Utf16Offsets {
    Identity,
    /// Only character-boundary offsets have usable entries.
    Table(Vec<u32>),
    Sparse(BTreeMap<usize, u32>),
}

impl Utf16Offsets {
    pub(super) fn new(text: &str) -> napi::Result<Self> {
        if u32::try_from(text.len()).is_err() {
            return Err(napi::Error::new(
                napi::Status::InvalidArg,
                "text exceeds 4 GiB",
            ));
        }
        if text.is_ascii() {
            return Ok(Self::Identity);
        }
        let mut table = vec![0u32; text.len() + 1];
        let mut units = 0u32;
        for (byte, c) in text.char_indices() {
            table[byte] = units;
            units += c.len_utf16() as u32;
        }
        table[text.len()] = units;
        Ok(Self::Table(table))
    }

    pub(super) fn span(&self, span: [usize; 2]) -> Vec<u32> {
        self.pair(span).to_vec()
    }

    pub(super) fn pair(&self, span: [usize; 2]) -> [u32; 2] {
        span.map(|offset| match self {
            Self::Identity => offset as u32,
            Self::Table(table) => table[offset],
            Self::Sparse(table) => table[&offset],
        })
    }

    pub(super) fn for_document(self, document: &DocumentAnalysis) -> Self {
        let Self::Table(table) = self else {
            return self;
        };
        // Keep this match exhaustive. Missing an offset would panic during sparse lookup.
        let DocumentAnalysis {
            analysis,
            characters: _,
            mentions,
            timeline,
            events,
            knowledge,
            dialogue,
            locks,
            transfers,
            attributes,
            propositions,
            proposition_links,
            story,
        } = document;
        fn aggregate_spans(a: &AggregateTriple) -> impl Iterator<Item = usize> + '_ {
            a.spans.iter().flatten().copied()
        }
        let offsets = timeline
            .iter()
            .flat_map(|f| {
                let evidence = f
                    .evidence
                    .iter()
                    .flat_map(|e| [e.sentence, e.cue, e.subject.span, e.object.span]);
                evidence.chain([f.candidate.span]).flatten()
            })
            .chain(analysis.candidates.iter().flat_map(|c| c.span))
            .chain(analysis.aggregates.iter().flat_map(aggregate_spans))
            .chain(
                analysis
                    .conflicts
                    .iter()
                    .flat_map(|c| aggregate_spans(&c.left).chain(aggregate_spans(&c.right))),
            )
            .chain(
                events
                    .iter()
                    .flat_map(|e| e.span.into_iter().chain(e.trigger)),
            )
            .chain(mentions.iter().flat_map(|m| m.span))
            .chain(dialogue.lines.iter().flat_map(|line| {
                line.spoken_spans
                    .iter()
                    .copied()
                    .chain([line.span])
                    .chain(line.tag_span)
                    .flatten()
            }))
            .chain(dialogue.responses.iter().flat_map(|response| {
                [response.utterance, response.antecedent, response.cue]
                    .into_iter()
                    .chain(response.replacement)
                    .chain(response.argument.as_ref().map(|a| a.span))
                    .flatten()
            }))
            .chain(
                knowledge
                    .iter()
                    .flat_map(|k| k.span.into_iter().chain(k.content)),
            )
            .chain(
                locks
                    .iter()
                    .flat_map(|l| [l.object_span, l.span, l.trigger].into_iter().flatten()),
            )
            .chain(
                transfers
                    .iter()
                    .flat_map(|t| [t.object_span, t.span, t.trigger].into_iter().flatten()),
            )
            .chain(
                attributes
                    .iter()
                    .flat_map(|a| [a.value_span, a.span].into_iter().flatten()),
            )
            .chain(propositions.iter().flat_map(|p| {
                [p.span, p.predicate]
                    .into_iter()
                    .chain(p.utterance)
                    .chain(p.arguments.iter().map(|a| a.span))
                    .chain(p.qualifiers.iter().map(|q| q.cue))
                    .flatten()
            }))
            .chain(
                proposition_links
                    .iter()
                    .flat_map(|l| [l.from, l.to, l.cue].into_iter().flatten()),
            )
            .chain(story.spans().flatten());
        Self::Sparse(offsets.map(|byte| (byte, table[byte])).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heuristic::analyze_document;
    use crate::napi_bindings::analysis::convert_analysis;
    use crate::types::{Conflict, ConflictKind, Options, Polarity};

    #[test]
    fn utf16_to_bytes_accepts_character_boundaries_only() {
        let offsets = Utf16ToBytes::new("A😀é");
        assert_eq!(offsets.span(&[0.0, 1.0]), Some([0, 1]));
        assert_eq!(offsets.span(&[1.0, 3.0]), Some([1, 5]));
        assert_eq!(offsets.span(&[3.0, 4.0]), Some([5, 7]));
        for span in [&[1.0, 2.0][..], &[4.0, 5.0], &[0.5, 1.0], &[-1.0, 1.0]] {
            assert_eq!(offsets.span(span), None);
        }
        let ascii = Utf16ToBytes::new("abcd");
        assert_eq!(ascii.span(&[1.0, 4.0]), Some([1, 4]));
        assert_eq!(ascii.span(&[1.0, 5.0]), None);
    }

    #[test]
    fn sparse_offsets_cover_analysis_spans_absent_from_timeline() {
        let text = "Café: Anna is Ben's sister.";
        let mut document = analyze_document(text, &Options::default()).unwrap();
        let span = [1, 5];
        let aggregate = AggregateTriple {
            subject: "anna".into(),
            relation: "sibling_of".into(),
            object: "ben".into(),
            polarity: Polarity::Asserted,
            confidence: 1.0,
            spans: vec![span],
            rules: Vec::new(),
            reported: false,
        };
        document.analysis.conflicts.push(Conflict {
            kind: ConflictKind::Denial,
            left: aggregate.clone(),
            right: aggregate.clone(),
        });
        document.analysis.aggregates.push(aggregate);
        document.timeline.clear();
        let offsets = Utf16Offsets::new(text).unwrap().for_document(&document);
        assert!(matches!(offsets, Utf16Offsets::Sparse(_)));
        assert_eq!(offsets.span(span), [1, 4]);
        let analysis = convert_analysis(document.analysis, &offsets);
        assert_eq!(analysis.aggregates.last().unwrap().spans, [[1, 4]]);
    }
}
