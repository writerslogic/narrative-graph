//! The speaker model over a text: preparing windows with the crate's reader, running each
//! window, and decoding the kept decisions into byte-offset results.
//!
//! The three steps are kept apart: `plan` prepares the windows, `run_window` scores one of
//! them, and `Plan::decode` turns the scores into a [`SpeakerAnalysis`].
//! Nothing a step returns refers to the reader's internal analysis, whose ids and spans the
//! window preparation rewrites.

use super::manifest::SpeakerManifest;
use crate::joint::document_windows;
use crate::joint::runtime::{select, MultiHead, UnexpectedInputs, WindowChoice};
use crate::joint::scene::{hull, tokenizer_from_bytes, Scene, Source, LONG_TOKENS};
use crate::narrative_model::{read_file, NarrativeModelError, TEXT_LIMIT};
use crate::{analyze_document, CharacterMention, DocumentAnalysis, MentionKind, Options};
use std::collections::BTreeMap;
use std::path::Path;
use tokenizers::Tokenizer;

type Failure = NarrativeModelError;

/// A verified `speaker_multihead_v1` export. Load once and reuse across texts; calls take
/// `&self` and may run concurrently.
pub struct SpeakerModel {
    manifest: SpeakerManifest,
    tokenizer: Tokenizer,
    network: MultiHead,
}

impl std::fmt::Debug for SpeakerModel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SpeakerModel")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

/// A character of the analysed text. Characters are numbered by their position in
/// [`SpeakerAnalysis::characters`], which [`SpeakerQuote::speaker`] indexes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpeakerCharacter {
    /// The reader's identifier for the character, unique within one analysis.
    pub id: String,
    /// The surface the text uses most often to name the character.
    pub name: String,
    /// The other surfaces the reader found for the character, in the reader's order.
    pub aliases: Vec<String>,
    /// UTF-8 byte ranges `(start, end)` of every mention of the character (names, pronouns and
    /// descriptions), in text order.
    pub mentions: Vec<(usize, usize)>,
}

/// A quotation and the speaker the model chose for it.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpeakerQuote {
    /// UTF-8 byte offset where the quotation starts: the first quoted span, opening mark
    /// included.
    pub start: usize,
    /// UTF-8 byte offset just past the quotation: the end of its last quoted span. A quotation
    /// interrupted by a speech tag (`"Yes," she said, "now."`) covers the tag as well.
    pub end: usize,
    /// Index into [`SpeakerAnalysis::characters`], or `None` when no window could score the
    /// quotation (its windows carried no roster).
    pub speaker: Option<usize>,
    /// The model's softmax probability of the chosen character, rounded to four places;
    /// `0.0` when `speaker` is `None`.
    pub probability: f32,
    /// Index of the window the decision was kept from. Quotations are carried by overlapping
    /// windows and keep the decision with the highest probability, the earliest window on a
    /// tie. When `speaker` is `None`, the first window that carried the quotation.
    pub window: usize,
}

/// The speakers of a text.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpeakerAnalysis {
    /// The characters the reader found, ordered by id.
    pub characters: Vec<SpeakerCharacter>,
    /// Every quotation some window carried, in text order.
    pub quotes: Vec<SpeakerQuote>,
    /// Number of windows prepared; each quotation's [`SpeakerQuote::window`] indexes them. A
    /// window without quotations or roster is counted but not scored.
    pub windows: usize,
}

/// One quotation a window carried.
#[derive(Debug, Clone)]
struct Site {
    turn: usize,
    start: usize,
    end: usize,
    first_window: usize,
}

/// A text prepared for the model: owned windows and everything needed to decode their scores.
struct Plan {
    windows: Vec<Scene>,
    characters: Vec<SpeakerCharacter>,
    sites: Vec<Site>,
}

