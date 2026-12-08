//! The tract runtime for a verified export.

use super::manifest::{
    NarrativeManifest, INPUT_NAMES, NER_LABEL_NAMES, NOMINAL_LABEL_NAMES, OUTPUT_NAMES,
};
use super::window::{self, LabelOrder, WindowOutputs};
use super::{
    analyze_with, NarrativeAnalysis, NarrativeModelError, NarrativeWindow, SPAN_LIMIT, TEXT_LIMIT,
};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use tokenizers::Tokenizer;
use tract_onnx::prelude::{
    tvec, DatumType, Framework, InferenceModelExt, IntoRunnable, TValue, TVec, Tensor, TypedModel,
    TypedRunnableModel,
};

const OUTPUT_ELEMENTS_LIMIT: usize = 16 * 1024 * 1024;

type Failure = NarrativeModelError;

/// A verified narrative-model export. Load once and reuse across documents;
/// calls take `&self` and may run concurrently.
pub struct NarrativeModel {
    manifest: NarrativeManifest,
    tokenizer: Tokenizer,
    network: Arc<TypedRunnableModel>,
    input_names: Vec<String>,
    output_index: [usize; 4],
    entity_order: Vec<usize>,
    nominal_order: Vec<usize>,
}

impl std::fmt::Debug for NarrativeModel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NarrativeModel")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

impl NarrativeModel {
    /// Load `manifest.json`, `model.onnx` and `tokenizer.json` from an export
    /// directory, checking both artifacts against the manifest's digests.
    pub fn load(directory: impl AsRef<Path>) -> Result<Self, Failure> {
        let directory = directory.as_ref();
        let manifest = read_file(&directory.join("manifest.json"), 16 * 1024)?;
        let manifest = NarrativeManifest::from_json(&manifest)?;
        let model = read_file(&directory.join("model.onnx"), 1024 * 1024 * 1024)?;
        let tokenizer = read_file(&directory.join("tokenizer.json"), 64 * 1024 * 1024)?;
        Self::from_bytes(manifest, &model, &tokenizer)
    }

    /// Build from artifact bytes the host already holds (for example on wasm).
    pub fn from_bytes(
        manifest: NarrativeManifest,
        model: &[u8],
        tokenizer: &[u8],
    ) -> Result<Self, Failure> {
        manifest.verify(model, tokenizer)?;
        let tokenizer = Tokenizer::from_bytes(tokenizer)
            .map_err(|_| Failure::incompatible("tokenizer_invalid"))?;
        if tokenizer.get_padding().is_some()
            || tokenizer.get_truncation().is_some()
            || tokenizer.id_to_token(manifest.padding_token_id).is_none()
        {
            return Err(Failure::incompatible("model_profile_tokenizer_settings"));
        }
        let mut reader = model;
        let typed = tract_onnx::onnx()
            .model_for_read(&mut reader)
            .and_then(|model| model.into_optimized())
            .map_err(|_| Failure::incompatible("model_load_failed"))?;
        let (input_names, output_index) = validate_graph(&typed)?;
        let network = typed
            .into_runnable()
            .map_err(|_| Failure::incompatible("model_load_failed"))?;
        Ok(Self {
            entity_order: manifest.entity_order(),
            nominal_order: manifest.nominal_order(),
            manifest,
            tokenizer,
            network,
            input_names,
            output_index,
        })
    }

    pub fn manifest(&self) -> &NarrativeManifest {
        &self.manifest
    }

