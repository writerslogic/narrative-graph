use super::CandidateKind;
use crate::heuristic::entities::identities::shared_given_name;

pub(super) fn valid_surface(surface: &str) -> bool {
    surface.len() <= 256 && !surface.trim().is_empty() && !surface.chars().any(char::is_control)
}

fn words(surface: &str) -> impl Iterator<Item = String> + '_ {
    surface
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

pub(super) fn title_gender(surface: &str) -> Option<bool> {
    let mut words = words(surface);
    let mut first = words.next()?;
    if first == "the" {
        first = words.next()?;
    }
    words.next()?;
    match first.as_str() {
        "mr" | "sir" | "lord" | "king" | "uncle" | "father" => Some(true),
        "mrs" | "ms" | "lady" | "queen" | "aunt" | "mother" => Some(false),
        _ => None,
    }
}

// Preserve the alias set used in existing caller-owned entity IDs.
fn given_key(first: &str) -> &str {
    match first {
        "robbie" => "robert",
        "billy" => "william",
        "willie" => "william",
        "beth" | "betty" | "eliza" => "elizabeth",
        "ricky" | "richie" => "richard",
        "jamie" => "james",
        "kathy" | "katherine" => "catherine",
        "ed" | "eddie" => "edward",
        _ => shared_given_name(first),
    }
}

/// Ordered surface tokens for grouping. A thing retains punctuation as a single symbol.
pub fn identity_tokens(kind: CandidateKind, surface: &str) -> Vec<String> {
    if kind == CandidateKind::Thing {
        let mut words = surface.split_whitespace();
        let mut first = words.next().unwrap_or_default().to_lowercase();
        if matches!(first.as_str(), "the" | "a" | "an") {
            if let Some(next) = words.next() {
                first = next.to_lowercase();
            }
        }
        for word in words {
            first.push(' ');
            first.push_str(&word.to_lowercase());
        }
        return vec![first];
    }
    let mut tokens = words(surface).collect::<Vec<_>>();
    let person = kind == CandidateKind::Person;
    let mut skip = usize::from(
        tokens.len() > 1
            && (tokens[0] == "the" || !person && matches!(tokens[0].as_str(), "a" | "an")),
    );
    if person {
        while skip + 1 < tokens.len()
            && tokens[skip + 1] != "s"
            && matches!(
                tokens[skip].as_str(),
                "mr" | "mrs"
                    | "ms"
                    | "dr"
                    | "prof"
                    | "sir"
                    | "lady"
                    | "lord"
                    | "king"
                    | "queen"
                    | "captain"
                    | "colonel"
                    | "sergeant"
                    | "aunt"
                    | "uncle"
                    | "father"
                    | "mother"
            )
        {
            skip += 1;
        }
        if let Some(first) = tokens.get_mut(skip) {
            let key = given_key(first);
            if key != first {
                *first = key.to_owned();
            }
        }
    }
    tokens.drain(..skip);
    if tokens.is_empty() {
        tokens.push(format!("@raw:{}", surface.trim().to_lowercase()));
    }
    tokens
}
