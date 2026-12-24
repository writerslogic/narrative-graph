type Span = [usize; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum VoiceMode {
    DirectSpeech,
    DirectThought,
    IndirectThought,
    DirectWriting,
    ReadAloud,
    Inscription,
    NonDialogue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum VoiceRoleKind {
    Animator,
    Thinker,
    SourceAuthor,
    Principal,
    LiveAddressee,
    IntendedRecipient,
    OtherParticipant,
    Overhearer,
    Focalizer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "status", rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum VoiceResolution {
    /// All these canonical IDs fill the role together.
    Known {
        characters: Vec<String>,
    },
    /// Each inner set is a different assignment of the role.
    Ambiguous {
        alternatives: Vec<Vec<String>>,
    },
    Unknown,
    Absent,
    NotApplicable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct VoiceRole {
    pub kind: VoiceRoleKind,
    pub resolution: VoiceResolution,
    /// Half-open source spans supporting the resolution.
    pub evidence: Vec<Span>,
    /// True when the caller supplied this attribution.
    pub supplied: bool,
}

/// A source-grounded instance of represented speech, thought or writing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub struct VoiceEvidence {
    pub span: Span,
    pub mode: VoiceMode,
    pub content: Vec<Span>,
    pub reporting: Option<Span>,
    pub artifact: Option<Span>,
    /// An omitted role has no conclusion. An explicit resolution records an evidenced outcome.
    pub roles: Vec<VoiceRole>,
}

impl VoiceEvidence {
    #[cfg(feature = "node-api")]
    pub(crate) fn convert_spans(&mut self, map: impl Fn(Span) -> Span) {
        self.span = map(self.span);
        for span in self
            .content
            .iter_mut()
            .chain(self.reporting.iter_mut())
            .chain(self.artifact.iter_mut())
            .chain(self.roles.iter_mut().flat_map(|role| &mut role.evidence))
        {
            *span = map(*span);
        }
    }

    /// The source ranges that a consumer must validate before retaining this evidence.
    pub fn spans(&self) -> impl Iterator<Item = Span> + '_ {
        std::iter::once(self.span)
            .chain(self.content.iter().copied())
            .chain(self.reporting)
            .chain(self.artifact)
            .chain(
                self.roles
                    .iter()
                    .flat_map(|role| role.evidence.iter().copied()),
            )
    }
}
