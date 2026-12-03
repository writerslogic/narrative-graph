use crate::{
    Factuality, Modality, Polarity, Proposition, PropositionArgument, PropositionKind,
    PropositionRule, SemanticRole,
};
use std::fmt::Write;

use SemanticRole::{
    Agent, Content, Destination, Experiencer, Location, Patient, Recipient, Source, Speaker, State,
    Subject, Theme,
};

const MAX_COMPONENT: usize = 256;

impl Proposition {
    /// Whether the narrator positively asserts this occurrence as actual.
    pub fn is_positive_narrator_assertion(&self) -> bool {
        self.factuality == Factuality::Asserted
            && self.modality == Modality::Actual
            && self.polarity == Polarity::Asserted
            && self.utterance.is_none()
    }

    /// Returns a document-scoped key for comparing the stated content across occurrences.
    /// Compare polarity and assertion context separately and retain the predicate anchor for provenance.
    pub fn canonical_key(&self, text: &str) -> Option<String> {
        if self.kind == PropositionKind::State {
            return self.state_key(text, State);
        }
        let verb = surface(text, self.predicate)?;
        self.content_key(text, &verb_key(&verb))
    }

    /// Compare propositional content using an independently predicted predicate lemma.
    /// The original predicate span still identifies the occurrence.
    pub fn canonical_key_with_lemma(&self, text: &str, lemma: &str) -> Option<String> {
        if self.kind == PropositionKind::State {
            return self.state_key(text, State);
        }
        surface(text, self.predicate)?;
        let normalized = surface(lemma, [0, lemma.len()])?;
        self.content_key(text, &normalized)
    }

    fn content_key(&self, text: &str, head: &str) -> Option<String> {
        let subject_roles = match self.kind {
            PropositionKind::Knowledge
            | PropositionKind::Belief
            | PropositionKind::Intention
            | PropositionKind::Goal => &[Experiencer][..],
            PropositionKind::Communication => &[Speaker],
            _ => &[Agent, Subject],
        };
        let actors = participants(text, &self.arguments, subject_roles)?;
        let affected = participants(text, &self.arguments, &[Patient, Theme])?;
        if actors.is_empty() && affected.is_empty() {
            return None;
        }
        let mut key = String::from("predicate");
        field(&mut key, "head", head);
        fields(&mut key, "agent", actors);
        fields(&mut key, "theme", affected);
        for (label, role) in [
            ("recipient", Recipient),
            ("source", Source),
            ("goal", Destination),
            ("place", Location),
            ("state", State),
            ("content", Content),
        ] {
            fields(
                &mut key,
                label,
                participants(text, &self.arguments, &[role])?,
            );
        }
        (key.len() <= MAX_COMPONENT).then_some(key)
    }

    /// Returns the key of a named state for this proposition's affected participant.
    /// `Source` selects an explicit prior state and `State` selects an observed or resulting state.
    pub fn state_key(&self, text: &str, role: SemanticRole) -> Option<String> {
        if !(self.kind == PropositionKind::State && role == State
            || self.kind == PropositionKind::StateChange && matches!(role, State | Source))
        {
            return None;
        }
        let holders = participants(text, &self.arguments, &[Patient])?;
        let holders = if holders.is_empty() {
            participants(text, &self.arguments, &[Subject, Agent])?
        } else {
            holders
        };
        if holders.is_empty() {
            return None;
        }
        let descriptor = |raw: String| match raw.as_str() {
            "shut" => String::from("closed"),
            _ => raw,
        };
        let mut states = self
            .arguments
            .iter()
            .filter(|a| a.role == role)
            .map(|a| surface(text, a.span).map(descriptor))
            .collect::<Option<Vec<_>>>()?;
        if states.is_empty() && self.kind == PropositionKind::State {
            for a in self.arguments.iter().filter(|a| a.role == Location) {
                states.push(surface(text, a.span)?);
            }
            if states.is_empty() && self.rule == PropositionRule::Auxiliary {
                let raw = surface(text, self.predicate)?;
                if !matches!(
                    raw.as_str(),
                    "has" | "had" | "have" | "was" | "were" | "be" | "been" | "is" | "are" | "am"
                ) {
                    states.push(descriptor(raw));
                }
            }
        }
        if states.is_empty() {
            return None;
        }
        states.sort_unstable();
        states.dedup();
        let mut key = String::from("state");
        fields(&mut key, "holder", holders);
        fields(&mut key, "value", states);
        (key.len() <= MAX_COMPONENT).then_some(key)
    }
}

