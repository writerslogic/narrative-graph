use crate::heuristic::entities::coreference::role_gender;
use crate::heuristic::entities::register::Register;
use crate::heuristic::entities::EntityCandidate;
use crate::heuristic::pack::{among, lists, LanguagePack, Slot};
use crate::heuristic::segment::is_section;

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
    let whole = entity.text.as_str();
    let (first, rest) = whole.split_once(' ').unwrap_or((whole, ""));

    if entity.pronoun {
        return if lists(pack.neuter_pronouns, first) {
            Kind::Thing
        } else {
            Kind::Person
        };
    }
    if !rest.is_empty() && lists(pack.honorifics, first) {
        return Kind::Person;
    }
    // “No. 7” is a house.
    if whole == "No" && text[entity.end..].starts_with(['.', ' ']) {
        return Kind::Thing;
    }
    let counted = rest.bytes().all(|b| b"IVXLCDM0123456789".contains(&b));
    let numbered = !rest.is_empty() && counted;
    if numbered && among(&["fig", "no", "vol"], first)
        || (numbered || rest.is_empty()) && is_section(first, pack)
    {
        return Kind::Thing;
    }
    // “House of Ash” is a house.
    let named = whole.split_once(" of ").map_or(whole, |(head, _)| head);
    let head = named.rsplit(' ').next().unwrap_or(named);
    let org = !rest.is_empty() && lists(pack.org_heads, head);
    let place =
        !rest.is_empty() && (lists(pack.place_heads, head) || lists(pack.place_leads, first));
    // Pronoun or title evidence outranks name-list and head/lead classes, but one pronoun after
    // "Hollis Hall" may mean somebody else.
    if register.is_person(&entity.normalized)
        && (!(org || place) || register.is_repeatedly_personal(&entity.normalized))
    {
        return Kind::Person;
    }
    if lists(pack.place_names, whole) {
        return Kind::Place;
    }
    if lists(pack.thing_names, whole) || lists(pack.temporal_names, whole) {
        return Kind::Thing;
    }
    if org {
        return Kind::Org;
    }
    if place {
        return Kind::Place;
    }

    // “The Whistling Man” is a person in spite of the article.
    if whole
        .rsplit_once(' ')
        .is_some_and(|(_, head)| role_gender(&head.to_lowercase()).is_some())
    {
        return Kind::Person;
    }
    if register.is_thing(&entity.normalized) {
        return Kind::Thing;
    }
    let before = text[..entity.start].split_whitespace().next_back();
    if before.is_some_and(|w| lists(pack.determiners, w)) {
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
