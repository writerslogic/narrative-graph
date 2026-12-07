//! The manifest a narrative-model export ships with, and the digest check that
//! binds the model and tokenizer bytes to it. Verification establishes which
//! artifact runs, not how accurate it is.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

pub(super) const NER_LABEL_NAMES: [&str; 9] = [
    "O", "B-MISC", "I-MISC", "B-PER", "I-PER", "B-ORG", "I-ORG", "B-LOC", "I-LOC",
];
pub(super) const NOMINAL_LABEL_NAMES: [&str; 3] = ["O", "B-NOM", "I-NOM"];
pub(super) const INPUT_NAMES: [&str; 6] = [
    "input_ids",
    "attention_mask",
    "mention_starts",
    "mention_ends",
    "quote_starts",
    "quote_ends",
];
pub(super) const OUTPUT_NAMES: [&str; 4] = [
    "entity_logits",
    "nominal_logits",
    "coref_scores",
    "attribution_scores",
];

/// Content tokens per window when the manifest carries no `windowTokens`: the
/// window the first exports trained with.
pub const DEFAULT_WINDOW_TOKENS: usize = 400;
const MODEL_BYTES_LIMIT: usize = 1024 * 1024 * 1024;
const TOKENIZER_BYTES_LIMIT: usize = 64 * 1024 * 1024;
const MANIFEST_BYTES_LIMIT: usize = 16 * 1024;

/// Why a narrative-model call produced no result. `code` is a stable,
/// machine-readable reason; callers report the result as unassessed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NarrativeModelError {
    pub kind: NarrativeFailureKind,
    pub code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NarrativeFailureKind {
    /// No model, or a missing artifact file.
    Unavailable,
    /// The artifacts do not match the manifest or the supported profile.
    Incompatible,
    /// The request exceeded a limit or the runtime failed.
    Execution,
}

impl NarrativeModelError {
    pub fn unavailable(code: &str) -> Self {
        Self {
            kind: NarrativeFailureKind::Unavailable,
            code: code.into(),
        }
    }
    pub fn incompatible(code: &str) -> Self {
        Self {
            kind: NarrativeFailureKind::Incompatible,
            code: code.into(),
        }
    }
    pub fn execution(code: &str) -> Self {
        Self {
            kind: NarrativeFailureKind::Execution,
            code: code.into(),
        }
    }
}

impl std::fmt::Display for NarrativeModelError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.code)
    }
}

impl std::error::Error for NarrativeModelError {}

/// `manifest.json` of a `narrative_multitask_v1` export. The model has six int64
/// inputs and four float outputs over one window wrapped in `[CLS]`/`[SEP]`
/// (or `<s>`/`</s>`): entity and nominal token logits, an antecedent matrix over
/// the window's mention candidates, and a speaker matrix over its quotations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NarrativeManifest {
    pub schema_version: u32,
    /// Always `narrative_multitask`.
    pub kind: String,
    /// Always `narrative_multitask_v1`.
    pub profile: String,
    pub model_sha256: String,
    pub tokenizer_sha256: String,
    pub max_tokens: usize,
    pub padding_token_id: u32,
    /// Entity-head labels in source-logit order: a permutation of the 9-label BIO set.
    pub labels: Vec<String>,
    /// Nominal-head labels in source-logit order (`O`, `B-NOM`, `I-NOM`).
    pub nominal_labels: Vec<String>,
    /// Content tokens per window (the training window); defaults to 400.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_tokens: Option<usize>,
}

