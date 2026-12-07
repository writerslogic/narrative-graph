//! Optional neural person mentions, coreference and quotation speakers from a
//! local `narrative_multitask_v1` export (entity, nominal-mention, antecedent
//! and speaker heads over one encoder).
//!
//! [`NarrativeModel::analyze`] runs two encoder passes per text: the first
//! collects proper and nominal person mentions from the token heads, the second
//! scores antecedents over those mentions plus third-person pronouns and scores
//! a speaker for every quotation. Antecedent links are decoded greedily inside
//! each window, clusters sharing an identical proper-name surface merge across
//! windows, and a final pass runs the antecedent head over the distinct proper
//! surfaces so aliases of one character ("Elizabeth", "Miss Bennet") merge.

mod manifest;
mod window;

pub use manifest::{
    NarrativeFailureKind, NarrativeManifest, NarrativeModelError, DEFAULT_WINDOW_TOKENS,
};
pub use window::{EntitySpan, NarrativeWindow, WINDOW_SPAN_LIMIT};

use manifest::{INPUT_NAMES, NER_LABEL_NAMES, NOMINAL_LABEL_NAMES, OUTPUT_NAMES};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use tokenizers::Tokenizer;
use tract_onnx::prelude::{
    tvec, DatumType, Framework, InferenceModelExt, IntoRunnable, TValue, TVec, Tensor, TypedModel,
    TypedRunnableModel,
};
use window::{LabelOrder, WindowOutputs};

/// Longest text one call accepts.
pub const TEXT_LIMIT: usize = 1024 * 1024;
/// Most mention candidates or quotations one call accepts.
pub const SPAN_LIMIT: usize = 10_000;
/// Probability the alias pass needs before two proper surfaces merge into one
/// character; below it the surfaces stay separate clusters.
pub const ALIAS_MIN_CONFIDENCE: f64 = 0.5;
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

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum NarrativeMentionKind {
    Proper,
    Nominal,
    Pronoun,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NarrativeMention {
    pub start: usize,
    pub end: usize,
    pub kind: NarrativeMentionKind,
    /// Index into [`NarrativeAnalysis::cluster_names`].
    pub cluster: usize,
    /// The mention the model linked this one to, if any.
    pub antecedent: Option<usize>,
    /// Softmax probability of the chosen antecedent (or of "no antecedent").
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NarrativeQuote {
    pub start: usize,
    pub end: usize,
    /// Index into [`NarrativeAnalysis::mentions`] of the chosen speaker mention.
    pub speaker: Option<usize>,
    /// Softmax probability of the chosen speaker (or of "speaker outside the window").
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NarrativeAnalysis {
    /// Every entity span the entity head produced (all labels), in text order.
    pub entities: Vec<EntitySpan>,
    /// Mention candidates in `(start, end)` order.
    pub mentions: Vec<NarrativeMention>,
    /// One entry per requested quotation, in the caller's order.
    pub quotes: Vec<NarrativeQuote>,
    /// The most frequent proper-name surface of each cluster, else its most
    /// frequent nominal surface; `None` for a cluster of pronouns only.
    pub cluster_names: Vec<Option<String>>,
    pub windows: usize,
}

impl NarrativeAnalysis {
    pub fn mention_name(&self, mention: usize) -> Option<&str> {
        self.cluster_names[self.mentions[mention].cluster].as_deref()
    }

    pub fn speaker_name(&self, quote: usize) -> Option<&str> {
        self.quotes[quote]
            .speaker
            .and_then(|mention| self.mention_name(mention))
    }
}

/// Third-person pronouns scored as mention candidates: the inventory the model
/// was trained to link.
const PRONOUNS: &[&str] = &[
    "he",
    "him",
    "his",
    "she",
    "her",
    "they",
    "them",
    "their",
    "himself",
    "hers",
    "herself",
    "theirs",
    "themselves",
];

fn is_word_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    c.is_alphanumeric()
        || matches!(
            c,
            '\u{300}'..='\u{36f}'
                | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}'
                | '\u{20d0}'..='\u{20ff}'
                | '\u{fe20}'..='\u{fe2f}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{203f}'
                | '\u{2040}'
                | '\u{2054}'
                | '\u{fe33}'
                | '\u{fe34}'
                | '\u{fe4d}'..='\u{fe4f}'
                | '\u{ff3f}'
        )
}

/// Byte spans of whole-word, case-insensitive pronoun occurrences in text order.
fn pronoun_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, ch) in text.char_indices().chain([(text.len(), ' ')]) {
        match (is_word_char(ch), start) {
            (true, None) => start = Some(index),
            (false, Some(s)) => {
                let word = &text[s..index];
                if PRONOUNS
                    .iter()
                    .any(|pronoun| word.eq_ignore_ascii_case(pronoun))
                {
                    spans.push((s, index));
                }
                start = None;
            }
            _ => {}
        }
    }
    spans
}

