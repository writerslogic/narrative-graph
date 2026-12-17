//! The manifest a `speaker_multihead_v1` export ships with, and the digest check
//! that binds the model and tokenizer bytes to it. Verification establishes which
//! artifact runs, not how accurate it is.

use crate::joint::runtime::{INPUTS, MAX_ROSTER, PAD_ID};
use crate::joint::scene::LONG_TOKENS;
use crate::narrative_model::{
    is_digest, sha256_hex, valid_artifact_lengths, NarrativeModelError, MANIFEST_BYTES_LIMIT,
};
use serde::{Deserialize, Serialize};

const KIND: &str = "speaker_multihead";
const PROFILE: &str = "speaker_multihead_v1";
const MAX_TOKENS: usize = LONG_TOKENS;
const ROSTER_SLOTS: usize = MAX_ROSTER;
const PADDING_TOKEN_ID: i64 = PAD_ID;

/// How the model weights are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SpeakerQuantization {
    /// Full-precision weights.
    None,
    /// Weights stored as 8-bit integers, activations in floating point.
    WeightOnlyInt8,
}

/// The `manifest.json` of a `speaker_multihead_v1` export. It binds the model and tokenizer
/// bytes to the profile the runtime implements; [`SpeakerManifest::from_json`] accepts only
/// values this runtime supports, and unknown JSON fields are rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[non_exhaustive]
pub struct SpeakerManifest {
    /// Manifest format version; `1`.
    pub schema_version: u32,
    /// Export kind; `"speaker_multihead"`.
    pub kind: String,
    /// Model profile; `"speaker_multihead_v1"`.
    pub profile: String,
    /// Lowercase hex SHA-256 of `model.onnx`.
    pub model_sha256: String,
    /// Lowercase hex SHA-256 of `tokenizer.json`.
    pub tokenizer_sha256: String,
    /// Token length of the model's fixed input axis; `2000`.
    pub max_tokens: usize,
    /// Roster slots in the model's output, the most characters a window can carry; `24`.
    pub roster_slots: usize,
    /// Id the token inputs are padded with; `50283`.
    pub padding_token_id: i64,
    /// How the weights are stored.
    pub quantization: SpeakerQuantization,
    /// The graph's input names, in the profile's order.
    pub inputs: Vec<String>,
}

impl SpeakerManifest {
    /// A valid manifest for the given artifact bytes.
    pub fn for_artifacts(
        model: &[u8],
        tokenizer: &[u8],
        quantization: SpeakerQuantization,
    ) -> Self {
        Self {
            schema_version: 1,
            kind: KIND.into(),
            profile: PROFILE.into(),
            model_sha256: sha256_hex(model),
            tokenizer_sha256: sha256_hex(tokenizer),
            max_tokens: MAX_TOKENS,
            roster_slots: ROSTER_SLOTS,
            padding_token_id: PADDING_TOKEN_ID,
            quantization,
            inputs: INPUTS.iter().map(|name| (*name).to_string()).collect(),
        }
    }

