//! The closed word classes of the grammar reader. A token looks its classes up once, when it is
//! made, instead of scanning a list for every question asked about it.

use std::sync::OnceLock;

pub(super) type Classes = u32;

pub(super) const DETERMINER: Classes = 1;
pub(super) const ADVERB: Classes = 1 << 1;
pub(super) const TEMPORAL: Classes = 1 << 2;
pub(super) const TIME_UNIT: Classes = 1 << 3;
pub(super) const TIME_COUNT: Classes = 1 << 4;
pub(super) const OBJECT_PRONOUN: Classes = 1 << 5;
pub(super) const SUBJECT_PRONOUN: Classes = 1 << 6;
/// Conjunctions, prepositions and other words that cannot head a phrase.
pub(super) const FUNCTION: Classes = 1 << 7;
/// Words that end in “ed” and are not participles.
pub(super) const NOT_PARTICIPLE: Classes = 1 << 8;
pub(super) const IRREGULAR_PARTICIPLE: Classes = 1 << 9;
pub(super) const IRREGULAR_PAST: Classes = 1 << 10;
pub(super) const BE: Classes = 1 << 11;
pub(super) const HAVE: Classes = 1 << 12;
pub(super) const DO: Classes = 1 << 13;
pub(super) const POSSIBLE: Classes = 1 << 14;
pub(super) const NECESSARY: Classes = 1 << 15;
pub(super) const FUTURE: Classes = 1 << 16;
pub(super) const CONDITIONAL: Classes = 1 << 17;
pub(super) const INTERROGATIVE: Classes = 1 << 18;
pub(super) const ATTEMPT: Classes = 1 << 19;
pub(super) const OBJECT_CONTROL: Classes = 1 << 20;
pub(super) const COMMUNICATION: Classes = 1 << 21;
pub(super) const KNOWLEDGE: Classes = 1 << 22;
pub(super) const BELIEF: Classes = 1 << 23;
pub(super) const INTENTION: Classes = 1 << 24;
pub(super) const GOAL: Classes = 1 << 25;
pub(super) const COMMITMENT: Classes = 1 << 26;
pub(super) const RESOLUTION: Classes = 1 << 27;
pub(super) const CHANGE: Classes = 1 << 28;

const WORDS: &[(Classes, &str)] = &[
    (
        DETERMINER,
        "a an the this that these those each every some any no my your her his its \
         their our",
    ),
    (
        ADVERB,
        "still also just quite often always already perhaps even later maybe possibly \
         probably apparently allegedly supposedly",
    ),
    (
        TEMPORAL,
        "yesterday today tomorrow tonight later now soon midnight noon dawn dusk \
         afterward afterwards earlier previously meanwhile monday tuesday wednesday \
         thursday friday saturday sunday",
    ),
    (
        TIME_UNIT,
        "second seconds minute minutes hour hours day days week weeks month months year \
         years morning afternoon evening night",
    ),
    (
        TIME_COUNT,
        "a an one two three four five six seven eight nine ten several few",
    ),
    (
        OBJECT_PRONOUN,
        "me us him her them you it myself yourself himself herself itself ourselves \
         themselves",
    ),
    (
        SUBJECT_PRONOUN,
        "i we you he she it they someone everyone nobody nothing who",
    ),
    (
        FUNCTION,
        "and but or if then than because by of to with for from in at on after before \
         until as when where which what about above against near outside inside under \
         over behind beside along across up down",
    ),
    (
        NOT_PARTICIPLE,
        "hundred kindred sacred wicked naked rugged crooked aged beloved ragged jagged \
         wretched indeed thousand need seed weed speed greed heed reed creed",
    ),
    (
        IRREGULAR_PARTICIPLE,
        "broken driven eaten fallen frozen given taken written built bought caught held \
         left made put read sent set shut taught told won",
    ),
    (
        IRREGULAR_PAST,
        "became began blew broke came cut drew drove fell felt found gave got grew \
         heard hit kept knew laid lay led lost met paid ran rang rose awoke said sang \
         sat saw shook slept spoke stood struck took thought threw woke went withdrew wrote",
    ),
    (BE, "am is are was were be been being"),
    (HAVE, "has have had"),
    (DO, "do does did"),
    (POSSIBLE, "may might can could ca cannot"),
    (NECESSARY, "must should shall"),
    (FUTURE, "will wo"),
    (CONDITIONAL, "would"),
    (INTERROGATIVE, "ask asks asked wonder wonders wondered"),
    (
        ATTEMPT,
        "try tries tried attempt attempts attempted fail fails failed refuse refuses \
         refused",
    ),
    (
        OBJECT_CONTROL,
        "tell tells told ask asks asked order orders ordered persuade persuades \
         persuaded allow allows allowed invite invites invited urge urges urged force \
         forces forced remind reminds reminded instruct instructs instructed encourage \
         encourages encouraged want wants wanted expect expects expected require \
         requires required",
    ),
    (
        COMMUNICATION,
        "say says said tell tells told ask asks asked reply replied answer answered \
         announce announced warn warned report reported whisper whispered explain \
         explained shout shouted claim claims claimed deny denies denied order orders \
         ordered",
    ),
    (
        KNOWLEDGE,
        "know knows knew known learn learns learned learnt discover discovered realize \
         realized realise realised remember remembered",
    ),
    (
        BELIEF,
        "believe believes believed think thinks thought suspect suspects suspected \
         assume assumed doubt doubted",
    ),
    (
        INTENTION,
        "intend intends intended plan plans planned aim aims aimed",
    ),
    (
        GOAL,
        "want wants wanted hope hopes hoped wish wishes wished seek seeks sought",
    ),
    (
        COMMITMENT,
        "promise promises promised pledge pledges pledged vow vows vowed swear swore \
         agree agrees agreed",
    ),
    (
        RESOLUTION,
        "resolve resolves resolved decide decides decided settle settles settled",
    ),
    (CHANGE, "become becomes became"),
];

/// The most bytes a listed word can have, so that one fits a `u128` key.
const LONGEST: usize = 16;

fn key(word: &str) -> u128 {
    let mut bytes = [0; LONGEST];
    bytes[..word.len()].copy_from_slice(word.as_bytes());
    bytes.make_ascii_lowercase();
    u128::from_le_bytes(bytes)
}

/// The classes of `word` in any capitalization.
pub(super) fn of(word: &str) -> Classes {
    static TABLE: OnceLock<Vec<(u128, Classes)>> = OnceLock::new();
    if word.len() > LONGEST {
        return 0;
    }
    let table = TABLE.get_or_init(|| {
        let mut table: Vec<_> = WORDS
            .iter()
            .flat_map(|(class, words)| words.split_whitespace().map(|w| (key(w), *class)))
            .collect();
        table.sort_unstable();
        table.dedup_by(|next, kept| {
            let same = next.0 == kept.0;
            if same {
                kept.1 |= next.1;
            }
            same
        });
        table
    });
    let key = key(word);
    table
        .binary_search_by_key(&key, |entry| entry.0)
        .map_or(0, |i| table[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_has_every_class_that_lists_it_in_any_capitalization() {
        for (class, words) in WORDS {
            for word in words.split_whitespace() {
                assert!(of(word) & class != 0, "{word}");
                assert_eq!(of(word), of(&word.to_ascii_uppercase()), "{word}");
            }
        }
        let told = COMMUNICATION | OBJECT_CONTROL | IRREGULAR_PARTICIPLE;
        assert_eq!(of("Told"), told);
        for other in ["", "tol", "toldd", "tóld", "a-word-longer-than-any", "ſaid"] {
            assert_eq!(of(other), 0, "{other}");
        }
    }
}