    /// Run the model over every window of `text`. `mentions` and `quotes` are
    /// byte spans sorted by `(start, end)`; the antecedent head scores mentions
    /// in that order. This is the raw interface under [`Self::analyze`].
    pub fn windows(
        &self,
        text: &str,
        mentions: &[(usize, usize)],
        quotes: &[(usize, usize)],
    ) -> Result<Vec<NarrativeWindow>, Failure> {
        if text.len() > TEXT_LIMIT {
            return Err(Failure::execution("model_text_limit"));
        }
        validate_spans(text, mentions, "narrative_mention_spans")?;
        validate_spans(text, quotes, "narrative_quote_spans")?;
        let tokens = window::tokenize(&self.tokenizer, text)?;
        let plans = window::plan_windows(&tokens, mentions, quotes, self.manifest.window())?;
        let order = LabelOrder {
            entity: &self.entity_order,
            nominal: &self.nominal_order,
        };
        let mut windows = Vec::with_capacity(plans.len());
        for plan in &plans {
            let inputs = window::window_inputs(&tokens, plan);
            let length = inputs.ids.len();
            if length > self.manifest.max_tokens {
                return Err(Failure::execution("model_profile_token_limit"));
            }
            let (m, q) = (inputs.mention_starts.len(), inputs.quote_starts.len());
            let tensor = |shape: &[usize], data: &[i64]| {
                Tensor::from_shape(shape, data)
                    .map_err(|_| Failure::execution("onnx_execution_failed"))
            };
            let mut values: TVec<TValue> = tvec!();
            for name in &self.input_names {
                let value = match name.as_str() {
                    "input_ids" => tensor(&[1, length], &inputs.ids)?,
                    "attention_mask" => tensor(&[1, length], &vec![1i64; length])?,
                    "mention_starts" => tensor(&[m], &inputs.mention_starts)?,
                    "mention_ends" => tensor(&[m], &inputs.mention_ends)?,
                    "quote_starts" => tensor(&[q], &inputs.quote_starts)?,
                    "quote_ends" => tensor(&[q], &inputs.quote_ends)?,
                    _ => return Err(Failure::incompatible("model_profile_inputs")),
                };
                values.push(value.into());
            }
            let outputs = self
                .network
                .run(values)
                .map_err(|_| Failure::execution("onnx_execution_failed"))?;
            let extract = |head: usize, expected: &[usize]| -> Result<Vec<f32>, Failure> {
                let view = outputs[self.output_index[head]]
                    .to_plain_array_view::<f32>()
                    .map_err(|_| Failure::incompatible("model_output_not_float32"))?;
                if view.shape() != expected
                    || view.len() > OUTPUT_ELEMENTS_LIMIT
                    || view.iter().any(|value| !value.is_finite())
                {
                    return Err(Failure::incompatible("model_output_shape"));
                }
                Ok(view.iter().copied().collect())
            };
            let entity = extract(0, &[1, length, NER_LABEL_NAMES.len()])?;
            let nominal = extract(1, &[1, length, NOMINAL_LABEL_NAMES.len()])?;
            let antecedent = extract(2, &[m, m])?;
            let speaker = extract(3, &[q, m + 1])?;
            windows.push(window::decode_window(
                text,
                &tokens,
                plan,
                &order,
                WindowOutputs {
                    entity: &entity,
                    nominal: &nominal,
                    antecedent: &antecedent,
                    speaker: &speaker,
                },
            ));
        }
        Ok(windows)
    }

    /// Person mentions, coreference clusters and a speaker for every quotation
    /// byte span in `quotes` (any order; results keep it).
    pub fn analyze(
        &self,
        text: &str,
        quotes: &[(usize, usize)],
    ) -> Result<NarrativeAnalysis, Failure> {
        analyze_with(text, quotes, |text, mentions, quotes| {
            self.windows(text, mentions, quotes)
        })
    }
}

fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>, Failure> {
    let file = File::open(path).map_err(|_| Failure::unavailable("model_file_missing"))?;
    let info = file
        .metadata()
        .map_err(|_| Failure::unavailable("model_file_missing"))?;
    if !info.is_file() || info.len() > limit {
        return Err(Failure::incompatible("model_file_size_or_type"));
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::unavailable("model_file_unreadable"))?;
    if bytes.len() as u64 > limit {
        return Err(Failure::incompatible("model_file_size_or_type"));
    }
    Ok(bytes)
}

