use super::entities::EntityCandidate;
use super::pack::{LanguagePack, Slot};
use super::register::Register;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Person,
    Place,
    Org,
    Thing,
    Unknown,
}

pub fn classify(
    text: &str,
    entity: &EntityCandidate,
    register: &Register,
    pack: &LanguagePack,
) -> Kind {
    let words: Vec<String> = entity
        .text
        .split(' ')
        .map(|w| w.to_ascii_lowercase())
        .collect();
    let Some(first) = words.first() else {
        return Kind::Unknown;
    };
    let last = words.last().unwrap_or(first);

    if entity.pronoun {
        return if pack.neuter_pronouns.contains(&first.as_str()) {
            Kind::Thing
        } else {
            Kind::Person
        };
    }
    if pack.honorifics.contains(&first.as_str()) && words.len() > 1 {
        return Kind::Person;
    }

    let whole = words.join(" ");
    let listed = pack.place_names.contains(&whole.as_str())
        || pack.thing_names.contains(&whole.as_str())
        || pack.temporal_names.contains(&whole.as_str());
    // Pronoun or title evidence outranks the name-list class.
    if listed && register.is_person(&entity.normalized) {
        return Kind::Person;
    }
    if pack.place_names.contains(&whole.as_str()) {
        return Kind::Place;
    }
    if pack.thing_names.contains(&whole.as_str()) || pack.temporal_names.contains(&whole.as_str()) {
        return Kind::Thing;
    }
    if words.len() > 1 {
        if pack.org_heads.contains(&last.as_str()) {
            return Kind::Org;
        }
        if pack.place_heads.contains(&last.as_str()) || pack.place_leads.contains(&first.as_str()) {
            return Kind::Place;
        }
    }

    if register.is_person(&entity.normalized) {
        return Kind::Person;
    }
    if register.is_thing(&entity.normalized) {
        return Kind::Thing;
    }
    let before = text[..entity.start].split_whitespace().next_back();
    if before.is_some_and(|w| pack.determiners.contains(&w.to_ascii_lowercase().as_str())) {
        return Kind::Thing;
    }
    Kind::Unknown
}

impl Slot {
    pub fn admits(self, kind: Kind) -> bool {
        match self {
            Slot::Any => true,
            Slot::Person => matches!(kind, Kind::Person | Kind::Unknown),
            Slot::Place => !matches!(kind, Kind::Person),
            Slot::Venue => matches!(kind, Kind::Place | Kind::Org),
        }
    }
}
