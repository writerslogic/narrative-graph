use crate::heuristic::entities::register::Register;
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{LanguagePack, Slot};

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

    let org = words.len() > 1 && pack.org_heads.contains(&last.as_str());
    let place = words.len() > 1
        && (pack.place_heads.contains(&last.as_str())
            || pack.place_leads.contains(&first.as_str()));
    // Pronoun or title evidence outranks name-list and head/lead classes, but one pronoun after
    // "Hollis Hall" may mean somebody else.
    if register.is_person(&entity.normalized)
        && (!(org || place) || register.is_repeatedly_personal(&entity.normalized))
    {
        return Kind::Person;
    }

    let whole = words.join(" ");
    if pack.place_names.contains(&whole.as_str()) {
        return Kind::Place;
    }
    if pack.thing_names.contains(&whole.as_str()) || pack.temporal_names.contains(&whole.as_str()) {
        return Kind::Thing;
    }
    if org {
        return Kind::Org;
    }
    if place {
        return Kind::Place;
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
