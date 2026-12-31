use std::fmt;

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum NarrativeGraphError {
    InvalidConfidenceThreshold(f32),
    /// A source span, governor index, or tree constraint failed at this token.
    InvalidSyntax(usize),
    /// The optional dependency decoder currently supports English.
    UnsupportedSyntaxLanguage,
    InvalidPassage(usize),
    InvalidEvidenceSpan([usize; 2]),
    InvalidEvidenceConfidence(f32),
    InvalidReaderEvidence,
    /// A section size or section count is outside the bounded reader policy.
    InvalidReadLimits,
    /// The flag given to [`Context::with_cancellation`](crate::Context::with_cancellation) was set.
    Cancelled,
    /// Bytes given as a Universal Dependencies parser model are not one.
    InvalidParserModel(&'static str),
    /// The text is longer than [`TEXT_LIMIT`] bytes.
    TextTooLong {
        length: usize,
        limit: usize,
    },
}

/// Longest text, in bytes, that one analysis call accepts.
pub const TEXT_LIMIT: usize = 1024 * 1024;

pub(crate) fn check_text_len(text: &str) -> Result<()> {
    if text.len() > TEXT_LIMIT {
        return Err(NarrativeGraphError::TextTooLong {
            length: text.len(),
            limit: TEXT_LIMIT,
        });
    }
    Ok(())
}

impl fmt::Display for NarrativeGraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidReadLimits => f.write_str("Invalid document section limits"),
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
            NarrativeGraphError::InvalidReaderEvidence => write!(f, "Invalid reader identities"),
            NarrativeGraphError::Cancelled => write!(f, "Extraction was cancelled"),
            NarrativeGraphError::InvalidParserModel(reason) => {
                write!(f, "Invalid parser model: {reason}")
            }
            NarrativeGraphError::TextTooLong { length, limit } => write!(
                f,
                "Text is {length} bytes, over the {limit}-byte limit; split it into chapters or sections"
            ),
        }
    }
}

impl std::error::Error for NarrativeGraphError {}

pub type Result<T> = std::result::Result<T, NarrativeGraphError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_length_check_accepts_the_limit_and_rejects_one_over() {
        for length in [TEXT_LIMIT - 1, TEXT_LIMIT] {
            assert!(check_text_len(&" ".repeat(length)).is_ok(), "{length}");
        }
        let error = check_text_len(&" ".repeat(TEXT_LIMIT + 1)).unwrap_err();
        assert!(matches!(
            error,
            NarrativeGraphError::TextTooLong { length, limit }
                if length == TEXT_LIMIT + 1 && limit == TEXT_LIMIT
        ));
        assert!(error.to_string().contains(&(TEXT_LIMIT + 1).to_string()));
    }
}
