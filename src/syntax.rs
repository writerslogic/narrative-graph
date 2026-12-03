//! Optional, source-aligned dependency analysis for the English proposition extractor.

/// Grammatical class of a source token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum SyntaxKind {
    Verb,
    Infinitive,
    Participle,
    Auxiliary,
    Adjective,
    Nominal,
    Punctuation,
    Other,
}

/// Grammatical attachment of a source token to its governor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "bindings", derive(ts_rs::TS), ts(export))]
pub enum Dependency {
    Root,
    Subject,
    PassiveSubject,
    Object,
    IndirectObject,
    Complement,
    OpenComplement,
    Clause,
    RelativeClause,
    Conjunct,
    Auxiliary,
    PassiveAuxiliary,
    Marker,
    Negation,
    Adverb,
    Predicate,
    Particle,
    Preposition,
    PrepositionalObject,
    AgentPhrase,
    Expletive,
    Possessor,
    Coordinator,
    Temporal,
    Other,
}

/// A token in an independently predicted dependency forest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub struct SyntaxToken {
    /// Nonempty half-open byte range in the exact input document.
    pub span: [usize; 2],
    /// Index of the governor in the source-ordered token array. Roots point to themselves.
    pub head: usize,
    pub kind: SyntaxKind,
    pub dependency: Dependency,
}

/// How the extractor uses a predicted dependency forest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SyntaxInference {
    /// Score each predicate from its directly attached dependents.
    Independent,
    /// Use the same dependencies for proposition arguments and assertion scope.
    Shared,
    /// Reconcile clauses, shared participants and the native extractor's evidence.
    #[default]
    Joint,
}