impl SpeakerModel {
    /// Load `manifest.json`, `model.onnx` and `tokenizer.json` from an export directory,
    /// checking both artifacts against the manifest's digests.
    ///
    /// A missing or unreadable file is `unavailable`; an oversized or non-regular file, an
    /// invalid manifest, a digest mismatch or a graph that is not the speaker profile is
    /// `incompatible`.
    pub fn load(directory: impl AsRef<Path>) -> Result<Self, NarrativeModelError> {
        let directory = directory.as_ref();
        let manifest = read_file(&directory.join("manifest.json"), 16 * 1024)?;
        let model = read_file(&directory.join("model.onnx"), 1024 * 1024 * 1024)?;
        let tokenizer = read_file(&directory.join("tokenizer.json"), 64 * 1024 * 1024)?;
        Self::from_bytes(&manifest, &model, &tokenizer)
    }

    /// Build from artifact bytes the host already holds. The manifest is parsed and both
    /// artifacts are checked against its digests; the graph must take exactly the profile's
    /// inputs, and its token axis is fixed at 2,000.
    ///
    /// Every failure is `incompatible`.
    pub fn from_bytes(
        manifest_json: &[u8],
        model: &[u8],
        tokenizer: &[u8],
    ) -> Result<Self, NarrativeModelError> {
        let manifest = SpeakerManifest::from_json(manifest_json)?;
        manifest.verify(model, tokenizer)?;
        let tokenizer = tokenizer_from_bytes(tokenizer, LONG_TOKENS)
            .map_err(|_| Failure::incompatible("speaker_tokenizer_invalid"))?;
        let network = MultiHead::from_bytes(model).map_err(|error| {
            if error.downcast_ref::<UnexpectedInputs>().is_some() {
                Failure::incompatible("speaker_model_inputs")
            } else {
                Failure::incompatible("speaker_model_load_failed")
            }
        })?;
        Ok(Self {
            manifest,
            tokenizer,
            network,
        })
    }

    /// The manifest the model was verified against.
    pub fn manifest(&self) -> &SpeakerManifest {
        &self.manifest
    }

    /// The speaker of every quotation in `text`.
    ///
    /// The text is read with the crate's default [`Options`], the reader's quotations and
    /// characters are prepared into windows as the model was trained and scored, and each
    /// quotation keeps the highest-probability decision over the windows that carry it. All
    /// offsets in the result are UTF-8 byte offsets into `text`.
    ///
    /// Errors are `execution`: an empty text (`speaker_text_empty`), a text longer than
    /// [`TEXT_LIMIT`] bytes (`speaker_text_limit`), a text the reader or the window
    /// preparation rejects, or a failed model run.
    pub fn analyze(&self, text: &str) -> Result<SpeakerAnalysis, NarrativeModelError> {
        let plan = self.plan(text)?;
        let results = (0..plan.windows.len())
            .map(|index| self.run_window(&plan, index))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(plan.decode(&results))
    }

    /// Read `text` and prepare its windows.
    fn plan(&self, text: &str) -> Result<Plan, Failure> {
        if text.is_empty() {
            return Err(Failure::execution("speaker_text_empty"));
        }
        if text.len() > TEXT_LIMIT {
            return Err(Failure::execution("speaker_text_limit"));
        }
        let mut document = analyze_document(text, &Options::default())
            .map_err(|_| Failure::execution("speaker_text_analysis"))?;
        let source = Source::new(text);
        let mut anchors = Vec::new();
        let (passage, windows) =
            document_windows(&source, &mut document, &mut anchors, &self.tokenizer)
                .map_err(|_| Failure::execution("speaker_window_preparation"))?;

        let mut first_window = vec![None; passage.lines.len()];
        for (index, window) in windows.iter().enumerate() {
            for &turn in &window.turns {
                first_window[turn].get_or_insert(index);
            }
        }
        let sites = passage
            .lines
            .iter()
            .enumerate()
            .filter_map(|(turn, line)| {
                let [start, end] = source.byte_span(hull(&line.spoken_spans));
                Some(Site {
                    turn,
                    start,
                    end,
                    first_window: first_window[turn]?,
                })
            })
            .collect();

        let mut characters = characters(text, &document);
        // A roster id the reader's profiles lack still names a character.
        for id in windows.iter().flat_map(|window| &window.roster) {
            if !characters.iter().any(|character| &character.id == id) {
                characters.push(SpeakerCharacter {
                    id: id.clone(),
                    name: humanize(id),
                    aliases: Vec::new(),
                    mentions: Vec::new(),
                });
            }
        }
        characters.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Plan {
            windows,
            characters,
            sites,
        })
    }

    /// Score the quotations of one window.
    fn run_window(&self, plan: &Plan, index: usize) -> Result<Vec<WindowChoice>, Failure> {
        self.network
            .window_choices(&plan.windows[index])
            .map_err(|_| Failure::execution("speaker_model_execution"))
    }
}