fn analyze_with(
    text: &str,
    quotes: &[(usize, usize)],
    mut run: impl FnMut(
        &str,
        &[(usize, usize)],
        &[(usize, usize)],
    ) -> Result<Vec<NarrativeWindow>, Failure>,
) -> Result<NarrativeAnalysis, Failure> {
    let mut order: Vec<usize> = (0..quotes.len()).collect();
    order.sort_by_key(|&index| quotes[index]);
    let sorted_quotes: Vec<_> = order.iter().map(|&index| quotes[index]).collect();

    let first = run(text, &[], &[])?;
    let mut entities = Vec::new();
    let mut candidates: Vec<(usize, usize, NarrativeMentionKind)> = Vec::new();
    for window in &first {
        for entity in &window.entities {
            if entity.1 == "PER" {
                candidates.push((entity.2, entity.3, NarrativeMentionKind::Proper));
            }
            entities.push(entity.clone());
        }
        candidates.extend(
            window
                .nominals
                .iter()
                .map(|&(start, end)| (start, end, NarrativeMentionKind::Nominal)),
        );
    }
    candidates.extend(
        pronoun_spans(text)
            .into_iter()
            .map(|(start, end)| (start, end, NarrativeMentionKind::Pronoun)),
    );
    candidates.sort_unstable();
    candidates.dedup_by_key(|candidate| (candidate.0, candidate.1));
    if candidates.len() > SPAN_LIMIT {
        return Err(Failure::execution("narrative_span_limit"));
    }
    let spans: Vec<(usize, usize)> = candidates
        .iter()
        .map(|candidate| (candidate.0, candidate.1))
        .collect();
    let second = run(text, &spans, &sorted_quotes)?;

    let mut mentions: Vec<NarrativeMention> = candidates
        .iter()
        .map(|&(start, end, kind)| NarrativeMention {
            start,
            end,
            kind,
            cluster: 0,
            antecedent: None,
            confidence: 1.0,
        })
        .collect();
    let mut quote_results: Vec<NarrativeQuote> = sorted_quotes
        .iter()
        .map(|&(start, end)| NarrativeQuote {
            start,
            end,
            speaker: None,
            confidence: 1.0,
        })
        .collect();
    // Overlapping windows score a mention twice; the decision from the window
    // with more left context wins, and a quote keeps the window it sits most
    // centrally in.
    type Choice = Option<(usize, Option<usize>, f64)>;
    let mut mention_choice: Vec<Choice> = vec![None; mentions.len()];
    let mut quote_choice: Vec<Choice> = vec![None; sorted_quotes.len()];
    for window in &second {
        for (local, &global) in window.mentions.iter().enumerate() {
            let row = &window.antecedents[local];
            let (column, probability) = argmax_probability(&row[..=local], |_| true);
            let context = spans[global].0.saturating_sub(window.start);
            if mention_choice[global].map_or(true, |(best, _, _)| context >= best) {
                let antecedent = (column > 0).then(|| window.mentions[column - 1]);
                mention_choice[global] = Some((context, antecedent, probability));
            }
        }
        for (local, &global) in window.quotes.iter().enumerate() {
            let (quote_start, quote_end) = sorted_quotes[global];
            let outside = |column: usize| {
                let (start, end) = spans[window.mentions[column - 1]];
                !(start >= quote_start && end <= quote_end)
            };
            let (column, probability) = argmax_probability(&window.speakers[local], outside);
            let centrality = quote_start
                .saturating_sub(window.start)
                .min(window.end.saturating_sub(quote_end));
            if quote_choice[global].map_or(true, |(best, _, _)| centrality >= best) {
                let speaker = (column > 0).then(|| window.mentions[column - 1]);
                quote_choice[global] = Some((centrality, speaker, probability));
            }
        }
    }
    let mut parent: Vec<usize> = (0..mentions.len()).collect();
    for (global, choice) in mention_choice.into_iter().enumerate() {
        if let Some((_, antecedent, probability)) = choice {
            mentions[global].antecedent = antecedent;
            mentions[global].confidence = probability;
            if let Some(antecedent) = antecedent {
                union(&mut parent, global, antecedent);
            }
        }
    }
    for (global, choice) in quote_choice.into_iter().enumerate() {
        if let Some((_, speaker, probability)) = choice {
            quote_results[global].speaker = speaker;
            quote_results[global].confidence = probability;
        }
    }
    // Identical proper-name surfaces name one character across windows.
    let mut first_by_surface: HashMap<&str, usize> = HashMap::new();
    for (index, mention) in mentions.iter().enumerate() {
        if mention.kind == NarrativeMentionKind::Proper {
            let surface = text[mention.start..mention.end].trim();
            match first_by_surface.get(surface) {
                Some(&first) => union(&mut parent, index, first),
                None => {
                    first_by_surface.insert(surface, index);
                }
            }
        }
    }
    // Alias pass: the antecedent head over the distinct proper surfaces listed in
    // first-appearance order ("Elizabeth . Miss Bennet . Mr. Darcy"); a confident
    // link merges the two surfaces' clusters.
    let mut distinct: Vec<&str> = first_by_surface.keys().copied().collect();
    distinct.sort_by_key(|surface| first_by_surface[surface]);
    if distinct.len() >= 2 {
        let mut alias_text = String::new();
        let mut alias_spans = Vec::with_capacity(distinct.len());
        for (index, surface) in distinct.iter().enumerate() {
            if index > 0 {
                alias_text.push_str(" . ");
            }
            let start = alias_text.len();
            alias_text.push_str(surface);
            alias_spans.push((start, alias_text.len()));
        }
        for window in &run(&alias_text, &alias_spans, &[])? {
            for (local, &global) in window.mentions.iter().enumerate() {
                let row = &window.antecedents[local];
                let (column, probability) = argmax_probability(&row[..=local], |_| true);
                if column > 0 && probability >= ALIAS_MIN_CONFIDENCE {
                    let other = window.mentions[column - 1];
                    union(
                        &mut parent,
                        first_by_surface[distinct[global]],
                        first_by_surface[distinct[other]],
                    );
                }
            }
        }
    }
    // A cluster is named by its most frequent proper surface, or, for a character
    // the text never names ("the old man"), by its most frequent nominal surface.
    let mut cluster_of_root: HashMap<usize, usize> = HashMap::new();
    let mut surfaces: Vec<HashMap<&str, (bool, usize, usize)>> = Vec::new();
    for index in 0..mentions.len() {
        let root = find(&mut parent, index);
        let next = cluster_of_root.len();
        let cluster = *cluster_of_root.entry(root).or_insert(next);
        if cluster == surfaces.len() {
            surfaces.push(HashMap::new());
        }
        mentions[index].cluster = cluster;
        if mentions[index].kind != NarrativeMentionKind::Pronoun {
            let proper = mentions[index].kind == NarrativeMentionKind::Proper;
            let surface = text[mentions[index].start..mentions[index].end].trim();
            let entry = surfaces[cluster]
                .entry(surface)
                .or_insert((proper, 0, index));
            entry.0 |= proper;
            entry.1 += 1;
        }
    }
    let cluster_names = surfaces
        .iter()
        .map(|counts| {
            counts
                .iter()
                .max_by(|a, b| {
                    (a.1 .0, a.1 .1, a.0.len(), std::cmp::Reverse(a.1 .2)).cmp(&(
                        b.1 .0,
                        b.1 .1,
                        b.0.len(),
                        std::cmp::Reverse(b.1 .2),
                    ))
                })
                .map(|(surface, _)| (*surface).to_string())
        })
        .collect();
    let mut quotes_out: Vec<Option<NarrativeQuote>> = vec![None; quotes.len()];
    for (sorted_index, &original) in order.iter().enumerate() {
        quotes_out[original] = Some(quote_results[sorted_index].clone());
    }
    Ok(NarrativeAnalysis {
        entities,
        mentions,
        quotes: quotes_out
            .into_iter()
            .map(|quote| quote.expect("every quote scored"))
            .collect(),
        cluster_names,
        windows: second.len(),
    })
}

