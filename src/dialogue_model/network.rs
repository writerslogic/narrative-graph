//! The network of a dialogue model, run over one window at a time.

use crate::joint::runtime::{UnexpectedGraph, MAX_ROSTER};
use crate::joint::scene::Scene;
use anyhow::{anyhow, ensure, Result};
use std::sync::Arc;
use tract_onnx::prelude::{
    DatumType, Framework, InferenceModelExt, IntoRunnable, TValue, TVec, Tensor, TypedRunnableModel,
};

/// The name, rank and element type of each input.
pub(super) const INPUTS: [(&str, usize, DatumType); 7] = [
    ("ids", 2, DatumType::I64),
    ("quote", 3, DatumType::I64),
    ("name", 3, DatumType::I64),
    ("mention", 3, DatumType::I64),
    ("kind", 2, DatumType::I64),
    ("linked", 2, DatumType::I64),
    ("cue", 4, DatumType::F32),
];
const OUTPUT: &str = "speaker";
/// The scores of one quotation: each place of the cast, and nobody in it.
const SCORES: usize = MAX_ROSTER + 1;
/// How far Graph's chance raises a person's score, as when the network was trained.
const TRUST: f64 = 9.0;
/// The kind of a mention that is only there to fill the table.
const NO_MENTION: i64 = 3;

pub(super) struct Network {
    graph: Arc<TypedRunnableModel>,
    tokens: usize,
    padding: i64,
}

fn unexpected(code: &'static str, detail: String) -> anyhow::Error {
    UnexpectedGraph { code, detail }.into()
}

impl Network {
    /// Load a graph that takes windows of `tokens` tokens, filled up with `padding`.
    pub fn from_bytes(model: &[u8], tokens: usize, padding: i64) -> Result<Self> {
        let mut reader = model;
        let graph = tract_onnx::onnx()
            .model_for_read(&mut reader)
            .and_then(InferenceModelExt::into_typed)
            .map_err(|e| anyhow!("reading the model: {e}"))?;
        let inputs = |detail| unexpected("dialogue_model_inputs", detail);
        let outputs = |detail| unexpected("dialogue_model_outputs", detail);
        let outlets = graph.input_outlets().map_err(|e| anyhow!("{e}"))?;
        if outlets.len() != INPUTS.len() {
            return Err(inputs(format!("{} inputs", outlets.len())));
        }
        for (index, (outlet, (name, rank, datum))) in outlets.iter().zip(INPUTS).enumerate() {
            let found = &graph.node(outlet.node).name;
            let fact = graph.input_fact(index).map_err(|e| anyhow!("{e}"))?;
            let sized = index > 0 || fact.shape.get(1).is_some_and(|n| *n == tokens.into());
            if found != name || fact.rank() != rank || fact.datum_type != datum || !sized {
                return Err(inputs(format!("{found} is {fact:?}, not {name}")));
            }
        }
        let &[outlet] = graph.output_outlets().map_err(|e| anyhow!("{e}"))? else {
            return Err(outputs("the graph has not one output".into()));
        };
        let fact = graph.outlet_fact(outlet).map_err(|e| anyhow!("{e}"))?;
        let scores = fact.shape.iter().last().and_then(|n| n.to_i64().ok());
        if graph.outlet_label(outlet) != Some(OUTPUT)
            || fact.rank() != 3
            || fact.datum_type != DatumType::F32
            || scores.is_some_and(|n| n != SCORES as i64)
        {
            return Err(outputs(format!("the output is {fact:?}")));
        }
        let graph = graph
            .into_optimized()
            .and_then(IntoRunnable::into_runnable)
            .map_err(|e| anyhow!("optimizing the model: {e}"))?;
        Ok(Self {
            graph,
            tokens,
            padding,
        })
    }

    /// The chance of each listed person to say each quotation of `window`, and last the chance that
    /// none of them does. `own` holds Graph's chances for the same people.
    pub fn chances(&self, window: &Scene, own: &[Vec<f64>]) -> Result<Vec<Vec<f64>>> {
        let (quotes, people) = (window.quotes.len(), window.roster.len());
        ensure!(window.ids.len() <= self.tokens, "the window is too long");
        ensure!(people <= MAX_ROSTER, "the window lists too many people");
        let mut ids = window.ids.clone();
        ids.resize(self.tokens, self.padding);
        let mut names = window.names.clone();
        names.resize(MAX_ROSTER, [0, 0]);
        let mut cue = vec![0.0_f32; quotes * MAX_ROSTER * 3];
        for (row, given) in cue
            .chunks_exact_mut(MAX_ROSTER * 3)
            .zip(window.cue.chunks_exact(people * 3))
        {
            for (cell, &on) in row.iter_mut().zip(given) {
                *cell = f32::from(u8::from(on));
            }
        }
        let filler = (vec![[0, 1]], vec![NO_MENTION], vec![0]);
        let (mentions, kind, linked) = if window.mentions.is_empty() {
            (&filler.0, &filler.1, &filler.2)
        } else {
            (&window.mentions, &window.kind, &window.linked)
        };
        let spans = |rows: &[[i64; 2]]| {
            let flat: Vec<i64> = rows.iter().flatten().copied().collect();
            Tensor::from_shape(&[1, rows.len(), 2], &flat)
        };
        let inputs: [Tensor; 7] = [
            Tensor::from_shape(&[1, self.tokens], &ids)?,
            spans(&window.quotes)?,
            spans(&names)?,
            spans(mentions)?,
            Tensor::from_shape(&[1, kind.len()], kind)?,
            Tensor::from_shape(&[1, linked.len()], linked)?,
            Tensor::from_shape(&[1, quotes, MAX_ROSTER, 3], &cue)?,
        ];
        let outputs = self
            .graph
            .run(inputs.into_iter().map(TValue::from).collect::<TVec<_>>())
            .map_err(|e| anyhow!("running the model: {e}"))?;
        let scores = outputs
            .first()
            .ok_or_else(|| anyhow!("the model returned nothing"))?
            .to_plain_array_view::<f32>()
            .map_err(|e| anyhow!("{e}"))?;
        ensure!(
            scores.shape() == [1, quotes, SCORES],
            "unexpected scores {:?}",
            scores.shape()
        );
        ensure!(
            scores.iter().all(|score| score.is_finite()),
            "the model produced a non-finite score"
        );
        Ok(own
            .iter()
            .enumerate()
            .map(|(quote, own)| {
                let score = |place| f64::from(scores[[0, quote, place]]);
                let mut row: Vec<_> = own
                    .iter()
                    .enumerate()
                    .map(|(place, own)| score(place) + (TRUST * own).ln_1p())
                    .chain([score(MAX_ROSTER)])
                    .collect();
                super::softmax(&mut row);
                row
            })
            .collect())
    }
}
