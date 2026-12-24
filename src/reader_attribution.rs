use std::collections::{BTreeMap, BTreeSet};

use crate::{DocumentAnalysis, NarrativeGraphError, Result, WORTH_QUOTING};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderIdentity {
    pub id: String,
    pub aliases: Vec<String>,
}

/// A reader's own quotation boundary and proposed speaker. The range is in UTF-8 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderQuote {
    pub span: [usize; 2],
    pub quote: String,
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderEvidence {
    pub identities: Vec<ReaderIdentity>,
    pub quotes: Vec<ReaderQuote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum AttributionSource {
    Graph,
    Reader,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderAttribution {
    pub span: [usize; 2],
    pub speaker: Option<String>,
    pub confidence: Option<f32>,
    pub source: AttributionSource,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct ReaderDialogue {
    pub identities: Vec<ReaderIdentity>,
    pub lines: Vec<ReaderAttribution>,
}

impl DocumentAnalysis {
    /// Use an external reader's quotation boundaries. Keep a confident Graph
    /// speaker when one of its spoken spans overlaps the reader's quote.
    ///
    /// Run both systems over the same source. The reader's quote text is checked
    /// at its exact byte range. The two identity namespaces remain distinct.
    pub fn reconcile_reader_dialogue(
        &self,
        text: &str,
        evidence: &ReaderEvidence,
    ) -> Result<ReaderDialogue> {
        crate::error::check_text_len(text)?;
        if evidence.quotes.len() > text.len() || evidence.identities.len() > text.len() {
            return Err(NarrativeGraphError::InvalidReaderEvidence);
        }
        let name_ok = |value: &str| {
            !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
        };
        let mut reader = BTreeMap::new();
        for person in &evidence.identities {
            if !name_ok(&person.id)
                || person.aliases.len() > 64
                || person.aliases.iter().any(|alias| !name_ok(alias))
                || reader.insert(person.id.as_str(), person).is_some()
            {
                return Err(NarrativeGraphError::InvalidReaderEvidence);
            }
        }
        let mut known = BTreeMap::new();
        for profile in &self.characters {
            known.insert(profile.id.as_str(), profile.aliases.as_slice());
        }
        let mut graph_lines = Vec::new();
        for line in &self.dialogue.lines {
            let (Some(speaker), Some(confidence)) = (&line.speaker, line.confidence) else {
                continue;
            };
            if confidence >= WORTH_QUOTING {
                if let Some(end) = line.spoken_spans.iter().map(|span| span[1]).max() {
                    graph_lines.push((line, speaker, confidence, end));
                }
            }
        }
        graph_lines.sort_by_key(|item| item.0.span);
        let mut max_end = 0;
        for item in &mut graph_lines {
            max_end = max_end.max(item.3);
            item.3 = max_end;
        }

        let mut spans = BTreeSet::new();
        let mut identities = BTreeMap::new();
        let mut lines = Vec::with_capacity(evidence.quotes.len());
        for quote in &evidence.quotes {
            let [start, end] = quote.span;
            if start >= end
                || text.get(start..end) != Some(quote.quote.as_str())
                || !spans.insert(quote.span)
            {
                return Err(NarrativeGraphError::InvalidEvidenceSpan(quote.span));
            }
            let external = quote
                .speaker
                .as_deref()
                .map(|id| {
                    reader
                        .get(id)
                        .copied()
                        .ok_or(NarrativeGraphError::InvalidReaderEvidence)
                })
                .transpose()?;
            let first = graph_lines.partition_point(|item| item.3 <= start);
            let graph = graph_lines[first..]
                .iter()
                .take_while(|item| item.0.span[0] < end)
                .find(|item| {
                    item.0
                        .spoken_spans
                        .iter()
                        .any(|&[a, b]| a < end && start < b)
                });
            let (speaker, confidence, source) = if let Some((_, name, confidence, _)) = graph {
                let id = format!("g:{name}");
                identities.entry(id.clone()).or_insert_with(|| {
                    let mut aliases = known
                        .get(name.as_str())
                        .map_or_else(Vec::new, |a| a.to_vec());
                    if !aliases.contains(name) {
                        aliases.push((*name).clone());
                    }
                    ReaderIdentity {
                        id: id.clone(),
                        aliases,
                    }
                });
                (Some(id), Some(*confidence), AttributionSource::Graph)
            } else {
                let id = external.map(|person| {
                    let id = format!("r:{}", person.id);
                    identities
                        .entry(id.clone())
                        .or_insert_with(|| ReaderIdentity {
                            id: id.clone(),
                            aliases: person.aliases.clone(),
                        });
                    id
                });
                (id, None, AttributionSource::Reader)
            };
            lines.push(ReaderAttribution {
                span: quote.span,
                speaker,
                confidence,
                source,
            });
        }
        lines.sort_by_key(|line| line.span);
        Ok(ReaderDialogue {
            identities: identities.into_values().collect(),
            lines,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze_document, Options};

    #[test]
    fn reader_fills_unrecognized_quotes_and_graph_keeps_confident_speakers() {
        let text = "Mara said, “Wait.”\n\nÉva left.";
        let mut graph = analyze_document(text, &Options::default()).unwrap();
        let first = &mut graph.dialogue.lines[0];
        first.confidence = Some(WORTH_QUOTING);
        let original = first.speaker.clone().unwrap();
        let quotes = ["Wait.", "Éva"]
            .into_iter()
            .map(|quote| {
                let start = text.find(quote).unwrap();
                ReaderQuote {
                    span: [start, start + quote.len()],
                    quote: quote.into(),
                    speaker: Some(original.clone()),
                }
            })
            .collect();
        let mut evidence = ReaderEvidence {
            identities: vec![ReaderIdentity {
                id: original.clone(),
                aliases: vec!["Another speaker".into()],
            }],
            quotes,
        };
        let dialogue = graph.reconcile_reader_dialogue(text, &evidence).unwrap();
        assert_eq!(dialogue.lines[0].source, AttributionSource::Graph);
        assert_eq!(dialogue.lines[0].speaker, Some(format!("g:{original}")));
        assert_eq!(dialogue.lines[1].source, AttributionSource::Reader);
        assert_eq!(dialogue.lines[1].speaker, Some(format!("r:{original}")));
        assert_eq!(dialogue.lines[1].confidence, None);
        evidence.quotes[1].span[0] += 1;
        assert!(matches!(
            graph.reconcile_reader_dialogue(text, &evidence),
            Err(NarrativeGraphError::InvalidEvidenceSpan(_))
        ));
    }
}
