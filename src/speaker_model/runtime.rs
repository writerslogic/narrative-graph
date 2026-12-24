//! The speaker model over a text: preparing windows with the crate's reader, running each
//! window, and decoding the kept decisions into byte-offset results.
//!
//! The three steps are kept apart: [`SpeakerModel::plan`] prepares the windows,
//! [`SpeakerModel::run_window`] scores one of them, and [`SpeakerPlan::decode`] turns the
//! scores into a [`SpeakerAnalysis`]. Each window has a key that identifies its model inputs, so
//! a caller can cache scores and run windows on its own threads.
//! Nothing a step returns refers to the reader's internal analysis, whose ids and spans the
//! window preparation rewrites.

use super::manifest::SpeakerManifest;
use crate::heuristic::analyze_document_as_trained;
use crate::joint::document_windows;
use crate::joint::runtime::{
    pick, scorable, select, MultiHead, UnexpectedGraph, WindowChoice, WindowInputs,
};
use crate::joint::scene::{canonical_name, hull, tokenizer_from_bytes, Scene, Source, LONG_TOKENS};
use crate::narrative_model::{
    read_file, NarrativeModelError, MANIFEST_BYTES_LIMIT, MODEL_BYTES_LIMIT, TEXT_LIMIT,
    TOKENIZER_BYTES_LIMIT,
};
use crate::{DocumentAnalysis, Options};
use std::collections::BTreeMap;
use std::path::Path;
use tokenizers::Tokenizer;

type Failure = NarrativeModelError;

/// A verified `speaker_multihead_v1` export. Load once and reuse across texts; calls take
/// `&self` and may run concurrently.
#[non_exhaustive]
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
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub struct SpeakerCharacter {
    /// The character's identity from roster preparation, unique within one analysis and the
    /// same in every window the character appears in.
    pub id: String,
    /// The character's canonical name: the one its cast line carries in every window, the first
    /// alias roster preparation kept (the id when it kept none).
    pub name: String,
    /// The character's other aliases, whitespace collapsed, in the preparation's order.
    pub aliases: Vec<String>,
    /// UTF-8 byte ranges `(start, end)` of every mention of the character (names, pronouns and
    /// descriptions), in text order.
    pub mentions: Vec<(usize, usize)>,
}

/// A quotation and the speaker the model chose for it.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub struct SpeakerQuote {
    /// UTF-8 byte offset where the quotation starts: the first quoted span, opening mark
    /// included.
    pub start: usize,
    /// UTF-8 byte offset just past the quotation: the end of its last quoted span. A quotation
    /// interrupted by a speech tag (`"Yes," she said, "now."`) covers the tag as well.
    pub end: usize,
    /// Index into [`SpeakerAnalysis::characters`], or `None` when the quotation was not scored:
    /// no window carried it (it is longer than a window body or lies past a window's 2,000-token
    /// limit) or the window that carried it had no roster.
    pub speaker: Option<usize>,
    /// The model's softmax probability of the chosen character, rounded to four places. It is
    /// `0.0`, meaning no decision and not a probability of zero, when `speaker` is `None`.
    pub probability: f32,
    /// Index of the window that carried the quotation: each quotation is in at most one window,
    /// so this is the window whose decision was kept. `None` when no window carried it.
    pub window: Option<usize>,
}

/// The speakers of a text.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub struct SpeakerAnalysis {
    /// The characters the reader found, ordered by id.
    pub characters: Vec<SpeakerCharacter>,
    /// Every quotation the text preparation found, in text order, including those no window
    /// carried (see [`SpeakerQuote::speaker`]).
    pub quotes: Vec<SpeakerQuote>,
    /// Number of windows prepared; each quotation's [`SpeakerQuote::window`] indexes them. A
    /// window without quotations or roster is counted but not scored.
    pub windows: usize,
}

#[derive(Debug, Clone)]
struct Site {
    turn: usize,
    start: usize,
    end: usize,
    first_window: Option<usize>,
}

/// A window of a [`SpeakerPlan`].
#[non_exhaustive]
pub struct SpeakerWindow {
    /// SHA-256 of the window's encoded model inputs and of the model's identity (the manifest's
    /// model digest). Windows with the same key score the same, so a caller may cache a
    /// [`WindowResult`] by key. A window with nothing to score (no quotation or no roster) has a
    /// key of the model identity alone.
    pub key: [u8; 32],
    scene: Scene,
}

impl std::fmt::Debug for SpeakerWindow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key: String = self.key.iter().map(|byte| format!("{byte:02x}")).collect();
        formatter
            .debug_struct("SpeakerWindow")
            .field("key", &key)
            .field("quotes", &self.scene.quotes.len())
            .finish_non_exhaustive()
    }
}

/// A text prepared for one model: owned windows and everything needed to decode their scores.
/// Nothing in it refers to the text or the reader's analysis.
#[derive(Debug)]
#[non_exhaustive]
pub struct SpeakerPlan {
    model: String,
    windows: Vec<SpeakerWindow>,
    characters: Vec<SpeakerCharacter>,
    sites: Vec<Site>,
}

