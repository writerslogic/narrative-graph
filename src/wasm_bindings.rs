//! WebAssembly entry point: JSON in, JSON out.
//!
//! Offsets in the returned JSON are UTF-8 byte offsets, as in the Rust API.

use wasm_bindgen::prelude::*;

use crate::types::Options;

fn run(text: &str, options_json: Option<&str>) -> Result<String, String> {
    let options: Options = match options_json {
        Some(json) if !json.trim().is_empty() => {
            serde_json::from_str(json).map_err(|e| format!("invalid options JSON: {e}"))?
        }
        _ => Options::default(),
    };
    let analysis = crate::analyze(text, &options).map_err(|e| e.to_string())?;
    serde_json::to_string(&analysis).map_err(|e| e.to_string())
}

/// Analyzes `text` with options given as a JSON object (omit or pass an empty string for
/// defaults) and returns the `Analysis` as a JSON string. Throws on invalid options.
#[wasm_bindgen]
pub fn analyze(text: &str, options_json: Option<String>) -> Result<String, JsError> {
    run(text, options_json.as_deref()).map_err(|e| JsError::new(&e))
}

/// Tags every token of `text` with a Universal Dependencies part of speech and returns the
/// `PosTagging` as a JSON string: `{"status":"tagged","quality":"approximate","spans":[...]}` with
/// UTF-8 byte offsets, or `{"status":"unsupported"}` for any language but English.
#[cfg(feature = "pos")]
#[wasm_bindgen]
pub fn tag_parts_of_speech(text: &str, language: &str) -> Result<String, JsError> {
    let tagging = crate::pos::tag(text, language).map_err(|e| JsError::new(&e.to_string()))?;
    serde_json::to_string(&tagging).map_err(|e| JsError::new(&e.to_string()))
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
