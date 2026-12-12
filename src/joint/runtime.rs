//! Running a multi-head export over prepared windows with tract, and choosing each quotation's
//! speaker from the window where the model is most confident.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{anyhow, ensure, Context, Result};
use sha2::{Digest, Sha256};
use tract_onnx::prelude::{
    DatumType, Framework, InferenceModelExt, IntoRunnable, TDim, TValue, TVec, Tensor,
    TypedRunnableModel,
};

use super::scene::{Passage, Scene, LONG_TOKENS};

/// Roster slots of the exported graph; unused slots are masked.
pub(crate) const MAX_ROSTER: usize = 24;
/// Token id the windows are padded with up to the graph's fixed length.
pub(crate) const PAD_ID: i64 = 50283;
/// Graph inputs, in order.
pub(crate) const INPUTS: [&str; 12] = [
    "ids", "quote", "name", "mention", "kind", "linked", "cue", "act", "st", "kn", "kn_char", "ctx",
];
/// Index and name of the output the speaker logits are read from.
const SPEAKER: usize = 0;
const SPEAKER_NAME: &str = "speaker";

/// The graph's inputs or outputs are not the ones this runtime feeds and reads: `code` is the
/// `speaker_` failure code the model loader reports.
#[derive(Debug)]
pub(crate) struct UnexpectedGraph {
    pub code: &'static str,
    pub detail: String,
}

impl std::fmt::Display for UnexpectedGraph {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unexpected model graph: {}", self.detail)
    }
}

impl std::error::Error for UnexpectedGraph {}

fn unexpected(code: &'static str, detail: String) -> anyhow::Error {
    UnexpectedGraph { code, detail }.into()
}

/// Rank and element type of each input, in [`INPUTS`] order.
const INPUT_SHAPES: [(usize, DatumType); 12] = [
    (2, DatumType::I64),
    (3, DatumType::I64),
    (3, DatumType::I64),
    (3, DatumType::I64),
    (2, DatumType::I64),
    (2, DatumType::I64),
    (4, DatumType::Bool),
    (3, DatumType::I64),
    (3, DatumType::I64),
    (3, DatumType::I64),
    (2, DatumType::I64),
    (3, DatumType::I64),
];

/// A speaker one window chose for one quotation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WindowChoice {
    /// Index of the quotation's line in the passage.
    pub turn: usize,
    pub speaker: String,
    pub probability: f32,
}

/// A quotation's chosen speaker.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpeakerChoice {
    pub speaker: String,
    pub probability: f32,
    /// Index, among all the windows given, of the window the choice was kept from.
    pub window: usize,
}

/// Each line's speaker over all windows: the choice with the highest probability, kept from the
/// earliest window where that probability is highest (the rule the model was scored with).
/// `windows` holds each window's choices in window order.
pub(crate) fn select<'a>(
    windows: impl IntoIterator<Item = &'a [WindowChoice]>,
) -> BTreeMap<usize, SpeakerChoice> {
    let mut best: BTreeMap<usize, SpeakerChoice> = BTreeMap::new();
    for (window, choices) in windows.into_iter().enumerate() {
        for choice in choices {
            if best
                .get(&choice.turn)
                .map_or(true, |kept| choice.probability > kept.probability)
            {
                best.insert(
                    choice.turn,
                    SpeakerChoice {
                        speaker: choice.speaker.clone(),
                        probability: choice.probability,
                        window,
                    },
                );
            }
        }
    }
    best
}