impl SpeakerPlan {
    /// The windows, in text order; [`SpeakerModel::run_window`] takes an index into them.
    pub fn windows(&self) -> &[SpeakerWindow] {
        &self.windows
    }
}

/// The scores of one window: for each of its quotations the roster slot the model chose and the
/// probability. Scores depend on the window's key alone, so a result is valid for every window
/// with that key (see [`WindowResult::at_window`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct WindowResult {
    index: usize,
    key: [u8; 32],
    picks: Vec<(usize, f32)>,
}

impl WindowResult {
    /// The index of the window the result was computed for.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The key of the window the result was computed for.
    pub fn key(&self) -> &[u8; 32] {
        &self.key
    }

    /// The same scores for another window with the same key, such as the window of a later text
    /// that a cached result answers.
    pub fn at_window(mut self, index: usize) -> Self {
        self.index = index;
        self
    }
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
        let manifest = read_file(
            &directory.join("manifest.json"),
            MANIFEST_BYTES_LIMIT as u64,
        )?;
        let model = read_file(&directory.join("model.onnx"), MODEL_BYTES_LIMIT as u64)?;
        let tokenizer = read_file(
            &directory.join("tokenizer.json"),
            TOKENIZER_BYTES_LIMIT as u64,
        )?;
        Self::from_bytes(&manifest, &model, &tokenizer)
    }

    /// Build from artifact bytes the host already holds. The manifest is parsed and both
    /// artifacts are checked against its digests; the graph must take exactly the profile's
    /// inputs (`speaker_model_inputs`: names, ranks and element types) and give the speaker
    /// scores as its first output (`speaker_model_outputs`), and its token axis is fixed at 2,000.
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
            match error.downcast_ref::<UnexpectedGraph>() {
                Some(graph) => Failure::incompatible(graph.code),
                None => Failure::incompatible("speaker_model_load_failed"),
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

    /// The speaker of every quotation in `text`. A quotation no window could score is still
    /// listed, with no speaker (see [`SpeakerQuote::speaker`]).
    ///
    /// The text is read with the crate's default [`Options`] and the speech verbs the model was
    /// trained with, the reader's quotations and characters are prepared into windows as the
    /// model was trained and scored, and each quotation is scored in the one window that carries
    /// it. All offsets in the result are UTF-8 byte offsets into `text`.
    ///
    /// Errors are `execution`: an empty text (`speaker_text_empty`), a text longer than
    /// [`TEXT_LIMIT`] bytes (`speaker_text_limit`), a text the reader or the window
    /// preparation rejects, or a failed model run.
    pub fn analyze(&self, text: &str) -> Result<SpeakerAnalysis, NarrativeModelError> {
        let plan = self.plan(text)?;
        let results = (0..plan.windows.len())
            .map(|index| self.run_window(&plan, index))
            .collect::<Result<Vec<_>, _>>()?;
        plan.decode(&results)
    }

    /// Read `text` and prepare its windows, each with the key of its model inputs.
    ///
    /// Together with [`run_window`](Self::run_window) and [`SpeakerPlan::decode`] this is
    /// [`analyze`](Self::analyze) in steps: a caller can reuse the [`WindowResult`] of a window
    /// whose key it has seen and run the other windows on its own threads. Fails as `analyze`
    /// does before any model run.
    pub fn plan(&self, text: &str) -> Result<SpeakerPlan, NarrativeModelError> {
        if text.is_empty() {
            return Err(Failure::execution("speaker_text_empty"));
        }
        if text.len() > TEXT_LIMIT {
            return Err(Failure::execution("speaker_text_limit"));
        }
        let mut document = analyze_document_as_trained(text, &Options::default())
            .map_err(|_| Failure::execution("speaker_text_analysis"))?;
        let source = Source::new(text);
        let mut anchors = Vec::new();
        let (passage, windows) = document_windows(
            &source,
            &mut document,
            &mut anchors,
            &self.tokenizer,
            crate::joint::WINDOW,
        )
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
            .map(|(turn, line)| {
                let [start, end] = source.byte_span(hull(&line.spoken_spans));
                Site {
                    turn,
                    start,
                    end,
                    first_window: first_window[turn],
                }
            })
            .collect();

        let mut characters = characters(&document);
        // A window can list an identity that has no profile (a name the reader linked but
        // roster preparation kept none for). It is still one character across windows, and its
        // cast line showed the id.
        for id in windows.iter().flat_map(|window| &window.roster) {
            if !characters.iter().any(|character| &character.id == id) {
                characters.push(SpeakerCharacter {
                    id: id.clone(),
                    name: canonical_name(None, id),
                    aliases: Vec::new(),
                    mentions: Vec::new(),
                });
            }
        }
        characters.sort_by(|a, b| a.id.cmp(&b.id));
        let model = &self.manifest.model_sha256;
        let windows = windows
            .into_iter()
            .map(|scene| {
                let key = if scorable(&scene) {
                    WindowInputs::new(&scene)
                        .map_err(|_| Failure::execution("speaker_window_preparation"))?
                        .key(model)
                } else {
                    WindowInputs::empty_key(model)
                };
                Ok(SpeakerWindow { key, scene })
            })
            .collect::<Result<_, Failure>>()?;
        Ok(SpeakerPlan {
            model: model.clone(),
            windows,
            characters,
            sites,
        })
    }

    /// Score the quotations of window `index` of `plan`. Takes `&self` and shares nothing
    /// mutable, so windows may run on several threads at once; the result does not depend on
    /// which other windows run or in what order.
    ///
    /// Errors are `execution`: a plan made by another model (`speaker_plan_foreign`), an index
    /// past the plan's windows (`speaker_window_index`), or a failed model run
    /// (`speaker_model_execution`). A window with nothing to score gives an empty result, which
    /// [`SpeakerPlan::decode`] still expects.
    pub fn run_window(
        &self,
        plan: &SpeakerPlan,
        index: usize,
    ) -> Result<WindowResult, NarrativeModelError> {
        if plan.model != self.manifest.model_sha256 {
            return Err(Failure::execution("speaker_plan_foreign"));
        }
        let window = plan
            .windows
            .get(index)
            .ok_or_else(|| Failure::execution("speaker_window_index"))?;
        let picks = if scorable(&window.scene) {
            let inputs = WindowInputs::new(&window.scene)
                .map_err(|_| Failure::execution("speaker_window_preparation"))?;
            let logits = self
                .network
                .logits(&inputs)
                .map_err(|_| Failure::execution("speaker_model_execution"))?;
            pick(&logits, window.scene.roster.len())
        } else {
            Vec::new()
        };
        Ok(WindowResult {
            index,
            key: window.key,
            picks,
        })
    }
}

