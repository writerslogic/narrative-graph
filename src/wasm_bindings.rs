//! WebAssembly entry point: JSON in, JSON out.
//!
//! Offsets in the returned JSON are UTF-8 byte offsets, as in the Rust API.

use wasm_bindgen::prelude::*;

use crate::types::Options;

fn run(text: &str, options_json: Option<&str>) -> Result<String, String> {
    let options = parse_options(options_json)?;
    let analysis = crate::analyze(text, &options).map_err(|e| e.to_string())?;
    serde_json::to_string(&analysis).map_err(|e| e.to_string())
}

/// Analyzes `text` with options given as a JSON object (omit or pass an empty string for
/// defaults) and returns the `Analysis` as a JSON string. Throws on invalid options.
#[wasm_bindgen]
pub fn analyze(text: &str, options_json: Option<String>) -> Result<String, JsError> {
    run(text, options_json.as_deref()).map_err(|e| JsError::new(&e))
}

fn encode<T: serde::Serialize>(result: crate::Result<T>) -> Result<String, JsError> {
    let value = result.map_err(|e| JsError::new(&e.to_string()))?;
    serde_json::to_string(&value).map_err(|e| JsError::new(&e.to_string()))
}

/// Read just the name and spoken ranges as JSON with UTF-8 byte offsets.
#[wasm_bindgen(js_name = analyzeNamesAndSpeech)]
pub fn analyze_names_and_speech(
    text: &str,
    options_json: Option<String>,
) -> Result<String, JsError> {
    let options = parse_options(options_json.as_deref()).map_err(|e| JsError::new(&e))?;
    encode(crate::analyze_names_and_speech(text, &options))
}

/// Tags every token of `text` with a Universal Dependencies part of speech and returns the
/// `PosTagging` as a JSON string: `{"status":"tagged","quality":"approximate","spans":[...]}` with
/// UTF-8 byte offsets, or `{"status":"unsupported"}` for any language but English.
#[cfg(feature = "pos")]
#[wasm_bindgen]
pub fn tag_parts_of_speech(text: &str, language: &str) -> Result<String, JsError> {
    encode(crate::pos::tag(text, language))
}

/// As `tag_parts_of_speech`, returning an empty `feats` string for each token.
#[cfg(feature = "pos")]
#[wasm_bindgen]
pub fn tag_without_features(text: &str, language: &str) -> Result<String, JsError> {
    encode(crate::pos::tag_without_features(text, language))
}

#[cfg(test)]
mod tests {
    use super::run;

    #[test]
    fn options_are_validated_and_output_is_json() {
        let ok = run("Ada met Boris.", Some("{}")).unwrap();
        assert!(serde_json::from_str::<serde_json::Value>(&ok).is_ok());
        assert_eq!(ok, run("Ada met Boris.", None).unwrap());
        assert!(run("x", Some("{")).unwrap_err().contains("options"));
        assert!(run("x", Some(r#"{"min_confidence":1.5}"#)).is_err());
    }
}

fn parse_options(options_json: Option<&str>) -> Result<Options, String> {
    let options: Options = match options_json {
        Some(json) if !json.trim().is_empty() => {
            serde_json::from_str(json).map_err(|e| format!("invalid options JSON: {e}"))?
        }
        _ => Options::default(),
    };
    Ok(options)
}

/// Read bounded scene evidence as schema 1 JSON with UTF-8 offsets.
///
/// # Errors
///
/// Rejects invalid options or documents beyond the scene admission limit.
#[wasm_bindgen(js_name = analyzeScene)]
pub fn analyze_scene(text: &str, options_json: Option<String>) -> Result<String, JsError> {
    let opts = parse_options(options_json.as_deref()).map_err(|e| JsError::new(&e))?;
    let limits = crate::ReadLimits::default();
    if text.len() > limits.max_sections * limits.section_bytes {
        return Err(JsError::new("Scene exceeds the byte budget"));
    }
    let read =
        crate::analyze_long_document_in(text, &opts, &crate::Context::default(), &[], limits)
            .map_err(|e| JsError::new(&e.to_string()))?;
    serde_json::to_string(&read.scene_evidence()).map_err(|e| JsError::new(&e.to_string()))
}