/// The slot with the highest score of each quotation of a window and its probability, from the
/// window's `[quotes][MAX_ROSTER]` logits. Only the first `slots` slots (the roster) can be
/// chosen: slots past it are padding and never chosen, whatever they score. The probability is the
/// softmax over all slots, rounded to four places as stored, since later windows were compared
/// with the stored value.
pub(crate) fn pick(logits: &[Vec<f32>], slots: usize) -> Vec<(usize, f32)> {
    logits
        .iter()
        .map(|row| {
            let top = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let total: f32 = row.iter().map(|value| (value - top).exp()).sum();
            let (slot, value) = row[..slots].iter().copied().enumerate().fold(
                (0, f32::NEG_INFINITY),
                |a, (i, v)| {
                    if v > a.1 {
                        (i, v)
                    } else {
                        a
                    }
                },
            );
            (
                slot,
                ((value - top).exp() / total * 10_000.).round() / 10_000.,
            )
        })
        .collect()
}

/// The speaker of each quotation of a window, named by the character identity the window's roster
/// holds in the picked slot (the id roster preparation gave the character, the same in every
/// window).
pub(crate) fn choose(scene: &Scene, logits: &[Vec<f32>]) -> Vec<WindowChoice> {
    pick(logits, scene.roster.len())
        .into_iter()
        .zip(&scene.turns)
        .map(|((slot, probability), &turn)| WindowChoice {
            turn,
            speaker: scene.roster[slot].clone(),
            probability,
        })
        .collect()
}

/// Whether a window has anything to score: a quotation and a roster to attribute it to.
pub(crate) fn scorable(scene: &Scene) -> bool {
    !scene.quotes.is_empty() && !scene.roster.is_empty()
}

/// The tensors of one window as the graph is fed them: the window's token ids padded to the
/// graph's length, its spans, and its cue table padded to the roster slots. Everything the scores
/// depend on is here or is the roster size.
pub(crate) struct WindowInputs {
    ids: Vec<i64>,
    quotes: Vec<[i64; 2]>,
    names: Vec<[i64; 2]>,
    mentions: Vec<[i64; 2]>,
    kind: Vec<i64>,
    linked: Vec<i64>,
    cue: Vec<bool>,
    passage: [i64; 2],
    slots: usize,
}

impl WindowInputs {
    pub fn new(scene: &Scene) -> Result<Self> {
        let quotes = scene.quotes.len();
        ensure!(quotes > 0, "a window without quotations has no speakers");
        ensure!(
            scene.roster.len() <= MAX_ROSTER,
            "roster exceeds the model's slots"
        );
        ensure!(
            scene.ids.len() <= LONG_TOKENS,
            "window exceeds the model's length"
        );
        let mut ids = scene.ids.clone();
        ids.resize(LONG_TOKENS, PAD_ID);
        let mut names = scene.names.clone();
        names.resize(MAX_ROSTER, [0, 0]);
        let mut cue = vec![false; quotes * MAX_ROSTER * 3];
        let slots = scene.roster.len();
        for quote in 0..quotes {
            for slot in 0..slots {
                for channel in 0..3 {
                    cue[(quote * MAX_ROSTER + slot) * 3 + channel] =
                        scene.cue[(quote * slots + slot) * 3 + channel];
                }
            }
        }
        // A window always carries at least one mention row; an unlinked placeholder when empty.
        let (mentions, kind, linked) = if scene.mentions.is_empty() {
            (vec![[0, 1]], vec![3], vec![0])
        } else {
            (
                scene.mentions.clone(),
                scene.kind.clone(),
                scene.linked.clone(),
            )
        };
        Ok(Self {
            ids,
            quotes: scene.quotes.clone(),
            names,
            mentions,
            kind,
            linked,
            cue,
            passage: scene.passage,
            slots,
        })
    }

