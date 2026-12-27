//! Whether a person is a woman or a man, weighed from every name they go by and every pronoun the
//! text gives them. The weights were fitted on labelled English fiction, so only a text whose
//! pronouns are English is weighed this way.

use super::given;
use crate::heuristic::referents::{MEN, WOMEN};
use crate::types::Gender;

/// Log odds at which a person's gender is taken as known: nine in ten.
const KNOWN: f32 = 2.2;

/// Pronoun evidence stops counting here, in hundredths of a logit.
const MOST_PRONOUNS: i32 = 1_000;

// Titles that neither the given names nor the nouns for people list. Sorted.
const MORE_MEN: &[&str] = &[
    "abbé", "dad", "daddy", "don", "emperor", "friar", "grandpa", "herr", "marquis", "papa",
    "rajah", "senor", "señor", "signor", "sultan", "viscount",
];
const MORE_WOMEN: &[&str] = &[
    "empress",
    "frau",
    "fräulein",
    "grandma",
    "madam",
    "madame",
    "mama",
    "mamma",
    "marchioness",
    "mlle",
    "mme",
    "senora",
    "senorita",
    "señora",
    "señorita",
    "signora",
    "signorina",
];
/// Offices that the period's fiction mostly gives to men. Sorted.
const OFFICES: &[&str] = &[
    "admiral",
    "banker",
    "captain",
    "cardinal",
    "chief",
    "colonel",
    "commander",
    "commissioner",
    "constable",
    "coroner",
    "corporal",
    "detective",
    "doc",
    "doctor",
    "dr",
    "engineer",
    "general",
    "governor",
    "inspector",
    "judge",
    "lawyer",
    "lieutenant",
    "magistrate",
    "major",
    "marshal",
    "minister",
    "officer",
    "pastor",
    "pope",
    "president",
    "professor",
    "rev",
    "reverend",
    "secretary",
    "senator",
    "sergeant",
    "sheriff",
    "skipper",
    "stranger",
];
/// Words before a name that say nothing about the person. Sorted.
const FILLERS: &[&str] = &["dear", "little", "my", "old", "poor", "young"];
/// Words that end the noun of a description: “the wife of the king” is a wife. Sorted.
const AFTER_NOUN: &[&str] = &[
    "and", "at", "behind", "beside", "by", "for", "from", "in", "near", "of", "on", "to", "who",
    "with",
];

/// What the letter that ends an unlisted first name adds, from “a” to “z”.
const ENDINGS: [f32; 26] = [
    1.33, -0.99, -3.26, -1.36, -0.35, -0.97, -0.32, -1.53, -1.00, -0.45, -2.01, -0.54, -1.97,
    -1.16, -1.25, -1.65, -0.50, -1.89, -0.67, -0.78, 0.87, -1.20, 0.32, -1.48, -0.02, -0.45,
];
const WEIGHTS: Weights = Weights {
    start: -0.56,
    woman: 0.43,
    man: -0.25,
    share: 2.86,
    title: 4.46,
    given: 5.48,
    other_title: 4.02,
    other_given: 1.12,
    office: -3.23,
};

struct Weights {
    start: f32,
    /// For each logit of pronouns for a woman or a man.
    woman: f32,
    man: f32,
    /// How one-sided the pronouns are.
    share: f32,
    /// A title or noun for a woman (or, below zero, a man) in the person's own name.
    title: f32,
    given: f32,
    /// The same in the other names they go by.
    other_title: f32,
    other_given: f32,
    office: f32,
}

/// What the words of one name say. A side is above zero for a woman and below for a man.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Words {
    title: i8,
    given: i8,
    office: bool,
    ending: Option<u8>,
}

fn listed(words: &[&str], word: &str) -> bool {
    words.binary_search(&word).is_ok()
}

fn side(gender: Option<Gender>) -> i8 {
    match gender {
        Some(Gender::Feminine) => 1,
        Some(Gender::Masculine) => -1,
        None => 0,
    }
}

/// The side of a title or a noun for a person.
fn title(word: &str) -> i8 {
    if listed(MORE_WOMEN, word) || listed(WOMEN, word) {
        1
    } else if listed(MORE_MEN, word) || listed(MEN, word) {
        -1
    } else if given::is_title(word) {
        side(given::gender(word))
    } else {
        0
    }
}

fn read(name: &str) -> Words {
    let lower = name.to_lowercase();
    let mut words: Vec<&str> = Vec::new();
    let mut described = false;
    for word in lower.split(|c: char| c == '_' || c == '.' || c.is_whitespace()) {
        if word.is_empty() {
            continue;
        }
        // “Mr. Bennet's wife” is described by what follows the owner.
        if ["'s", "’s", "'", "’"].iter().any(|end| word.ends_with(end)) {
            words.clear();
            described = true;
        } else {
            words.push(word);
        }
    }
    if matches!(
        words.first(),
        Some(&("a" | "an" | "the" | "his" | "her" | "their" | "our"))
    ) {
        described = true;
        words.remove(0);
    }
    let mut found = Words::default();
    if described {
        let noun = words
            .iter()
            .position(|word| listed(AFTER_NOUN, word))
            .unwrap_or(words.len());
        let words = &words[..noun];
        found.title = words
            .iter()
            .rev()
            .map(|word| title(word))
            .find(|&side| side != 0)
            .unwrap_or(0);
        found.office = words.iter().any(|word| listed(OFFICES, word));
        return found;
    }
    for word in words {
        if listed(OFFICES, word) {
            found.office = true;
        } else if title(word) != 0 {
            if found.title == 0 {
                found.title = title(word);
            }
        } else if !listed(FILLERS, word) {
            found.given = side(given::gender(word));
            found.ending = word.bytes().last().filter(u8::is_ascii_lowercase);
            break;
        }
    }
    found
}