fn surface(text: &str, [start, end]: [usize; 2]) -> Option<String> {
    let text = text.get(start..end)?;
    if text.len() > MAX_COMPONENT {
        return None;
    }
    let words = text
        .trim_matches(|c: char| !c.is_alphanumeric())
        .split_whitespace();
    let cleaned = words.collect::<Vec<_>>().join(" ").to_lowercase();
    (!cleaned.is_empty() && !cleaned.chars().any(char::is_control)).then_some(cleaned)
}

fn participants(
    text: &str,
    arguments: &[PropositionArgument],
    roles: &[SemanticRole],
) -> Option<Vec<String>> {
    let mut values = Vec::new();
    for argument in arguments.iter().filter(|a| roles.contains(&a.role)) {
        let value = if let Some(id) = &argument.entity {
            if id.trim().is_empty() || id.len() > MAX_COMPONENT || id.chars().any(char::is_control)
            {
                return None;
            }
            format!("@{id}")
        } else {
            let value = surface(text, argument.span)?;
            let head = value.split_ascii_whitespace().next()?;
            if matches!(
                head,
                "a" | "an"
                    | "another"
                    | "it"
                    | "he"
                    | "him"
                    | "she"
                    | "her"
                    | "they"
                    | "them"
                    | "we"
                    | "us"
                    | "i"
                    | "me"
                    | "you"
                    | "this"
                    | "these"
                    | "that"
                    | "those"
                    | "who"
                    | "which"
            ) {
                return None;
            }
            format!("~{}", value.strip_prefix("the ").unwrap_or(&value))
        };
        values.push(value);
    }
    values.sort_unstable();
    values.dedup();
    Some(values)
}

fn field(out: &mut String, label: &str, value: &str) {
    let _ = write!(out, " {label} {}:{value}", value.len());
}

fn fields(out: &mut String, label: &str, values: Vec<String>) {
    for value in values {
        field(out, label, &value);
    }
}

fn verb_key(word: &str) -> String {
    match word {
        "closed" | "close" | "closes" | "closing" | "shut" | "shuts" | "shutting" => {
            return "close".into()
        }
        "was" | "were" | "been" | "am" | "is" | "are" | "being" => return "be".into(),
        "took" | "taken" => return "take".into(),
        "gave" | "given" => return "give".into(),
        "saw" | "seen" => return "see".into(),
        "knew" | "known" => return "know".into(),
        "said" => return "say".into(),
        "told" => return "tell".into(),
        "wrote" | "written" => return "write".into(),
        "went" | "gone" => return "go".into(),
        _ => {}
    }
    for ending in ["ied", "ies"] {
        if let Some(base) = word.strip_suffix(ending).filter(|s| s.len() >= 2) {
            return format!("{base}y");
        }
    }
    for ending in ["ing", "ed"] {
        if let Some(base) = word.strip_suffix(ending).filter(|s| s.len() >= 3) {
            let bytes = base.as_bytes();
            let last = bytes[bytes.len() - 1];
            if last == bytes[bytes.len() - 2] && b"bdgmnprt".contains(&last) {
                return base[..base.len() - 1].into();
            }
            let vowel = |b| b"aeiou".contains(&b);
            let tail = &bytes[bytes.len() - 3..];
            if !vowel(tail[0])
                && vowel(tail[1])
                && b"bdfgklmnprstvz".contains(&last)
                && bytes.iter().filter(|&&b| vowel(b)).count() == 1
            {
                return format!("{base}e");
            }
            return base.into();
        }
    }
    if let Some(base) = word.strip_suffix("es").filter(|s| {
        ["ss", "sh", "ch", "x", "zz"]
            .iter()
            .any(|tail| s.ends_with(tail))
    }) {
        return base.into();
    }
    word.strip_suffix('s')
        .filter(|s| s.len() >= 3 && !word.ends_with("ss"))
        .unwrap_or(word)
        .into()
}
