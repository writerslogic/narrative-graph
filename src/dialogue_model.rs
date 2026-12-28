//! A small network that reads the scene around each quotation and helps Graph name its speaker.
//!
//! [`DialogueModel::read`] reads a text with Graph, scores the people of each scene as the
//! speaker of each quotation, weighs those scores with Graph's own, and returns a
//! [`Context`](crate::Context) that carries the result. Any analysis of the same text given that
//! context then names those speakers, and its listeners, pronouns, facts and story follow from them.
//!
//! ```no_run
//! use narrative_graph::{analyze_document_in, Context, DialogueModel, Options};
//!
//! let model = DialogueModel::load("dialogue-model")?;
//! let (text, options) = (std::fs::read_to_string("chapter.txt")?, Options::default());
//! let context = model.read(&text, &options, Context::default())?;
//! let document = analyze_document_in(&text, &options, &context)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`read_document`] does all of this with the model installed on the machine.

mod installed;
mod manifest;
mod network;
mod people;

pub use installed::read_document;
pub use manifest::{DialogueManifest, JoinWeights};

use crate::heuristic::{analyze_document_weighed, Context, Decision};
use crate::joint::document_windows;
use crate::joint::runtime::UnexpectedGraph;
use crate::joint::scene::{tokenizer_from_bytes, Scene, Source};
use crate::narrative_model::{
    read_file, NarrativeModelError, MANIFEST_BYTES_LIMIT, MODEL_BYTES_LIMIT, TOKENIZER_BYTES_LIMIT,
};
use crate::{Language, NarrativeGraphError, Options};
use network::Network;
use people::People;
use std::collections::BTreeMap;
use std::path::Path;
use tokenizers::Tokenizer;

type Failure = NarrativeModelError;

fn failed(error: &NarrativeGraphError, code: &str) -> Failure {
    Failure::execution(match error {
        NarrativeGraphError::Cancelled => "dialogue_cancelled",
        _ => code,
    })
}

/// Chances below this count as this when their logarithms are weighed.
const LEAST_CHANCE: f64 = 1e-4;

/// A verified dialogue model. Load it once and reuse it: calls take `&self` and may run
/// concurrently.
#[non_exhaustive]
pub struct DialogueModel {
    manifest: DialogueManifest,
    tokenizer: Tokenizer,
    network: Network,
}

impl std::fmt::Debug for DialogueModel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DialogueModel")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

/// The chances of one quotation in one window, in the order of the window's people, and last the
/// chance that it is none of them.
type Row = Vec<f64>;

impl DialogueModel {
    /// Load `manifest.json`, `model.onnx` and `tokenizer.json` from a directory, checking both
    /// artifacts against the manifest's digests.
    ///
    /// A missing or unreadable file is `unavailable`; an oversized or non-regular file, an invalid
    /// manifest, a digest mismatch or another kind of graph is `incompatible`.
    pub fn load(directory: impl AsRef<Path>) -> Result<Self, NarrativeModelError> {
        let directory = directory.as_ref();
        let read = |name: &str, limit: usize| read_file(&directory.join(name), limit as u64);
        Self::from_bytes(
            &read("manifest.json", MANIFEST_BYTES_LIMIT)?,
            &read("model.onnx", MODEL_BYTES_LIMIT)?,
            &read("tokenizer.json", TOKENIZER_BYTES_LIMIT)?,
        )
    }

    /// Build from artifact bytes the host already holds. Every failure is `incompatible`.
    pub fn from_bytes(
        manifest_json: &[u8],
        model: &[u8],
        tokenizer: &[u8],
    ) -> Result<Self, NarrativeModelError> {
        let manifest = DialogueManifest::from_json(manifest_json)?;
        manifest.verify(model, tokenizer)?;
        let tokenizer = tokenizer_from_bytes(tokenizer, manifest.max_tokens)
            .map_err(|_| Failure::incompatible("dialogue_tokenizer_invalid"))?;
        let padding = manifest.padding_token_id;
        let special = tokenizer.get_added_tokens_decoder();
        if !u32::try_from(padding).is_ok_and(|id| special.get(&id).is_some_and(|t| t.special)) {
            return Err(Failure::incompatible("dialogue_manifest_padding"));
        }
        let network =
            Network::from_bytes(model, manifest.max_tokens, padding).map_err(|error| {
                Failure::incompatible(
                    error
                        .downcast_ref::<UnexpectedGraph>()
                        .map_or("dialogue_model_load_failed", |graph| graph.code),
                )
            })?;
        Ok(Self {
            manifest,
            tokenizer,
            network,
        })
    }

    /// The manifest the model was verified against.
    pub fn manifest(&self) -> &DialogueManifest {
        &self.manifest
    }

    /// Read who says each quotation of `text` and return `context` with the answers added. They
    /// belong to this text and these options, so use the result only with them.
    ///
    /// The answers replace Graph's own speakers. Speakers supplied by the caller are weighed
    /// against them as they are against Graph's. The scenes are read on the threads that
    /// [`Context::with_threads`] allows, by default the available cores, up to six. The model
    /// reads English: a text in another language gets its context back unchanged.
    ///
    /// Errors are `execution`: a cancelled context (`dialogue_cancelled`), a text over the
    /// limit or that Graph rejects (`dialogue_text_analysis`), or a failed model run.
    pub fn read(
        &self,
        text: &str,
        opts: &Options,
        context: Context,
    ) -> Result<Context, NarrativeModelError> {
        if opts.language != Language::English || text.is_empty() {
            return Ok(context);
        }
        let decisions = self.study(text, opts, &context, |windows, rows, people| {
            self.decide(windows, rows, people)
        })?;
        Ok(context.with_decisions(decisions))
    }