/// Log odds that the person who goes by `names`, their own name first, is a woman. `pronouns` is
/// the evidence for a woman and for a man, in hundredths of a logit.
pub(super) fn odds<'a>(names: impl IntoIterator<Item = &'a str>, [woman, man]: [i32; 2]) -> f32 {
    let mut names = names.into_iter().map(read);
    let own = names.next().unwrap_or_default();
    let (mut titles, mut givens) = (0i32, 0i32);
    let (mut office, mut ending) = (own.office, own.ending);
    for other in names {
        titles += i32::from(other.title);
        givens += i32::from(other.given);
        office |= other.office;
        ending = ending.or(other.ending);
    }
    let all = woman.saturating_add(man).max(1) as f32;
    let counted = all.min(MOST_PRONOUNS as f32) / all / 100.0;
    let (woman, man) = (woman as f32, man as f32);
    let w = &WEIGHTS;
    let mut odds = w.start
        + w.woman * woman * counted
        + w.man * man * counted
        + w.share * (woman - man) / (woman + man + 60.0);
    if own.title != 0 {
        odds += w.title * f32::from(own.title);
    } else {
        odds += w.given * f32::from(own.given) + w.other_title * titles.signum() as f32;
        if own.given == 0 {
            odds += w.other_given * givens.signum() as f32;
        }
        if titles == 0 && office {
            odds += w.office;
        }
        if titles == 0 && own.given == 0 && givens == 0 {
            odds += ending.map_or(0.0, |letter| ENDINGS[usize::from(letter - b'a')]);
        }
    }
    // Pronouns that contradict a title were mostly tied to the wrong person: the title is right for
    // 96 in 100 people whose pronouns say otherwise. A title in another name of theirs settles it
    // only for a man, since “Mrs. Newland Archer” is not Newland Archer.
    match own.title {
        0 if own.given <= 0 && titles < 0 => settled(odds, -1),
        side => settled(odds, side),
    }
}

/// The odds with at least the side of a title known.
fn settled(odds: f32, side: i8) -> f32 {
    match side {
        1 => odds.max(KNOWN),
        -1 => odds.min(-KNOWN),
        _ => odds,
    }
}

/// The gender that log odds of being a woman make known.
pub(crate) fn known(odds: f32) -> Option<Gender> {
    if odds >= KNOWN {
        Some(Gender::Feminine)
    } else if odds <= -KNOWN {
        Some(Gender::Masculine)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_sorted() {
        for list in [MORE_MEN, MORE_WOMEN, OFFICES, FILLERS, AFTER_NOUN] {
            assert!(list.windows(2).all(|pair| pair[0] < pair[1]), "{list:?}");
        }
    }

    #[test]
    fn a_name_is_read_from_its_title_and_a_description_from_its_noun() {
        let title = |name| read(name).title;
        assert_eq!(title("mrs_john_king"), 1);
        assert_eq!(title("the Duke of Northborough"), -1);
        assert_eq!(title("Mr. Bennet's wife"), 1);
        assert_eq!(title("the wife of the king"), 1);
        // A surname that is also a trade is a surname.
        assert_eq!(title("daisy_miller"), 0);
        assert_eq!(read("daisy_miller").given, 1);
        assert!(read("captain_lucy_gray").title <= 0);
    }

    #[test]
    fn the_text_outweighs_a_guess_and_a_title_outweighs_both() {
        let of = |name, pronouns| known(odds([name], pronouns));
        assert_eq!(of("mrs_hall", [0, 0]), Some(Gender::Feminine));
        assert_eq!(of("sir_walter", [90, 0]), Some(Gender::Masculine));
        assert_eq!(of("vashti", [900, 40]), Some(Gender::Feminine));
        assert_eq!(of("winterbourne", [40, 900]), Some(Gender::Masculine));
        assert_eq!(of("quill", [0, 0]), None);
        assert_eq!(of("mr_hale", [900, 0]), Some(Gender::Masculine));
        let of = |names: [&str; 2]| known(odds(names, [900, 0]));
        assert_eq!(of(["hale", "Mr. Hale"]), Some(Gender::Masculine));
        assert_eq!(of(["anna_hale", "Mr. Hale"]), Some(Gender::Feminine));
        assert_eq!(
            known(odds(["newland_archer", "Mrs. Newland Archer"], [0, 900])),
            None
        );
    }
}
