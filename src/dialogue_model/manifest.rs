//! The manifest a dialogue model ships with. It binds the model and tokenizer bytes to the profile
//! the runtime implements and says how to weigh the network with Graph's own reading.

use super::network::INPUTS;
use crate::joint::runtime::{MAX_ROSTER, PAD_ID};
use crate::narrative_model::{
    is_digest, sha256_hex, valid_artifact_lengths, NarrativeModelError, MANIFEST_BYTES_LIMIT,
};
use serde::{Deserialize, Serialize};

const KIND: &str = "dialogue_model";
const PROFILE: &str = "dialogue_model_v1";
/// Tokens a window can hold.
const TOKENS: std::ops::RangeInclusive<usize> = 256..=2048;
/// Tokens of a window that are not its own stretch of text: the cast list and some text around it.
const MARGIN_TOKENS: usize = 160;
/// The largest weight of a logarithm of a chance.
const WEIGHT_LIMIT: f64 = 100.0;

/// How the network's chances are weighed with Graph's. A person scores `model` times the logarithm
/// of the network's chance plus `graph` times the logarithm of Graph's; that it is nobody listed
/// scores `model` times the logarithm of the network's chance plus `nobody`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JoinWeights {
    pub model: f64,
    pub graph: f64,
    pub nobody: f64,
}

/// The `manifest.json` of a dialogue model. [`DialogueManifest::from_json`] accepts only values
/// this runtime supports, and unknown fields are rejected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[non_exhaustive]
pub struct DialogueManifest {
    /// Manifest format version; `1`.
    pub schema_version: u32,
    /// Export kind; `"dialogue_model"`.
    pub kind: String,
    /// Model profile; `"dialogue_model_v1"`.
    pub profile: String,
    /// Lowercase hex SHA-256 of `model.onnx`.
    pub model_sha256: String,
    /// Lowercase hex SHA-256 of `tokenizer.json`.
    pub tokenizer_sha256: String,
    /// Token length of the graph's fixed input axis.
    pub max_tokens: usize,
    /// Tokens from the start of one window's own stretch of text to the next.
    pub stride: usize,
    /// The most people a window can list; `24`.
    pub roster_slots: usize,
    /// Id of the special token of `tokenizer.json` that fills up a window.
    pub padding_token_id: i64,
    /// The graph's input names, in order.
    pub inputs: Vec<String>,
    /// How the network and Graph are weighed.
    pub weights: JoinWeights,
    /// The least joined chance at which a speaker is named.
    pub threshold: f64,
}

impl DialogueManifest {
    /// A manifest for the given artifact bytes. It pads with ModernBERT's `50283`; set
    /// `padding_token_id` for another vocabulary.
    pub fn for_artifacts(
        model: &[u8],
        tokenizer: &[u8],
        [max_tokens, stride]: [usize; 2],
        weights: JoinWeights,
        threshold: f64,
    ) -> Self {
        Self {
            schema_version: 1,
            kind: KIND.into(),
            profile: PROFILE.into(),
            model_sha256: sha256_hex(model),
            tokenizer_sha256: sha256_hex(tokenizer),
            max_tokens,
            stride,
            roster_slots: MAX_ROSTER,
            padding_token_id: PAD_ID,
            inputs: INPUTS.map(|(name, ..)| name.to_string()).to_vec(),
            weights,
            threshold,
        }
    }

    /// Parse and validate a manifest; every failure is `incompatible`.
    pub fn from_json(bytes: &[u8]) -> Result<Self, NarrativeModelError> {
        if bytes.is_empty() || bytes.len() > MANIFEST_BYTES_LIMIT {
            return Err(NarrativeModelError::incompatible("dialogue_manifest_size"));
        }
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|_| NarrativeModelError::incompatible("dialogue_manifest_invalid"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// The manifest as pretty-printed JSON, after validating it.
    pub fn to_json(&self) -> Result<String, NarrativeModelError> {
        self.validate()?;
        serde_json::to_string_pretty(self)
            .map_err(|_| NarrativeModelError::incompatible("dialogue_manifest_invalid"))
    }

    /// Check every field against the profile this runtime implements.
    pub fn validate(&self) -> Result<(), NarrativeModelError> {
        let JoinWeights {
            model,
            graph,
            nobody,
        } = self.weights;
        let checks = [
            (self.schema_version == 1, "dialogue_manifest_version"),
            (self.kind == KIND, "dialogue_manifest_kind"),
            (self.profile == PROFILE, "dialogue_manifest_profile"),
            (
                is_digest(&self.model_sha256) && is_digest(&self.tokenizer_sha256),
                "dialogue_manifest_digest",
            ),
            (
                TOKENS.contains(&self.max_tokens)
                    && (1..=self.max_tokens - MARGIN_TOKENS).contains(&self.stride),
                "dialogue_manifest_window",
            ),
            (
                self.roster_slots == MAX_ROSTER,
                "dialogue_manifest_roster_slots",
            ),
            (
                u32::try_from(self.padding_token_id).is_ok(),
                "dialogue_manifest_padding",
            ),
            (
                self.inputs.iter().eq(INPUTS.iter().map(|(name, ..)| name)),
                "dialogue_manifest_inputs",
            ),
            (
                [model, graph, nobody]
                    .iter()
                    .all(|weight| weight.abs() <= WEIGHT_LIMIT),
                "dialogue_manifest_weights",
            ),
            (
                (0.0..=1.0).contains(&self.threshold),
                "dialogue_manifest_threshold",
            ),
        ];
        match checks.into_iter().find(|(holds, _)| !holds) {
            Some((_, code)) => Err(NarrativeModelError::incompatible(code)),
            None => Ok(()),
        }
    }

    /// Check the model and tokenizer bytes against the recorded digests.
    pub fn verify(&self, model: &[u8], tokenizer: &[u8]) -> Result<(), NarrativeModelError> {
        let code = if !valid_artifact_lengths(model.len(), tokenizer.len()) {
            "model_file_size_or_type"
        } else if sha256_hex(model) != self.model_sha256 {
            "dialogue_model_digest"
        } else if sha256_hex(tokenizer) != self.tokenizer_sha256 {
            "dialogue_tokenizer_digest"
        } else {
            return Ok(());
        };
        Err(NarrativeModelError::incompatible(code))
    }
}