    /// Cut the text into windows, score each, and hand all of it to `finish`.
    fn study<T>(
        &self,
        text: &str,
        opts: &Options,
        context: &Context,
        finish: impl FnOnce(&[Scene], &[Vec<Row>], &People<'_>) -> T,
    ) -> Result<T, NarrativeModelError> {
        let (graph, weighed) = analyze_document_weighed(text, opts, &context.without_speakers())
            .map_err(|error| failed(&error, "dialogue_text_analysis"))?;
        let mut prepared = graph.clone();
        let source = Source::new(text);
        let mut anchors = Vec::new();
        let windows = document_windows(
            &source,
            &mut prepared,
            &mut anchors,
            &self.tokenizer,
            [self.manifest.max_tokens, self.manifest.stride],
        )
        .map_err(|_| Failure::execution("dialogue_window_preparation"))?
        .1;
        let people = People::new(&graph, &prepared, &weighed);
        let rows = crate::parallel::map(windows.len(), context.workers(), |index| {
            context.proceed()?;
            Ok(self.score(&windows[index], &people.chances(&windows[index])))
        })
        .map_err(|error| failed(&error, "dialogue_model_execution"))?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
        Ok(finish(&windows, &rows, &people))
    }

    /// The joined chances of each quotation of a window. `own` holds Graph's chances, one row of
    /// the window's people for each quotation.
    fn score(&self, window: &Scene, own: &[Row]) -> Result<Vec<Row>, NarrativeModelError> {
        if window.quotes.is_empty() || window.roster.is_empty() {
            return Ok(vec![vec![1.0]; window.quotes.len()]);
        }
        let read = self
            .network
            .chances(window, own)
            .map_err(|_| Failure::execution("dialogue_model_execution"))?;
        Ok(read
            .iter()
            .zip(own)
            .map(|(read, own)| join(read, own, &self.manifest.weights))
            .collect())
    }

    /// The answer for each line that a window holds, the likeliest person where the chance is worth
    /// naming, from the mean over the windows that hold the line.
    fn decide(&self, windows: &[Scene], rows: &[Vec<Row>], people: &People<'_>) -> Vec<Decision> {
        let mut found: BTreeMap<usize, Sums<'_>> = BTreeMap::new();
        for (window, rows) in windows.iter().zip(rows) {
            let listed = window.roster.iter().map(|id| Some(id.as_str()));
            let listed: Vec<_> = listed.chain([None]).collect();
            for (&turn, row) in window.turns.iter().zip(rows) {
                let (windows, sums) = found.entry(turn).or_default();
                *windows += 1.0;
                for (&who, chance) in listed.iter().zip(row) {
                    match sums.iter_mut().find(|(known, _)| *known == who) {
                        Some((_, sum)) => *sum += chance,
                        None => sums.push((who, *chance)),
                    }
                }
            }
        }
        found
            .into_iter()
            .filter_map(|(turn, (windows, sums))| {
                let line = people.line(turn)?;
                let best = likeliest(sums.iter().map(|&(who, sum)| (who, sum / windows)));
                let speaker = best
                    .filter(|&(_, chance)| chance >= self.manifest.threshold)
                    .and_then(|(who, _)| people.known(who?));
                let mut possible: BTreeMap<&str, f64> = BTreeMap::new();
                for &(who, sum) in &sums {
                    if let Some(id) = who.and_then(|who| people.known(who)) {
                        let chance = possible.entry(id).or_default();
                        *chance = chance.max(sum / windows);
                    }
                }
                Some(Decision {
                    quotes: line.spoken_spans.clone(),
                    chance: speaker
                        .map(|_| best.map_or(0.0, |(_, chance)| chance as f32))
                        .map(|chance| (chance * 1_000.0).round() / 1_000.0),
                    speaker: speaker.map(str::to_string),
                    possible: possible
                        .into_iter()
                        .map(|(id, chance)| (id.to_string(), chance as f32))
                        .collect(),
                })
            })
            .collect()
    }
}

/// How many windows hold a line, and the sum of each person's chances over them.
type Sums<'a> = (f64, Vec<(Option<&'a str>, f64)>);

/// The first of the likeliest.
fn likeliest<T>(chances: impl Iterator<Item = (T, f64)>) -> Option<(T, f64)> {
    chances.fold(None, |best, next| match best {
        Some((_, chance)) if chance >= next.1 => best,
        _ => Some(next),
    })
}

/// Weigh what the network read with Graph's own chances for the same people. `read` has one more
/// place than `own`, the chance that the speaker is none of them.
fn join(read: &[f64], own: &[f64], weights: &JoinWeights) -> Row {
    let log = |chance: &f64| chance.max(LEAST_CHANCE).ln();
    let none = weights.model * read.last().map_or(0.0, log) + weights.nobody;
    let mut scores: Row = read
        .iter()
        .zip(own)
        .map(|(read, own)| weights.model * log(read) + weights.graph * log(own))
        .chain([none])
        .collect();
    softmax(&mut scores);
    scores
}

fn softmax(scores: &mut [f64]) {
    let top = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for score in scores.iter_mut() {
        *score = (*score - top).exp();
    }
    let total: f64 = scores.iter().sum();
    for score in scores {
        *score /= total;
    }
}

#[cfg(test)]
mod tests;
