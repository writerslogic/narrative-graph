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
    let trimmed = text.trim_matches(|c: char| !c.is_alphanumeric());
    let mut joined = String::with_capacity(trimmed.len());
    for word in trimmed.split_whitespace() {
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(word);
    }
    // str::to_lowercase handles context-dependent mappings such as final sigma.
    let cleaned = if joined.is_ascii() {
        joined.make_ascii_lowercase();
        joined
    } else {
        joined.to_lowercase()
    };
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
            let id = id.trim();
            if id.is_empty() || id.len() > MAX_COMPONENT || id.chars().any(char::is_control) {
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

/// Inflection-insensitive verb key: base, past, third-person and -ing forms share one value.
/// The key is the predicted base form (final e restored), not a dictionary lemma.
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
        "went" | "gone" | "goes" | "going" => return "go".into(),
        "dying" => return "die".into(),
        "lying" => return "lie".into(),
        "tying" => return "tie".into(),
        "vying" => return "vie".into(),
        _ => {}
    }
    for ending in ["ied", "ies"] {
        if let Some(base) = word.strip_suffix(ending) {
            return match base.len() {
                0 => word.into(),
                1 => format!("{base}ie"),
                _ => format!("{base}y"),
            };
        }
    }
    for ending in ["ing", "ed"] {
        if let Some(base) = word.strip_suffix(ending).filter(|s| s.len() >= 3) {
            return restore_base(base, ending == "ed");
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

/// Rebuild the base from a form with "-ing"/"-ed" removed: undo consonant doubling and
/// restore the final e that the suffix absorbed.
fn restore_base(base: &str, past: bool) -> String {
    let bytes = base.as_bytes();
    let last = bytes[bytes.len() - 1];
    // "agreed" strips to "agre"; "-ing" keeps the base's own "ee".
    if past && last == b'e' {
        return format!("{base}e");
    }
    if bytes.len() >= 4 && last == bytes[bytes.len() - 2] && b"bdgmnprt".contains(&last) {
        return base[..base.len() - 1].into();
    }
    let vowel = |b: u8| b"aeiou".contains(&b);
    let tail = &bytes[bytes.len() - 3..];
    let single_vowel_cvc = !vowel(tail[0])
        && vowel(tail[1])
        && b"bdfgklmnprstvz".contains(&last)
        && bytes.iter().filter(|&&b| vowel(b)).count() == 1;
    // Bases whose final letters occur before a silent e (arriv, danc, judg) or
    // after a consonant in -ide/-ude verbs (decid, includ).
    let e_ending = last == b'v'
        || last == b'c'
        || (last == b'z' && !b"tz".contains(&tail[1]))
        || base.ends_with("dg")
        || (!vowel(tail[0]) && (base.ends_with("id") || base.ends_with("ud")));
    if single_vowel_cvc || e_ending {
        return format!("{base}e");
    }
    base.into()
}

#[cfg(test)]
mod tests {
    use super::{surface, verb_key};

    #[test]
    fn surface_matches_whole_string_lowercasing() {
        for text in [
            "  The Old  MILL, ",
            "ΟΔΟΣ ΚΑΙ ΘΑΛΑΣΣΑ",
            "Straße\tİstanbul",
            "--",
            "a\u{0007}b",
        ] {
            let words = text
                .trim_matches(|c: char| !c.is_alphanumeric())
                .split_whitespace();
            let expected = words.collect::<Vec<_>>().join(" ").to_lowercase();
            let expected = (!expected.is_empty() && !expected.chars().any(char::is_control))
                .then_some(expected);
            assert_eq!(surface(text, [0, text.len()]), expected, "{text:?}");
        }
    }

    #[test]
    fn tense_forms_share_one_key() {
        let rows: &[&[&str]] = &[
            &["walk", "walked", "walks", "walking"],
            &["add", "added", "adds", "adding"],
            &["decide", "decided", "decides", "deciding"],
            &["agree", "agreed", "agrees", "agreeing"],
            &["arrive", "arrived", "arrives", "arriving"],
            &["tap", "tapped", "taps", "tapping"],
            &["tape", "taped", "tapes", "taping"],
            &["stop", "stopped", "stops", "stopping"],
            &["try", "tried", "tries", "trying"],
            &["carry", "carried", "carries", "carrying"],
            &["go", "goes", "going", "went", "gone"],
            &["die", "died", "dies", "dying"],
            &["tie", "tied", "ties", "tying"],
            &["take", "took", "taken", "takes", "taking"],
            &["be", "was", "were", "been", "is", "being"],
            &["pass", "passes", "passed", "passing"],
            &["seal", "sealed", "seals", "sealing"],
            &["dance", "danced", "dances", "dancing"],
            &["analyze", "analyzed", "analyzes", "analyzing"],
            &["waltz", "waltzed", "waltzing"],
        ];
        for row in rows {
            let key = verb_key(row[0]);
            for form in *row {
                assert_eq!(verb_key(form), key, "{form} vs {}", row[0]);
            }
        }
    }
}