/// The best valid column and its softmax probability among the valid columns.
/// Column 0 is always valid, so the result is never empty.
fn argmax_probability(scores: &[f32], valid: impl Fn(usize) -> bool) -> (usize, f64) {
    let mut best = (0usize, f64::NEG_INFINITY);
    let mut valid_scores = Vec::with_capacity(scores.len());
    for (column, &score) in scores.iter().enumerate() {
        if column == 0 || valid(column) {
            let score = f64::from(score);
            valid_scores.push(score);
            if score > best.1 {
                best = (column, score);
            }
        }
    }
    let total: f64 = valid_scores
        .iter()
        .map(|score| (score - best.1).exp())
        .sum();
    (best.0, if total > 0.0 { 1.0 / total } else { 0.0 })
}

fn find(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    parent[ra.max(rb)] = ra.min(rb);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scripted model: pass one (no mentions) reports the given entity and
    /// nominal spans; pass two links every non-proper mention to the latest
    /// proper mention before it in the same window and names the latest proper
    /// mention before each quote as its speaker.
    struct Scripted {
        entities: Vec<EntitySpan>,
        nominals: Vec<(usize, usize)>,
        /// Byte boundaries that split the text into windows.
        splits: Vec<usize>,
    }

    impl Scripted {
        fn run(
            &self,
            text: &str,
            request_mentions: &[(usize, usize)],
            request_quotes: &[(usize, usize)],
        ) -> Result<Vec<NarrativeWindow>, Failure> {
            let mut bounds = vec![0];
            bounds.extend(self.splits.iter().map(|split| (*split).min(text.len())));
            bounds.push(text.len());
            Ok(bounds
                .windows(2)
                .map(|pair| {
                    let (start, end) = (pair[0], pair[1]);
                    let inside = |spans: &[(usize, usize)]| -> Vec<usize> {
                        spans
                            .iter()
                            .enumerate()
                            .filter(|&(_, &(s, e))| s >= start && e <= end)
                            .map(|(index, _)| index)
                            .collect()
                    };
                    let mentions = inside(request_mentions);
                    let quotes = inside(request_quotes);
                    let proper = |index: usize| {
                        let (start, end) = request_mentions[index];
                        self.entities
                            .iter()
                            .any(|entity| entity.0 == text[start..end])
                    };
                    let antecedents = (0..mentions.len())
                        .map(|i| {
                            let mut row = vec![0.0; mentions.len() + 1];
                            if !proper(mentions[i]) {
                                if let Some(j) = (0..i).rev().find(|&j| proper(mentions[j])) {
                                    row[j + 1] = 4.0;
                                }
                            }
                            row
                        })
                        .collect();
                    let speakers = quotes
                        .iter()
                        .map(|&q| {
                            let mut row = vec![0.0; mentions.len() + 1];
                            let (qs, _) = request_quotes[q];
                            if let Some(j) = (0..mentions.len()).rev().find(|&j| {
                                request_mentions[mentions[j]].1 <= qs && proper(mentions[j])
                            }) {
                                row[j + 1] = 3.0;
                            }
                            row
                        })
                        .collect();
                    NarrativeWindow {
                        start,
                        end,
                        entities: self
                            .entities
                            .iter()
                            .filter(|entity| entity.2 >= start && entity.3 <= end)
                            .cloned()
                            .collect(),
                        nominals: self
                            .nominals
                            .iter()
                            .copied()
                            .filter(|&(s, e)| s >= start && e <= end)
                            .collect(),
                        mentions,
                        quotes,
                        antecedents,
                        speakers,
                    }
                })
                .collect())
        }

        fn analyze(&self, text: &str, quotes: &[(usize, usize)]) -> NarrativeAnalysis {
            analyze_with(text, quotes, |text, mentions, quotes| {
                self.run(text, mentions, quotes)
            })
            .unwrap()
        }
    }

    fn at(text: &str, needle: &str, occurrence: usize) -> (usize, usize) {
        let start = text
            .match_indices(needle)
            .nth(occurrence)
            .expect("needle present")
            .0;
        (start, start + needle.len())
    }

    #[test]
    fn mentions_cluster_through_antecedents_and_quotes_name_their_speaker() {
        let text = "Alice smiled at her mother. \"Come in,\" she said.";
        let alice = at(text, "Alice", 0);
        let mother = at(text, "her mother", 0);
        let quote = at(text, "\"Come in,\"", 0);
        let model = Scripted {
            entities: vec![("Alice".into(), "PER".into(), alice.0, alice.1)],
            nominals: vec![mother],
            splits: vec![],
        };
        let analysis = model.analyze(text, &[quote]);
        assert_eq!(analysis.windows, 1);
        let kinds: Vec<_> = analysis
            .mentions
            .iter()
            .map(|mention| (&text[mention.start..mention.end], mention.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Alice", NarrativeMentionKind::Proper),
                ("her", NarrativeMentionKind::Pronoun),
                ("her mother", NarrativeMentionKind::Nominal),
                ("she", NarrativeMentionKind::Pronoun),
            ]
        );
        assert!(analysis.mentions.iter().all(|mention| mention.cluster == 0));
        assert_eq!(analysis.mentions[3].antecedent, Some(0));
        assert!(analysis.mentions[3].confidence > 0.9);
        assert_eq!(analysis.cluster_names, [Some("Alice".to_string())]);
        assert_eq!(analysis.speaker_name(0), Some("Alice"));
        assert_eq!(analysis.quotes[0].speaker, Some(0));
    }

    #[test]
    fn identical_proper_surfaces_merge_clusters_across_windows_and_quote_order_is_kept() {
        let text =
            "Alice waved. Bob nodded. | Alice laughed and she left. \"Go,\" Bob said. \"Stay,\"";
        let split = text.find('|').unwrap();
        let alice1 = at(text, "Alice", 0);
        let bob1 = at(text, "Bob", 0);
        let alice2 = at(text, "Alice", 1);
        let bob2 = at(text, "Bob", 1);
        let go = at(text, "\"Go,\"", 0);
        let stay = at(text, "\"Stay,\"", 0);
        let per = |(start, end): (usize, usize)| {
            (text[start..end].to_string(), "PER".to_string(), start, end)
        };
        let model = Scripted {
            entities: vec![per(alice1), per(bob1), per(alice2), per(bob2)],
            nominals: vec![],
            splits: vec![split],
        };
        let analysis = model.analyze(text, &[stay, go]);
        assert_eq!(analysis.windows, 2);
        let cluster = |span: (usize, usize)| {
            analysis
                .mentions
                .iter()
                .find(|mention| (mention.start, mention.end) == span)
                .unwrap()
                .cluster
        };
        assert_eq!(cluster(alice1), cluster(alice2));
        assert_eq!(cluster(bob1), cluster(bob2));
        assert_ne!(cluster(alice1), cluster(bob1));
        assert_eq!(cluster(at(text, "she", 0)), cluster(alice2));
        assert_eq!(analysis.cluster_names.len(), 2);
        assert_eq!(analysis.speaker_name(1), Some("Alice"));
        assert_eq!(analysis.speaker_name(0), Some("Bob"));
        assert_eq!((analysis.quotes[0].start, analysis.quotes[0].end), stay);
    }

    #[test]
    fn argmax_probability_masks_columns_and_normalizes_over_valid_ones() {
        assert_eq!(argmax_probability(&[0.0], |_| true), (0, 1.0));
        let (column, probability) = argmax_probability(&[0.0, 5.0, 1.0], |column| column != 1);
        assert_eq!(column, 2);
        assert!((probability - 1.0 / (1.0 + (-1.0f64).exp())).abs() < 1e-12);
    }

    #[test]
    fn pronouns_match_whole_words_in_any_case() {
        let text = "He told HER, then himself; hero sheep they'd Them\u{301}";
        let found: Vec<_> = pronoun_spans(text)
            .into_iter()
            .map(|(start, end)| &text[start..end])
            .collect();
        assert_eq!(found, ["He", "HER", "himself", "they"]);
    }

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
