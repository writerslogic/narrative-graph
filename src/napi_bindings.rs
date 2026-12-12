//! Node ranges use UTF-16 code units for JavaScript string slicing. Rust ranges use UTF-8 bytes.

pub mod analysis;
pub mod document;
mod offsets;
pub mod series;
// The generated registration is compiled out of unit tests, which leaves these
// private-module functions unreferenced there.
#[cfg(feature = "model")]
#[cfg_attr(test, allow(dead_code))]
mod speaker;

use crate::types::{CastMember, Language, Options, Rejection};
use napi_derive::napi;

fn failure(e: impl std::fmt::Display) -> napi::Error {
    napi::Error::new(napi::Status::GenericFailure, e.to_string())
}

/// Check the original float before rounding to f32 can bring an invalid value into range.
fn threshold_from_js(value: f64) -> napi::Result<f32> {
    if !(0.0..=1.0).contains(&value) {
        return Err(napi::Error::new(
            napi::Status::InvalidArg,
            format!("Confidence threshold must be between 0.0 and 1.0, got {value}"),
        ));
    }
    Ok(value as f32)
}

fn to_options(opts: Option<NapiOptions>) -> napi::Result<Options> {
    let Some(napi_opts) = opts else {
        return Ok(Options::default());
    };
    Ok(Options {
        aliases: napi_opts.aliases.unwrap_or_default().into_iter().collect(),
        min_confidence: napi_opts
            .min_confidence
            .map(threshold_from_js)
            .transpose()?,
        rejections: napi_opts
            .rejections
            .unwrap_or_default()
            .into_iter()
            .map(|r| Rejection {
                subject: r.subject,
                relation: r.relation,
                object: r.object,
            })
            .collect(),
        ontology: napi_opts.ontology.unwrap_or_default().into_iter().collect(),
        cast: napi_opts
            .cast
            .unwrap_or_default()
            .into_iter()
            .map(|member| CastMember {
                id: member.id,
                aliases: member.aliases.unwrap_or_default(),
            })
            .collect(),
        separate: napi_opts
            .separate
            .unwrap_or_default()
            .into_iter()
            .map(|pair| {
                <[String; 2]>::try_from(pair).map_err(|pair| {
                    napi::Error::new(
                        napi::Status::InvalidArg,
                        format!("Each separate entry names two characters, got {pair:?}"),
                    )
                })
            })
            .collect::<napi::Result<_>>()?,
        language: match napi_opts.language.as_deref() {
            None | Some("english") => Language::English,
            Some("chinese") => Language::Chinese,
            Some("spanish") => Language::Spanish,
            Some(other) => {
                return Err(napi::Error::new(
                    napi::Status::InvalidArg,
                    format!(
                    "Unknown language {other:?}; expected \"english\", \"chinese\" or \"spanish\""
                ),
                ))
            }
        },
    })
}

#[napi(object)]
pub struct NapiOptions {
    pub aliases: Option<std::collections::HashMap<String, String>>,
    pub min_confidence: Option<f64>,
    pub rejections: Option<Vec<NapiRejection>>,
    pub ontology: Option<std::collections::HashMap<String, String>>,
    /// `"english"` (the default) or `"chinese"`.
    pub language: Option<String>,
    /// The known characters; dialogue is attributed within them.
    pub cast: Option<Vec<NapiCastMember>>,
    /// Pairs of names, by id or alias, that are different people.
    pub separate: Option<Vec<Vec<String>>>,
}

#[napi(object)]
pub struct NapiCastMember {
    pub id: String,
    pub aliases: Option<Vec<String>>,
}

#[napi(object)]
pub struct NapiRejection {
    pub subject: String,
    pub relation: String,
    pub object: String,
}