impl SpeakerPlan {
    /// The analysis from the result of every window, given in any order.
    ///
    /// Errors are `execution`: a window without a result (`speaker_result_missing`), two results
    /// for one window (`speaker_result_duplicate`), or a result that is not for a window of this
    /// plan, because its index is past the windows or its key differs from that window's
    /// (`speaker_result_foreign`). The same results always decode to the same analysis.
    pub fn decode(&self, results: &[WindowResult]) -> Result<SpeakerAnalysis, NarrativeModelError> {
        let mut ordered: Vec<Option<&WindowResult>> = vec![None; self.windows.len()];
        for result in results {
            let window = self
                .windows
                .get(result.index)
                .filter(|window| window.key == result.key)
                .ok_or_else(|| Failure::execution("speaker_result_foreign"))?;
            if result.picks.len() > window.scene.turns.len()
                || result
                    .picks
                    .iter()
                    .any(|&(slot, _)| slot >= window.scene.roster.len())
            {
                return Err(Failure::execution("speaker_result_foreign"));
            }
            if ordered[result.index].replace(result).is_some() {
                return Err(Failure::execution("speaker_result_duplicate"));
            }
        }
        let choices = self
            .windows
            .iter()
            .zip(ordered)
            .map(|(window, result)| {
                let result = result.ok_or_else(|| Failure::execution("speaker_result_missing"))?;
                let scene = &window.scene;
                Ok(result
                    .picks
                    .iter()
                    .zip(&scene.turns)
                    .map(|(&(slot, probability), &turn)| WindowChoice {
                        turn,
                        speaker: scene.roster[slot].clone(),
                        probability,
                    })
                    .collect())
            })
            .collect::<Result<Vec<_>, Failure>>()?;
        Ok(self.assemble(&choices))
    }

    /// The analysis from every window's choices, given in window order.
    fn assemble(&self, results: &[Vec<WindowChoice>]) -> SpeakerAnalysis {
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
                        window: Some(choice.window),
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

/// The prepared characters with byte-offset mentions. A character is the profile that roster
/// preparation produced, named as its windows' cast lists name it; a window's roster entries are
/// these profile ids.
fn characters(document: &DocumentAnalysis) -> Vec<SpeakerCharacter> {
    document
        .characters
        .iter()
        .map(|profile| {
            let name = canonical_name(Some(profile), &profile.id);
            let mut aliases: Vec<String> = Vec::new();
            for alias in &profile.aliases {
                let alias = alias.split_whitespace().collect::<Vec<_>>().join(" ");
                if !alias.is_empty() && alias != name && !aliases.contains(&alias) {
                    aliases.push(alias);
                }
            }
            let mut mentions: Vec<(usize, usize)> = document
                .mentions
                .iter()
                .filter(|mention| mention.id == profile.id)
                .map(|mention| (mention.span[0], mention.span[1]))
                .collect();
            mentions.sort_unstable();
            SpeakerCharacter {
                id: profile.id.clone(),
                name,
                aliases,
                mentions,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
