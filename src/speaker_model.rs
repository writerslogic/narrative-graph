//! The multi-head speaker model: the manifest an export ships with and the runtime that
//! attributes each quotation of a text to a character.
//!
//! [`SpeakerModel::analyze`] reads a text with the crate's own reader and prepares 2,000-token
//! windows that each carry a roster of up to 24 characters. A window shows its own stretch of
//! the text with some context around it, and the stretches follow each other without overlap, so
//! each quotation is scored in exactly one window: the one holding the middle of the quotation.
//! A quotation too long for its window's body is not scored. The decoding step still keeps the
//! highest-probability decision over the windows that carry a quotation, the earliest on a tie,
//! and that is the only decision whenever one window carries it.
//!
//! The result and plan types are `#[non_exhaustive]`: a consumer reads their public fields but
//! cannot construct them or match them exhaustively; only [`SpeakerModel`] produces them.

mod manifest;
mod runtime;

pub use manifest::{SpeakerManifest, SpeakerQuantization};
pub use runtime::{
    SpeakerAnalysis, SpeakerCharacter, SpeakerModel, SpeakerPlan, SpeakerQuote, SpeakerWindow,
    WindowResult,
};
