use std::io::ErrorKind;
use std::path::Path;

use anyhow::{ensure, Context, Result};
use regex::Regex;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lexicon {
    roles: Vec<String>,
    modifiers: Vec<String>,
}

fn words(list: &[String], limit: usize) -> Result<String> {
    ensure!(
        !list.is_empty()
            && list.len() <= limit
            && list.iter().all(|word| {
                (2..=26).contains(&word.len())
                    && word.as_bytes()[0].is_ascii_lowercase()
                    && word.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
            }),
        "invalid joint nominal vocabulary"
    );
    Ok(list
        .iter()
        .map(|word| regex::escape(word))
        .collect::<Vec<_>>()
        .join("|"))
}

fn compile(lexicon: Lexicon) -> Result<Regex> {
    let heads = words(&lexicon.roles, 1024)?;
    let modifiers = words(&lexicon.modifiers, 512)?;
    Ok(Regex::new(&format!(
        r"(?i)\b(?:the|a|an|my|your|his|her|our|their|this|that|some|[\p{{L}}][\p{{L}}-]*['’]s) +(?:(?:same|{modifiers}) +){{0,3}}(?:{heads})\b"
    ))?)
}

pub(super) fn open(bundle: &Path) -> Result<Option<Regex>> {
    let path = bundle.join("nominal-lexicon.json");
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("opening joint nominal vocabulary"),
    };
    ensure!(
        file.metadata()?.len() <= 64 * 1024,
        "joint nominal vocabulary is oversized"
    );
    let vocabulary = serde_json::from_reader(file).context("reading joint nominal vocabulary")?;
    compile(vocabulary).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nominal_vocabulary_recovers_possessive_and_modified_phrases() {
        let pattern = compile(Lexicon {
            roles: vec!["neighbor".to_owned(), "dentist".to_owned()],
            modifiers: vec!["elderly".to_owned()],
        })
        .unwrap();
        let text = "Lee’s dentist met our elderly neighbor. A dental office opened.";
        let proposals: Vec<_> = pattern.find_iter(text).map(|m| m.as_str()).collect();
        assert_eq!(proposals, ["Lee’s dentist", "our elderly neighbor"]);
    }
}
