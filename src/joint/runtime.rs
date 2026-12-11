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

/// A quotation's chosen speaker.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpeakerChoice {
    pub speaker: String,
    pub probability: f32,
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
        ensure!(names == INPUTS, "unexpected model inputs {names:?}");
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
        Ok((0..quotes)
            .map(|q| (0..MAX_ROSTER).map(|s| speaker[[0, q, s]]).collect())
            .collect())
    }

    /// Each line's speaker over all windows: the roster slot with the highest probability, kept
    /// from the window where that probability is highest (the rule the model was scored with).
    pub fn speakers(&self, scenes: &[Scene]) -> Result<BTreeMap<usize, SpeakerChoice>> {
        let mut best: BTreeMap<usize, SpeakerChoice> = BTreeMap::new();
        for scene in scenes.iter().filter(|scene| !scene.quotes.is_empty()) {
            if scene.roster.is_empty() {
                continue;
            }
            let logits = self.speaker_logits(scene).context("window speakers")?;
            for (row, &turn) in logits.iter().zip(&scene.turns) {
                let top = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let total: f32 = row.iter().map(|value| (value - top).exp()).sum();
                let (slot, value) = row[..scene.roster.len()].iter().copied().enumerate().fold(
                    (0, f32::NEG_INFINITY),
                    |a, (i, v)| if v > a.1 { (i, v) } else { a },
                );
                // Rounded to four places as stored, since later windows were compared with the
                // stored value.
                let probability = ((value - top).exp() / total * 10_000.).round() / 10_000.;
                if best
                    .get(&turn)
                    .map_or(true, |kept| probability > kept.probability)
                {
                    best.insert(
                        turn,
                        SpeakerChoice {
                            speaker: scene.roster[slot].clone(),
                            probability,
                        },
                    );
                }
            }
        }
        Ok(best)
    }
}

/// First spoken span of a line, in characters, for reporting choices against a passage.
pub(crate) fn first_spoken(passage: &Passage<'_>, turn: usize) -> [usize; 2] {
    passage.lines[turn].spoken_spans[0]
}