fn permutation_of(labels: &[String], canonical: &[&str]) -> bool {
    labels.len() == canonical.len()
        && labels.iter().all(|label| {
            label.len() <= 32
                && canonical.contains(&label.as_str())
                && labels.iter().filter(|other| *other == label).count() == 1
        })
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl NarrativeManifest {
    pub fn from_json(bytes: &[u8]) -> Result<Self, NarrativeModelError> {
        if bytes.is_empty() || bytes.len() > MANIFEST_BYTES_LIMIT {
            return Err(NarrativeModelError::incompatible("model_manifest_size"));
        }
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|_| NarrativeModelError::incompatible("model_manifest_invalid"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), NarrativeModelError> {
        if self.schema_version != 1 {
            return Err(NarrativeModelError::incompatible("model_manifest_version"));
        }
        if self.kind != "narrative_multitask" || self.profile != "narrative_multitask_v1" {
            return Err(NarrativeModelError::incompatible("model_profile_kind"));
        }
        if self.max_tokens == 0 || self.max_tokens > 4096 {
            return Err(NarrativeModelError::incompatible(
                "model_profile_token_limit",
            ));
        }
        if !is_digest(&self.model_sha256) || !is_digest(&self.tokenizer_sha256) {
            return Err(NarrativeModelError::incompatible(
                "model_manifest_digest_format",
            ));
        }
        if !permutation_of(&self.labels, &NER_LABEL_NAMES)
            || !permutation_of(&self.nominal_labels, &NOMINAL_LABEL_NAMES)
        {
            return Err(NarrativeModelError::incompatible("model_profile_labels"));
        }
        if self
            .window_tokens
            .is_some_and(|window| window == 0 || window + 2 > self.max_tokens)
        {
            return Err(NarrativeModelError::incompatible("model_profile_window"));
        }
        Ok(())
    }

    pub fn window(&self) -> usize {
        self.window_tokens.unwrap_or(DEFAULT_WINDOW_TOKENS)
    }

    /// Check both artifacts against the pinned digests.
    pub(super) fn verify(&self, model: &[u8], tokenizer: &[u8]) -> Result<(), NarrativeModelError> {
        self.validate()?;
        if model.is_empty()
            || model.len() > MODEL_BYTES_LIMIT
            || tokenizer.is_empty()
            || tokenizer.len() > TOKENIZER_BYTES_LIMIT
        {
            return Err(NarrativeModelError::incompatible("model_file_size_or_type"));
        }
        if sha256_hex(model) != self.model_sha256 {
            return Err(NarrativeModelError::incompatible("model_digest_mismatch"));
        }
        if sha256_hex(tokenizer) != self.tokenizer_sha256 {
            return Err(NarrativeModelError::incompatible(
                "tokenizer_digest_mismatch",
            ));
        }
        Ok(())
    }

    /// For each canonical label, the source-logit column that holds it.
    pub(super) fn entity_order(&self) -> Vec<usize> {
        order(&NER_LABEL_NAMES, &self.labels)
    }

    pub(super) fn nominal_order(&self) -> Vec<usize> {
        order(&NOMINAL_LABEL_NAMES, &self.nominal_labels)
    }
}

fn order(canonical: &[&str], source: &[String]) -> Vec<usize> {
    canonical
        .iter()
        .map(|label| {
            source
                .iter()
                .position(|value| value == label)
                .expect("validated manifests list every canonical label")
        })
        .collect()
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
pub(super) fn test_manifest() -> NarrativeManifest {
    NarrativeManifest {
        schema_version: 1,
        kind: "narrative_multitask".into(),
        profile: "narrative_multitask_v1".into(),
        model_sha256: "0".repeat(64),
        tokenizer_sha256: "0".repeat(64),
        max_tokens: 512,
        padding_token_id: 0,
        labels: NER_LABEL_NAMES
            .iter()
            .map(|label| label.to_string())
            .collect(),
        nominal_labels: NOMINAL_LABEL_NAMES
            .iter()
            .map(|label| label.to_string())
            .collect(),
        window_tokens: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_reject_wrong_profiles_labels_digests_and_windows() {
        assert!(test_manifest().validate().is_ok());
        let failing = |edit: fn(&mut NarrativeManifest)| {
            let mut manifest = test_manifest();
            edit(&mut manifest);
            manifest.validate().unwrap_err().code
        };
        assert_eq!(failing(|m| m.schema_version = 2), "model_manifest_version");
        assert_eq!(failing(|m| m.profile = "x".into()), "model_profile_kind");
        assert_eq!(
            failing(|m| m.model_sha256 = "A".repeat(64)),
            "model_manifest_digest_format"
        );
        assert_eq!(
            failing(|m| m.labels.swap_remove(0).clear()),
            "model_profile_labels"
        );
        assert_eq!(
            failing(|m| m.nominal_labels[1] = "O".into()),
            "model_profile_labels"
        );
        // windowTokens + [CLS] + [SEP] must fit max_tokens: 510 fits 512, 511 does not.
        assert_eq!(
            failing(|m| m.window_tokens = Some(0)),
            "model_profile_window"
        );
        let mut fits = test_manifest();
        fits.window_tokens = Some(510);
        assert!(fits.validate().is_ok());
        assert_eq!(
            failing(|m| m.window_tokens = Some(511)),
            "model_profile_window"
        );
    }

    #[test]
    fn verification_binds_both_artifacts_to_their_digests() {
        let mut manifest = test_manifest();
        manifest.model_sha256 = sha256_hex(b"model");
        manifest.tokenizer_sha256 = sha256_hex(b"tokenizer");
        assert!(manifest.verify(b"model", b"tokenizer").is_ok());
        assert_eq!(
            manifest.verify(b"model!", b"tokenizer").unwrap_err().code,
            "model_digest_mismatch"
        );
        assert_eq!(
            manifest.verify(b"model", b"tokenizer!").unwrap_err().code,
            "tokenizer_digest_mismatch"
        );
        assert_eq!(
            manifest.verify(b"", b"tokenizer").unwrap_err().code,
            "model_file_size_or_type"
        );
    }

    #[test]
    fn label_order_maps_canonical_labels_to_source_columns() {
        let mut manifest = test_manifest();
        manifest.nominal_labels = vec!["B-NOM".into(), "I-NOM".into(), "O".into()];
        assert_eq!(manifest.nominal_order(), vec![2, 0, 1]);
        assert_eq!(manifest.entity_order(), (0..9).collect::<Vec<_>>());
    }
}