/// Check the graph declares exactly the profile's inputs and outputs; returns
/// the inputs in graph order and, per head, its output position.
fn validate_graph(model: &TypedModel) -> Result<(Vec<String>, [usize; 4]), Failure> {
    let input_names: Vec<String> = model
        .inputs
        .iter()
        .map(|outlet| model.node(outlet.node).name.clone())
        .collect();
    let unique = input_names
        .iter()
        .all(|name| input_names.iter().filter(|other| *other == name).count() == 1);
    if !unique
        || input_names.len() != INPUT_NAMES.len()
        || !INPUT_NAMES
            .iter()
            .all(|name| input_names.iter().any(|n| n == name))
    {
        return Err(Failure::incompatible("model_profile_inputs"));
    }
    for (index, name) in input_names.iter().enumerate() {
        let rank = if name.ends_with("_starts") || name.ends_with("_ends") {
            1
        } else {
            2
        };
        let fact = model
            .input_fact(index)
            .map_err(|_| Failure::incompatible("model_profile_input_tensor"))?;
        if fact.datum_type != DatumType::I64
            || fact.shape.rank() != rank
            || fact
                .shape
                .iter()
                .any(|dim| dim.as_i64().is_some_and(|n| n <= 0))
        {
            return Err(Failure::incompatible("model_profile_input_tensor"));
        }
    }
    if model.outputs.len() != OUTPUT_NAMES.len() {
        return Err(Failure::incompatible("model_profile_outputs"));
    }
    let output_names: Vec<String> = model
        .outputs
        .iter()
        .map(|outlet| {
            model
                .outlet_label(*outlet)
                .map_or_else(|| model.node(outlet.node).name.clone(), str::to_string)
        })
        .collect();
    // Outputs are located by name; an export without names keeps profile order.
    let named = OUTPUT_NAMES
        .iter()
        .all(|name| output_names.iter().any(|actual| actual == name));
    let mut output_index = [0, 1, 2, 3];
    if named {
        for (head, name) in OUTPUT_NAMES.iter().enumerate() {
            output_index[head] = output_names
                .iter()
                .position(|actual| actual == name)
                .expect("checked above");
        }
    }
    let ranks = [3, 3, 2, 2];
    for (head, &position) in output_index.iter().enumerate() {
        let fact = model
            .output_fact(position)
            .map_err(|_| Failure::incompatible("model_profile_output_tensor"))?;
        let last = match head {
            0 => Some(NER_LABEL_NAMES.len() as i64),
            1 => Some(NOMINAL_LABEL_NAMES.len() as i64),
            _ => None,
        };
        if fact.datum_type != DatumType::F32
            || fact.shape.rank() != ranks[head]
            || last.is_some_and(|n| fact.shape.iter().last().and_then(|d| d.as_i64()) != Some(n))
        {
            return Err(Failure::incompatible("model_profile_output_shape"));
        }
    }
    Ok((input_names, output_index))
}

fn validate_spans(text: &str, spans: &[(usize, usize)], code: &str) -> Result<(), Failure> {
    if spans.len() > SPAN_LIMIT {
        return Err(Failure::execution("narrative_span_limit"));
    }
    let mut previous = (0usize, 0usize);
    for &(start, end) in spans {
        if start >= end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
            || (start, end) < previous
        {
            return Err(Failure::execution(code));
        }
        previous = (start, end);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_validation_rejects_unsorted_empty_and_split_character_spans() {
        let text = "Ané met Bo";
        assert!(validate_spans(text, &[(0, 4), (9, 11)], "x").is_ok());
        assert!(validate_spans(text, &[(9, 11), (0, 4)], "x").is_err());
        assert!(validate_spans(text, &[(2, 2)], "x").is_err());
        assert!(validate_spans(text, &[(0, 3)], "x").is_err());
        assert!(validate_spans(text, &[(0, 12)], "x").is_err());
    }
}
