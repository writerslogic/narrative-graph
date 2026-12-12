//! Identity names for the raw-text path. The reader names a cluster by its shortest member id,
//! and ids are slugs of capitalised spans, so a sentence-initial function word or an ellipsis
//! can end up inside the name ("if_anne", "tell_bill", "tom…"). The training data's name
//! forms never carried such debris onto a cluster's head: this removes it from ids so a
//! cluster is named by the name it was written under.

use std::collections::BTreeMap;

use crate::{CharacterProfile, DocumentAnalysis};

use super::scene::{includes, PRONOUNS};

/// Closed-class words, imperatives and salutations that open a sentence or address a name and
/// are read as part of it. `will` and `may` are omitted: they are also given names, and a
/// stripped given name leaves a bare surname that can merge with another character.
const LEADING: &str = "dear dearest a an the and but or nor so yet if as than that then when whenever while where whereas because although though unless until since after before once for of to by at in on with from into upon about over under between through during without within against among tell send ask bring give take let call said says asked oh ah yes no not do does did is are was were be been have has had might can could shall should would must please";

fn token_is_name_debris(token: &str) -> bool {
    includes(LEADING, token) || includes(PRONOUNS, token)
}

/// The id with leading function words and clause-break punctuation removed, or the id itself
/// when nothing would remain of a name.
fn clean(id: &str) -> String {
    let mut tokens = Vec::new();
    for token in id.split('_') {
        let stripped = token.trim_end_matches(|c: char| !c.is_alphanumeric());
        let broken = stripped.len() != token.len();
        if !stripped.is_empty() {
            tokens.push(stripped);
        }
        if broken {
            break;
        }
    }
    let lead = tokens
        .iter()
        .take_while(|token| includes(LEADING, token))
        .count();
    let rest = &tokens[lead..];
    if rest.is_empty() || rest.iter().all(|token| token_is_name_debris(token)) {
        return id.to_owned();
    }
    let cleaned = rest.join("_");
    if cleaned.chars().count() < 2 {
        id.to_owned()
    } else {
        cleaned
    }
}

/// Renames characters whose ids carry debris, merging into an existing character that already
/// has the cleaned id, and applies the renaming to mentions, lines and family links.
pub(super) fn clean_ids(document: &mut DocumentAnalysis) {
    let renames: BTreeMap<String, String> = document
        .characters
        .iter()
        .filter_map(|profile| {
            let cleaned = clean(&profile.id);
            (cleaned != profile.id).then(|| (profile.id.clone(), cleaned))
        })
        .collect();
    if renames.is_empty() {
        return;
    }
    let rename = |id: &mut String| {
        if let Some(cleaned) = renames.get(id.as_str()) {
            id.clone_from(cleaned);
        }
    };
    let mut merged: Vec<CharacterProfile> = Vec::new();
    for mut profile in std::mem::take(&mut document.characters) {
        rename(&mut profile.id);
        match merged.iter_mut().find(|other| other.id == profile.id) {
            Some(other) => {
                for alias in profile.aliases {
                    if !other.aliases.contains(&alias) {
                        other.aliases.push(alias);
                    }
                }
                other.gender = other.gender.or(profile.gender);
                other.family.extend(profile.family);
            }
            None => merged.push(profile),
        }
    }
    for profile in &mut merged {
        for link in &mut profile.family {
            rename(&mut link.relative);
        }
        let own = profile.id.clone();
        profile.family.retain(|link| link.relative != own);
        profile.family.dedup();
    }
    document.characters = merged;
    for mention in &mut document.mentions {
        rename(&mut mention.id);
    }
    for line in &mut document.dialogue.lines {
        line.speaker.iter_mut().for_each(rename);
        line.listener.iter_mut().for_each(rename);
        if line.listener.is_some() && line.listener == line.speaker {
            line.listener = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn debris_is_removed_and_names_are_kept() {
        for (id, expected) in [
            ("if_anne", "anne"),
            ("dear_mary", "mary"),
            ("dear", "dear"),
            ("tell_bill", "bill"),
            ("and_mr_monks", "mr_monks"),
            ("tom…", "tom"),
            ("tom…_below", "tom"),
            ("friday----", "friday"),
            ("lord_ashby…", "lord_ashby"),
            ("tom_ashby", "tom_ashby"),
            ("jean-paul", "jean-paul"),
            ("may_i", "may_i"),
            ("if_i", "if_i"),
            ("will_garrow", "will_garrow"),
            ("may_dunmore", "may_dunmore"),
            ("will_i", "will_i"),
            ("would_garrow", "garrow"),
            ("the", "the"),
            ("mr_x", "mr_x"),
        ] {
            assert_eq!(clean(id), expected, "{id}");
        }
    }
}