    /// The SHA-256 of these inputs and the roster size, under the given model identity. Every part
    /// is length-prefixed, so no two different inputs feed the hash the same bytes.
    pub fn key(&self, model: &str) -> [u8; 32] {
        let mut hash = Sha256::new();
        part(&mut hash, b"speaker_window_v1");
        part(&mut hash, model.as_bytes());
        part(&mut hash, &(self.slots as u64).to_le_bytes());
        let numbers = |values: &mut dyn Iterator<Item = i64>| -> Vec<u8> {
            values.flat_map(i64::to_le_bytes).collect()
        };
        part(&mut hash, &numbers(&mut self.ids.iter().copied()));
        for spans in [&self.quotes, &self.names, &self.mentions] {
            part(&mut hash, &numbers(&mut spans.iter().flatten().copied()));
        }
        part(&mut hash, &numbers(&mut self.kind.iter().copied()));
        part(&mut hash, &numbers(&mut self.linked.iter().copied()));
        let cue: Vec<u8> = self.cue.iter().map(|&on| u8::from(on)).collect();
        part(&mut hash, &cue);
        part(&mut hash, &numbers(&mut self.passage.into_iter()));
        hash.finalize().into()
    }

    /// The key of a window with nothing to score.
    pub fn empty_key(model: &str) -> [u8; 32] {
        let mut hash = Sha256::new();
        part(&mut hash, b"speaker_window_v1_unscored");
        part(&mut hash, model.as_bytes());
        hash.finalize().into()
    }
}