impl Plan {
    /// The analysis from every window's scores, given in window order.
    fn decode(&self, results: &[Vec<WindowChoice>]) -> SpeakerAnalysis {
        let kept = select(results.iter().map(Vec::as_slice));
        let index: BTreeMap<&str, usize> = self
            .characters
            .iter()
            .enumerate()
            .map(|(at, character)| (character.id.as_str(), at))
            .collect();
        let quotes = self
            .sites
            .iter()
            .map(|site| {
                let decision = kept
                    .get(&site.turn)
                    .and_then(|choice| Some((*index.get(choice.speaker.as_str())?, choice)));
                match decision {
                    Some((speaker, choice)) => SpeakerQuote {
                        start: site.start,
                        end: site.end,
                        speaker: Some(speaker),
                        probability: choice.probability,
                        window: choice.window,
                    },
                    None => SpeakerQuote {
                        start: site.start,
                        end: site.end,
                        speaker: None,
                        probability: 0.0,
                        window: site.first_window,
                    },
                }
            })
            .collect();
        SpeakerAnalysis {
            characters: self.characters.clone(),
            quotes,
            windows: self.windows.len(),
        }
    }
}

/// The reader's prepared characters with byte-offset mentions.
fn characters(text: &str, document: &DocumentAnalysis) -> Vec<SpeakerCharacter> {
    document
        .characters
        .iter()
        .map(|profile| {
            let mut mentions: Vec<&CharacterMention> = document
                .mentions
                .iter()
                .filter(|mention| mention.id == profile.id)
                .collect();
            mentions.sort_by_key(|mention| mention.span);
            let name = most_named(text, &mentions)
                .or_else(|| profile.aliases.first().cloned())
                .unwrap_or_else(|| humanize(&profile.id));
            let aliases = profile
                .aliases
                .iter()
                .filter(|alias| **alias != name)
                .cloned()
                .collect();
            SpeakerCharacter {
                id: profile.id.clone(),
                name,
                aliases,
                mentions: mentions
                    .iter()
                    .map(|mention| (mention.span[0], mention.span[1]))
                    .collect(),
            }
        })
        .collect()
}

/// The name surface used most often, the earliest on a tie.
fn most_named(text: &str, mentions: &[&CharacterMention]) -> Option<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for mention in mentions.iter().filter(|m| m.kind == MentionKind::Name) {
        let Some(surface) = text.get(mention.span[0]..mention.span[1]) else {
            continue;
        };
        match counts.iter_mut().find(|(seen, _)| *seen == surface) {
            Some((_, count)) => *count += 1,
            None => counts.push((surface, 1)),
        }
    }
    let top = counts.iter().map(|&(_, count)| count).max()?;
    counts
        .into_iter()
        .find(|&(_, count)| count == top)
        .map(|(surface, _)| surface.to_owned())
}

fn humanize(id: &str) -> String {
    id.replace('_', " ")
}

#[cfg(test)]
mod tests;
