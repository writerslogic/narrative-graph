//! Running a multi-head export over prepared windows with tract, and choosing each quotation's
//! speaker from the window where the model is most confident.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{anyhow, ensure, Context, Result};
use tract_onnx::prelude::{
    Framework, InferenceModelExt, IntoRunnable, TDim, TValue, TVec, Tensor, TypedRunnableModel,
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
const SPEAKER: usize = 0;

/// The graph's input names are not the ones this runtime feeds.
#[derive(Debug)]
pub(crate) struct UnexpectedInputs(pub Vec<String>);

impl std::fmt::Display for UnexpectedInputs {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unexpected model inputs {:?}", self.0)
    }
}

impl std::error::Error for UnexpectedInputs {}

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

/// The speaker of each quotation of a window from its `[quotes][MAX_ROSTER]` logits: the roster
/// slot with the highest score, named by the character identity the window's roster holds in that
/// slot (the id roster preparation gave the character, the same in every window). Slots past the roster are padding and never chosen,
/// whatever they score. The probability is the softmax over all slots, rounded to four places as
/// stored, since later windows were compared with the stored value.
pub(crate) fn choose(scene: &Scene, logits: &[Vec<f32>]) -> Vec<WindowChoice> {
    logits
        .iter()
        .zip(&scene.turns)
        .map(|(row, &turn)| {
            let top = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let total: f32 = row.iter().map(|value| (value - top).exp()).sum();
            let (slot, value) = row[..scene.roster.len()].iter().copied().enumerate().fold(
                (0, f32::NEG_INFINITY),
                |a, (i, v)| if v > a.1 { (i, v) } else { a },
            );
            let probability = ((value - top).exp() / total * 10_000.).round() / 10_000.;
            WindowChoice {
                turn,
                speaker: scene.roster[slot].clone(),
                probability,
            }
        })
        .collect()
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
        let typed = inference
            .into_typed()
            .map_err(|e| anyhow!("typing the model: {e}"))?;
        let names: Vec<_> = typed
            .input_outlets()
            .map_err(|e| anyhow!("{e}"))?
            .iter()
            .map(|outlet| typed.node(outlet.node).name.clone())
            .collect();
        if names != INPUTS {
            return Err(UnexpectedInputs(names).into());
        }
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
        let spans = |rows: &[[i64; 2]]| -> Result<Tensor> {
            let flat: Vec<i64> = rows.iter().flatten().copied().collect();
            Tensor::from_shape(&[1, rows.len(), 2], &flat)
        };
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
        let count = mentions.len();
        let inputs: [Tensor; 12] = [
            Tensor::from_shape(&[1, LONG_TOKENS], &ids)?,
            spans(&scene.quotes)?,
            spans(&names)?,
            spans(&mentions)?,
            Tensor::from_shape(&[1, count], &kind)?,
            Tensor::from_shape(&[1, count], &linked)?,
            Tensor::from_shape(&[1, quotes, MAX_ROSTER, 3], &cue)?,
            // Speaker, speech, link and pair outputs do not read the act, storytime or
            // knowledge spans; the quotations stand in for acts.
            spans(&scene.quotes)?,
            spans(&[[0, 1]])?,
            spans(&[[0, 1]])?,
            Tensor::from_shape(&[1, 1], &[0i64])?,
            spans(&[scene.passage])?,
        ];
        let outputs = self
            .network
            .run(inputs.into_iter().map(TValue::from).collect::<TVec<_>>())
            .map_err(|e| anyhow!("running the model: {e}"))?;
        let speaker = outputs[SPEAKER]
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
        if scene.quotes.is_empty() || scene.roster.is_empty() {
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