fn part(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

pub(crate) struct MultiHead {
    network: Arc<TypedRunnableModel>,
}

impl MultiHead {
    /// Load an export from bytes, fixing the token axis to the window length: left symbolic,
    /// tract cannot resolve the pooling gathers.
    pub fn from_bytes(model: &[u8]) -> Result<Self> {
        let mut reader = model;
        let inference = tract_onnx::onnx()
            .model_for_read(&mut reader)
            .map_err(|e| anyhow!("reading the model: {e}"))?;
        let mut typed = inference
            .into_typed()
            .map_err(|e| anyhow!("typing the model: {e}"))?;
        let names: Vec<_> = typed
            .input_outlets()
            .map_err(|e| anyhow!("{e}"))?
            .iter()
            .map(|outlet| typed.node(outlet.node).name.clone())
            .collect();
        if names != INPUTS {
            return Err(unexpected(
                "speaker_model_inputs",
                format!("inputs {names:?}"),
            ));
        }
        let speaker = typed
            .output_outlets()
            .map_err(|e| anyhow!("{e}"))?
            .get(SPEAKER)
            .copied()
            .ok_or_else(|| unexpected("speaker_model_outputs", "the graph has no output".into()))?;
        let label = typed.outlet_label(speaker);
        if label != Some(SPEAKER_NAME) {
            return Err(unexpected(
                "speaker_model_outputs",
                format!("output {SPEAKER} is {label:?}, not {SPEAKER_NAME}"),
            ));
        }
        let fact = typed.outlet_fact(speaker).map_err(|e| anyhow!("{e}"))?;
        let slots = fact.shape.iter().last().and_then(|dim| dim.to_i64().ok());
        if fact.rank() != 3
            || fact.datum_type != DatumType::F32
            || slots.is_some_and(|n| n != MAX_ROSTER as i64)
        {
            return Err(unexpected(
                "speaker_model_outputs",
                format!(
                    "output {SPEAKER_NAME} is {:?} of shape {:?}, not f32 [1, quotes, {MAX_ROSTER}]",
                    fact.datum_type, fact.shape
                ),
            ));
        }
        for (index, (name, (rank, datum))) in INPUTS.iter().zip(INPUT_SHAPES).enumerate() {
            let fact = typed.input_fact(index).map_err(|e| anyhow!("{e}"))?;
            if fact.rank() != rank || fact.datum_type != datum {
                return Err(unexpected(
                    "speaker_model_inputs",
                    format!(
                        "input {name} is {:?} of rank {}, not {datum:?} of rank {rank}",
                        fact.datum_type,
                        fact.rank()
                    ),
                ));
            }
        }
        // Only the speaker head is read: dropping the other heads keeps their pairwise ops over
        // consecutive quotations, which are empty for a window of one quotation, out of the run.
        typed
            .select_output_outlets(&[speaker])
            .map_err(|e| anyhow!("{e}"))?;
        typed.compact().map_err(|e| anyhow!("{e}"))?;
        let tokens = typed.symbols.sym("tokens");
        let fixed = std::collections::HashMap::from([(tokens, TDim::Val(LONG_TOKENS as i64))]);
        let network = typed
            .set_symbols(&fixed)
            .and_then(|model| model.into_optimized())
            .and_then(|model| model.into_runnable())
            .map_err(|e| anyhow!("optimizing the model: {e}"))?;
        Ok(Self { network })
    }

    /// Speaker logits of one window, `[quotes][MAX_ROSTER]`.
    pub fn speaker_logits(&self, scene: &Scene) -> Result<Vec<Vec<f32>>> {
        self.logits(&WindowInputs::new(scene)?)
    }

    /// Speaker logits of encoded window inputs, `[quotes][MAX_ROSTER]`.
    pub fn logits(&self, window: &WindowInputs) -> Result<Vec<Vec<f32>>> {
        let quotes = window.quotes.len();
        let spans = |rows: &[[i64; 2]]| -> Result<Tensor> {
            let flat: Vec<i64> = rows.iter().flatten().copied().collect();
            Tensor::from_shape(&[1, rows.len(), 2], &flat)
        };
        let count = window.mentions.len();
        let inputs: [Tensor; 12] = [
            Tensor::from_shape(&[1, LONG_TOKENS], &window.ids)?,
            spans(&window.quotes)?,
            spans(&window.names)?,
            spans(&window.mentions)?,
            Tensor::from_shape(&[1, count], &window.kind)?,
            Tensor::from_shape(&[1, count], &window.linked)?,
            Tensor::from_shape(&[1, quotes, MAX_ROSTER, 3], &window.cue)?,
            // Speaker, speech, link and pair outputs do not read the act, storytime or
            // knowledge spans; the quotations stand in for acts.
            spans(&window.quotes)?,
            spans(&[[0, 1]])?,
            spans(&[[0, 1]])?,
            Tensor::from_shape(&[1, 1], &[0i64])?,
            spans(&[window.passage])?,
        ];
        let outputs = self
            .network
            .run(inputs.into_iter().map(TValue::from).collect::<TVec<_>>())
            .map_err(|e| anyhow!("running the model: {e}"))?;
        let speaker = outputs
            .get(SPEAKER)
            .ok_or_else(|| anyhow!("the model returned no speaker output"))?
            .to_plain_array_view::<f32>()
            .map_err(|e| anyhow!("{e}"))?;
        ensure!(
            speaker.shape() == [1, quotes, MAX_ROSTER],
            "unexpected speaker shape {:?}",
            speaker.shape()
        );
        ensure!(
            speaker.iter().all(|value| value.is_finite()),
            "the model produced a non-finite speaker score"
        );
        Ok((0..quotes)
            .map(|q| (0..MAX_ROSTER).map(|s| speaker[[0, q, s]]).collect())
            .collect())
    }

    /// The speaker the model picks for each quotation of one window. A window without
    /// quotations or roster has no choices.
    pub fn window_choices(&self, scene: &Scene) -> Result<Vec<WindowChoice>> {
        if !scorable(scene) {
            return Ok(Vec::new());
        }
        let logits = self.speaker_logits(scene).context("window speakers")?;
        Ok(choose(scene, &logits))
    }

    /// Each line's speaker over all windows, with the window it was kept from.
    pub fn speakers(&self, scenes: &[Scene]) -> Result<BTreeMap<usize, SpeakerChoice>> {
        let choices = scenes
            .iter()
            .map(|scene| self.window_choices(scene))
            .collect::<Result<Vec<_>>>()?;
        Ok(select(choices.iter().map(Vec::as_slice)))
    }
}

/// First spoken span of a line, in characters, for reporting choices against a passage.
pub(crate) fn first_spoken(passage: &Passage<'_>, turn: usize) -> [usize; 2] {
    passage.lines[turn].spoken_spans[0]
}
