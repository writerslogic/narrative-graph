//! The multi-head speaker model: the manifest an export ships with and the runtime that
//! attributes each quotation of a text to a character.
//!
//! [`SpeakerModel::analyze`] reads a text with the crate's own reader, prepares overlapping
//! 2,000-token windows that each carry a roster of up to 24 characters, scores every
//! quotation in every window and keeps, for each quotation, the decision with the highest
//! probability.

mod manifest;
mod runtime;

pub use manifest::{SpeakerManifest, SpeakerQuantization};
pub use runtime::{
    SpeakerAnalysis, SpeakerCharacter, SpeakerModel, SpeakerPlan, SpeakerQuote, SpeakerWindow,
    WindowResult,
};