    /// Parse and validate a manifest; every failure is `incompatible`.
    pub fn from_json(bytes: &[u8]) -> Result<Self, NarrativeModelError> {
        if bytes.is_empty() || bytes.len() > MANIFEST_BYTES_LIMIT {
            return Err(NarrativeModelError::incompatible("speaker_manifest_size"));
        }
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|_| NarrativeModelError::incompatible("speaker_manifest_invalid"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// The manifest as pretty-printed JSON, after validating it.
    pub fn to_json(&self) -> Result<String, NarrativeModelError> {
        self.validate()?;
        serde_json::to_string_pretty(self)
            .map_err(|_| NarrativeModelError::incompatible("speaker_manifest_invalid"))
    }

    /// Check every field against the profile this runtime implements.
    pub fn validate(&self) -> Result<(), NarrativeModelError> {
        let fail = |code: &str| Err(NarrativeModelError::incompatible(code));
        if self.schema_version != 1 {
            return fail("speaker_manifest_version");
        }
        if self.kind != KIND {
            return fail("speaker_manifest_kind");
        }
        if self.profile != PROFILE {
            return fail("speaker_manifest_profile");
        }
        if !is_digest(&self.model_sha256) || !is_digest(&self.tokenizer_sha256) {
            return fail("speaker_manifest_digest");
        }
        if self.max_tokens != MAX_TOKENS {
            return fail("speaker_manifest_max_tokens");
        }
        if self.roster_slots != ROSTER_SLOTS {
            return fail("speaker_manifest_roster_slots");
        }
        if self.padding_token_id != PADDING_TOKEN_ID {
            return fail("speaker_manifest_padding");
        }
        if !self.inputs.iter().map(String::as_str).eq(INPUTS) {
            return fail("speaker_manifest_inputs");
        }
        Ok(())
    }

    /// Checks the model and tokenizer bytes against the recorded digests.
    pub fn verify(&self, model: &[u8], tokenizer: &[u8]) -> Result<(), NarrativeModelError> {
        if !valid_artifact_lengths(model.len(), tokenizer.len()) {
            return Err(NarrativeModelError::incompatible("model_file_size_or_type"));
        }
        if sha256_hex(model) != self.model_sha256 {
            return Err(NarrativeModelError::incompatible("speaker_model_digest"));
        }
        if sha256_hex(tokenizer) != self.tokenizer_sha256 {
            return Err(NarrativeModelError::incompatible(
                "speaker_tokenizer_digest",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const MODEL: &[u8] = b"model bytes";
    const TOKENIZER: &[u8] = b"tokenizer bytes";

    fn valid() -> Value {
        serde_json::from_str(
            &SpeakerManifest::for_artifacts(MODEL, TOKENIZER, SpeakerQuantization::WeightOnlyInt8)
                .to_json()
                .unwrap(),
        )
        .unwrap()
    }

    fn code(manifest: &Value) -> String {
        SpeakerManifest::from_json(manifest.to_string().as_bytes())
            .unwrap_err()
            .code
    }

    fn with(field: &str, value: Value) -> Value {
        let mut manifest = valid();
        manifest[field] = value;
        manifest
    }

    #[test]
    fn valid_manifest_round_trips_and_binds_artifacts() {
        let manifest = SpeakerManifest::from_json(valid().to_string().as_bytes()).unwrap();
        assert_eq!(manifest.quantization, SpeakerQuantization::WeightOnlyInt8);
        assert_eq!(manifest.inputs, INPUTS);
        assert_eq!(
            SpeakerManifest::from_json(manifest.to_json().unwrap().as_bytes()).unwrap(),
            manifest
        );
        let none = with("quantization", json!("none"));
        assert!(SpeakerManifest::from_json(none.to_string().as_bytes()).is_ok());
        manifest.verify(MODEL, TOKENIZER).unwrap();
        assert_eq!(
            manifest.verify(b"other", TOKENIZER).unwrap_err().code,
            "speaker_model_digest"
        );
        assert_eq!(
            manifest.verify(MODEL, b"other").unwrap_err().code,
            "speaker_tokenizer_digest"
        );
        assert_eq!(
            manifest.verify(b"", TOKENIZER).unwrap_err().code,
            "model_file_size_or_type"
        );
        assert_eq!(
            manifest.verify(MODEL, b"").unwrap_err().code,
            "model_file_size_or_type"
        );
    }

    #[test]
    fn the_published_format_is_pinned() {
        let manifest = valid();
        assert_eq!(manifest["schemaVersion"], 1);
        assert_eq!(manifest["kind"], "speaker_multihead");
        assert_eq!(manifest["profile"], "speaker_multihead_v1");
        assert_eq!(manifest["maxTokens"], 2000);
        assert_eq!(manifest["rosterSlots"], 24);
        assert_eq!(manifest["paddingTokenId"], 50283);
        assert_eq!(manifest["quantization"], "weight_only_int8");
    }

    #[test]
    fn scalar_fields_are_rejected() {
        let cases = [
            ("schemaVersion", json!(2), "speaker_manifest_version"),
            (
                "kind",
                json!("narrative_multitask"),
                "speaker_manifest_kind",
            ),
            (
                "profile",
                json!("speaker_multihead_v2"),
                "speaker_manifest_profile",
            ),
            ("rosterSlots", json!(23), "speaker_manifest_roster_slots"),
            ("maxTokens", json!(400), "speaker_manifest_max_tokens"),
            ("paddingTokenId", json!(0), "speaker_manifest_padding"),
        ];
        for (field, value, expected) in cases {
            assert_eq!(code(&with(field, value)), expected, "{field}");
        }
        assert_eq!(
            code(&with("quantization", json!("int4"))),
            "speaker_manifest_invalid"
        );
    }

    #[test]
    fn input_lists_must_match_in_order() {
        let names: Vec<&str> = INPUTS.to_vec();
        let mut swapped = names.clone();
        swapped.swap(0, 1);
        let mut extra = names.clone();
        extra.push("extra");
        for inputs in [swapped, names[..11].to_vec(), extra] {
            assert_eq!(
                code(&with("inputs", json!(inputs))),
                "speaker_manifest_inputs"
            );
        }
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let mut manifest = valid();
        manifest["extra"] = json!(1);
        assert_eq!(code(&manifest), "speaker_manifest_invalid");
    }

    #[test]
    fn malformed_digests_are_rejected() {
        let good = sha256_hex(MODEL);
        let malformed = [
            good.to_uppercase(),
            good[..63].to_string(),
            format!("{good}0"),
            format!("{}g", &good[..63]),
        ];
        for field in ["modelSha256", "tokenizerSha256"] {
            for digest in &malformed {
                assert_eq!(
                    code(&with(field, json!(digest))),
                    "speaker_manifest_digest",
                    "{field} {digest}"
                );
            }
        }
    }

    #[test]
    fn loosely_typed_or_spelled_values_are_rejected() {
        let good = sha256_hex(MODEL);
        let mut cases = vec![
            with("schemaVersion", json!("1")),
            with("schemaVersion", json!(1.5)),
            with("maxTokens", json!("2000")),
            with("maxTokens", json!(2000.5)),
            with("rosterSlots", json!(24.5)),
            with("paddingTokenId", json!("50283")),
            with("kind", json!("Speaker_Multihead")),
            with("kind", json!("speaker_multihead ")),
            with("profile", json!(" speaker_multihead_v1")),
            with("quantization", json!("None")),
            with("quantization", json!("weight_only_int8 ")),
            with("modelSha256", json!(format!("0x{}", &good[..62]))),
            with("tokenizerSha256", json!(format!(" {}", &good[..63]))),
            with("inputs", json!(INPUTS.iter().rev().collect::<Vec<_>>())),
        ];
        let mut upper = valid();
        upper["inputs"][0] = json!("IDS");
        cases.push(upper);
        for case in cases {
            assert!(
                SpeakerManifest::from_json(case.to_string().as_bytes()).is_err(),
                "{case}"
            );
        }
    }

    #[test]
    fn duplicate_keys_and_oversize_input_are_rejected() {
        let text = valid().to_string();
        let duplicated = text.replacen('{', "{\"kind\":\"speaker_multihead\",", 1);
        assert_eq!(
            SpeakerManifest::from_json(duplicated.as_bytes())
                .unwrap_err()
                .code,
            "speaker_manifest_invalid"
        );
        assert_eq!(
            SpeakerManifest::from_json(b"").unwrap_err().code,
            "speaker_manifest_size"
        );
        let padded = format!("{text}{}", " ".repeat(MANIFEST_BYTES_LIMIT - text.len()));
        assert!(SpeakerManifest::from_json(padded.as_bytes()).is_ok());
        let over = format!("{padded} ");
        assert_eq!(
            SpeakerManifest::from_json(over.as_bytes())
                .unwrap_err()
                .code,
            "speaker_manifest_size"
        );
    }

    /// `SPEAKER_MANIFEST_DIR` holds manifest.json and tokenizer.json;
    /// `SPEAKER_MANIFEST_MODEL` is the model file the manifest describes.
    #[test]
    #[ignore = "needs an exported manifest, set SPEAKER_MANIFEST_DIR and SPEAKER_MANIFEST_MODEL"]
    fn exported_manifest_matches_its_artifacts() {
        let dir = std::path::PathBuf::from(std::env::var_os("SPEAKER_MANIFEST_DIR").unwrap());
        let model = std::fs::read(std::env::var_os("SPEAKER_MANIFEST_MODEL").unwrap()).unwrap();
        let tokenizer = std::fs::read(dir.join("tokenizer.json")).unwrap();
        let manifest =
            SpeakerManifest::from_json(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        manifest.verify(&model, &tokenizer).unwrap();
        println!("{manifest:?}");
    }
}
