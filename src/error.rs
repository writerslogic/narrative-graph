use std::fmt;

#[derive(Debug)]
pub enum NarrativeGraphError {
    InvalidConfidenceThreshold(f32),
    /// A source span, governor index, or tree constraint failed at this token.
    InvalidSyntax(usize),
    /// The optional dependency decoder currently supports English.
    UnsupportedSyntaxLanguage,
    InvalidPassage(usize),
    InvalidEvidenceSpan([usize; 2]),
    InvalidEvidenceConfidence(f32),
    /// The flag given to [`Context::with_cancellation`](crate::Context::with_cancellation) was set.
    Cancelled,
}

impl fmt::Display for NarrativeGraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NarrativeGraphError::InvalidConfidenceThreshold(value) => write!(
                f,
                "Confidence threshold must be between 0.0 and 1.0, got {value}"
            ),
            NarrativeGraphError::InvalidSyntax(index) => {
                write!(f, "Invalid syntax token at index {index}")
            }
            NarrativeGraphError::UnsupportedSyntaxLanguage => {
                write!(f, "Dependency decoding requires English input")
            }
            NarrativeGraphError::InvalidPassage(index) => {
                write!(f, "Invalid source passage at index {index}")
            }
            NarrativeGraphError::InvalidEvidenceSpan([start, end]) => {
                write!(f, "Invalid evidence span {start}..{end}")
            }
            NarrativeGraphError::InvalidEvidenceConfidence(value) => write!(
                f,
                "Evidence confidence must be between 0.0 and 1.0, got {value}"
            ),
            NarrativeGraphError::Cancelled => write!(f, "Extraction was cancelled"),
        }
    }
}

impl std::error::Error for NarrativeGraphError {}

pub type Result<T> = std::result::Result<T, NarrativeGraphError>;
