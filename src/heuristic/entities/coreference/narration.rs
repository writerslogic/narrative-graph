use super::{words, Sentence};
use crate::heuristic::{
    dialogue,
    entities::{self, EntityCandidate},
    pack::LanguagePack,
};

pub(super) fn mentions(
    singles: &[[usize; 2]],
    sentence: &Sentence<'_>,
    pack: &LanguagePack,
    narrator: &str,
) -> Vec<EntityCandidate> {
    let mut mentions =
        entities::first_person_mentions(sentence.text, pack, narrator, &sentence.quotes);
    mentions.retain(|m| !inside_single_quote(singles, sentence.start + m.start));
    mentions
}

pub(super) fn inside_single_quote(singles: &[[usize; 2]], at: usize) -> bool {
    let i = singles.partition_point(|r| r[1] <= at);
    singles.get(i).is_some_and(|r| r[0] <= at)
}

pub(super) fn sustained_first_person(
    sentences: &[Sentence<'_>],
    single_quotes: &[[usize; 2]],
    pack: &LanguagePack,
) -> bool {
    let mut singles = single_quotes.iter().peekable();
    let mut narrative_sentences = 0;
    let mut first_person_sentences = 0;
    let mut singular_subjects = 0;
    let mut reporting_subjects = 0;
    let mut first = None;
    let mut last = 0;
    for sentence in sentences {
        if first.is_none() {
            if let Some((intro, _)) = sentence.text.split_once(':') {
                let mut document = false;
                let mut told_by_narrator = false;
                for (offset, w) in words(intro) {
                    if sentence.quotes.inside(offset) {
                        continue;
                    }
                    told_by_narrator |= w == "I" || w.eq_ignore_ascii_case("my");
                    document |= [
                        "diary",
                        "letter",
                        "account",
                        "memoir",
                        "testimony",
                        "journal",
                        "note",
                    ]
                    .iter()
                    .any(|kind| w.eq_ignore_ascii_case(kind));
                }
                if document && !told_by_narrator {
                    return false;
                }
            }
        }
        let mut words_outside = 0;
        let mut first_person = false;
        let mut subject = false;
        let mut report = false;
        for (offset, word) in words(sentence.text) {
            let at = sentence.start + offset;
            while singles.peek().is_some_and(|range| range[1] <= at) {
                singles.next();
            }
            if sentence.quotes.inside(offset) || singles.peek().is_some_and(|r| r[0] <= at) {
                continue;
            }
            words_outside += 1;
            let tail = &sentence.text[offset + word.len()..];
            if word == "I"
                && (tail.trim_start().starts_with(char::is_lowercase)
                    || tail.starts_with(['\'', '’']))
            {
                subject = true;
                first_person = true;
                if !sentence.quotes.ranges().is_empty() {
                    report |= dialogue::names_quoted_speaker(
                        sentence.text,
                        [offset, offset + 1],
                        &sentence.quotes,
                        pack,
                    );
                }
            } else if ["my", "mine", "myself", "me"]
                .iter()
                .any(|p| word.eq_ignore_ascii_case(p))
            {
                first_person = true;
            }
        }
        reporting_subjects += usize::from(report);
        if words_outside < 3 {
            continue;
        }
        if first_person {
            first.get_or_insert(narrative_sentences);
            last = narrative_sentences;
            first_person_sentences += 1;
            singular_subjects += usize::from(subject);
        }
        narrative_sentences += 1;
    }
    let Some(first) = first else {
        return false;
    };
    let sustained = first_person_sentences >= 3
        && (singular_subjects >= 2 || first_person_sentences >= 8)
        && first_person_sentences * 12 >= narrative_sentences
        && first <= narrative_sentences / 3
        && last >= (narrative_sentences - 1) * 2 / 3;
    sustained || (reporting_subjects > 0 && singular_subjects >= 2 && first_person_sentences >= 2)
}
