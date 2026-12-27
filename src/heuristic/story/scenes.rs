use std::collections::{BTreeMap, BTreeSet};

use super::page::{Page, Sentence, Span};
use crate::{Movement, MovementKind, Presence, Scene, Thought};

/// Openings that move the story to another time.
const TIME_JUMPS: &[&str] = &[
    "the next morning",
    "the next day",
    "the next evening",
    "the next night",
    "the next afternoon",
    "next morning",
    "next day",
    "next evening",
    "next night",
    "the following morning",
    "the following day",
    "the following evening",
    "the following night",
    "the following week",
    "the morning after",
    "the day after",
    "the evening after",
    "that night",
    "that evening",
    "that afternoon",
    "early next morning",
    "late that night",
    "late that evening",
    "a week later",
    "a month later",
    "a year later",
    "an hour later",
    "some days later",
    "some weeks later",
    "some months later",
    "some time later",
    "a few days later",
    "a few weeks later",
    "a few months later",
    "a few hours later",
    "several days later",
    "several weeks later",
    "several months later",
    "years later",
    "months later",
    "weeks later",
    "two days later",
    "three days later",
    "two weeks later",
    "three weeks later",
    "two months later",
    "two hours later",
    "two years later",
    "three years later",
];
const PLACES: &[&str] = &[
    "room",
    "kitchen",
    "parlour",
    "parlor",
    "drawing-room",
    "dining-room",
    "bedroom",
    "library",
    "hall",
    "study",
    "garden",
    "house",
    "cottage",
    "church",
    "churchyard",
    "street",
    "road",
    "lane",
    "wood",
    "woods",
    "forest",
    "field",
    "fields",
    "beach",
    "shore",
    "ship",
    "deck",
    "cabin",
    "boat",
    "train",
    "carriage",
    "station",
    "inn",
    "tavern",
    "hotel",
    "shop",
    "store",
    "office",
    "school",
    "schoolroom",
    "barn",
    "stable",
    "yard",
    "terrace",
    "balcony",
    "park",
    "village",
    "town",
    "city",
    "castle",
    "tower",
    "prison",
    "cell",
    "hospital",
    "theatre",
    "theater",
    "restaurant",
    "café",
    "cafe",
    "bar",
    "attic",
    "cellar",
    "nursery",
    "chamber",
    "orchard",
    "camp",
    "tent",
    "bridge",
    "river",
    "mill",
    "farm",
    "court",
    "courtyard",
];
const ENTERS: &[&str] = &[
    "entered",
    "came in",
    "came into the room",
    "walked in",
    "walked into the room",
    "arrived",
    "went in",
    "stepped in",
    "rushed in",
    "hurried in",
    "burst in",
    "ran in",
    "came back",
    "returned",
    "strode in",
    "appeared at the door",
    "appeared in the doorway",
];
const LEAVES: &[&str] = &[
    "left the room",
    "left the house",
    "went out",
    "walked out",
    "departed",
    "went away",
    "walked away",
    "ran out",
    "rushed out",
    "hurried out",
    "hurried away",
    "ran away",
    "strode out",
    "stepped out",
    "took his leave",
    "took her leave",
    "took their leave",
    "drove away",
    "drove off",
    "rode away",
    "rode off",
    "quitted the room",
    "quit the room",
];
/// Verbs whose clause gives what somebody thinks.
const THINKS: &[&str] = &[
    "thought",
    "knew",
    "felt",
    "wondered",
    "believed",
    "supposed",
    "reflected",
    "realized",
    "realised",
    "remembered",
    "recollected",
    "hoped",
    "feared",
    "imagined",
    "fancied",
    "concluded",
    "suspected",
    "understood",
    "guessed",
    "decided",
];
const THOUGHT_OPENERS: &[&str] = &[
    "that", "if", "whether", "how", "what", "why", "where", "who", "when", "he", "she", "it",
    "they", "i", "there", "this",
];

pub(super) fn read(page: &Page) -> (Vec<Scene>, Vec<Movement>, Vec<Thought>) {
    let mut scenes: Vec<Scene> = Vec::new();
    let mut movements = Vec::new();
    let mut thoughts = Vec::new();
    let mut asides: Vec<(usize, Span)> = Vec::new();
    let mut minds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut told_by_self: BTreeMap<&str, usize> = BTreeMap::new();
    let mut parted = true;
    for paragraph in &page.paragraphs {
        if is_break(page.at(paragraph.span)) {
            parted = true;
            continue;
        }
        let jump = paragraph
            .sentences
            .first()
            .filter(|s| !s.spoken)
            .and_then(|s| TIME_JUMPS.iter().find_map(|jump| page.reads(s, 0, jump)));
        if parted || jump.is_some() {
            finish(&mut scenes, &minds, &told_by_self);
            minds.clear();
            told_by_self.clear();
            scenes.push(Scene {
                span: paragraph.span,
                time: jump,
                place: None,
                viewpoint: None,
                present: Vec::new(),
            });
            parted = false;
        }
        let index = scenes.len() - 1;
        let scene = &mut scenes[index];
        scene.span[1] = paragraph.span[1];
        for sentence in &paragraph.sentences {
            if sentence.spoken {
                continue;
            }
            if scene.place.is_none() {
                scene.place = place(page, sentence);
            }
            let mut told = false;
            for i in 0..sentence.words.len() {
                let word = page.lower(sentence.words[i]);
                if word == "i" && i + 1 < sentence.words.len() {
                    if let Some(me) = page.subject(sentence, i + 1) {
                        *told_by_self.entry(&me.id).or_default() += 1;
                    }
                }
                if THINKS.contains(&word.as_ref()) {
                    if let Some(person) = page.subject(sentence, i) {
                        *minds.entry(&person.id).or_default() += 1;
                        let next = sentence.words.get(i + 1).map(|&w| page.lower(w));
                        if next.is_some_and(|n| THOUGHT_OPENERS.contains(&n.as_ref()))
                            && !told
                            && sentence.words.len() > i + 3
                        {
                            told = true;
                            thoughts.push(Thought {
                                character: person.id.clone(),
                                span: page.rest(sentence, i + 1).unwrap_or(sentence.span),
                                cue: Some(sentence.words[i]),
                            });
                        }
                    }
                }
                movements.extend(movement(page, sentence, i, &word));
            }
            // A question in the narration belongs to the mind the scene follows.
            if !told && is_open_question(page.at(sentence.span)) && sentence.words.len() > 2 {
                asides.push((index, sentence.span));
            }
        }
    }
    finish(&mut scenes, &minds, &told_by_self);
    let mut questions = asides
        .into_iter()
        .filter_map(|(index, span)| Some((scenes[index].viewpoint.as_deref()?, span)))
        .peekable();
    if questions.peek().is_some() {
        // A first-person teller may be putting the question to the reader years later.
        let tellers: BTreeSet<_> = page
            .document
            .mentions
            .iter()
            .filter(|m| {
                m.span[1] - m.span[0] == 1 && page.at(m.span) == "I" && !page.is_spoken(m.span[0])
            })
            .map(|m| m.id.as_str())
            .collect();
        for (id, span) in questions {
            if !tellers.contains(id) {
                thoughts.push(Thought {
                    character: id.to_owned(),
                    span,
                    cue: None,
                });
            }
        }
    }
    thoughts.sort_by_key(|t| t.span);
    present(page, &mut scenes, &movements);
    (scenes, movements, thoughts)
}

fn is_open_question(sentence: &str) -> bool {
    sentence.ends_with('?') && !sentence.contains(['"', '“', '”'])
}

/// A line of marks alone, or a chapter heading.
fn is_break(paragraph: &str) -> bool {
    let line = paragraph.trim();
    if !line.contains(char::is_alphanumeric) {
        return true;
    }
    let first = line.split_whitespace().next().unwrap_or_default();
    let head = first.trim_end_matches('.').to_ascii_lowercase();
    !line.contains('\n')
        && line.len() < 80
        && (matches!(head.as_str(), "chapter" | "part" | "book" | "act" | "scene")
            && line.split_whitespace().count() < 12
            || line
                .trim_end_matches('.')
                .chars()
                .all(|c| "IVXLC".contains(c) || c.is_ascii_digit())
                && line != "I")
}

fn finish(
    scenes: &mut [Scene],
    minds: &BTreeMap<&str, usize>,
    told_by_self: &BTreeMap<&str, usize>,
) {
    let Some(scene) = scenes.last_mut() else {
        return;
    };
    let top = |counts: &BTreeMap<&str, usize>, floor: usize| {
        let total: usize = counts.values().sum();
        counts
            .iter()
            .max_by_key(|&(_, &n)| n)
            // One mind carries the scene only if it holds most of the thinking.
            .filter(|&(_, &n)| n >= floor && n * 3 >= total * 2)
            .map(|(&id, _)| id.to_owned())
    };
    scene.viewpoint = top(told_by_self, 2).or_else(|| top(minds, 2));
}

fn place(page: &Page, sentence: &Sentence) -> Option<Span> {
    (0..sentence.words.len()).find_map(|i| {
        let opens = matches!(
            page.lower(sentence.words[i]).as_ref(),
            "in" | "into" | "at" | "to" | "through" | "across" | "entered" | "reached"
        );
        let article = sentence.words.get(i + 1).map(|&w| page.lower(w))?;
        if !opens
            || !matches!(
                article.as_ref(),
                "the" | "his" | "her" | "a" | "an" | "their" | "my"
            )
        {
            return None;
        }
        let end = (i + 2..sentence.words.len().min(i + 5))
            .find(|&j| PLACES.contains(&page.lower(sentence.words[j]).as_ref()))?;
        let span = [sentence.words[i + 1][0], sentence.words[end][1]];
        (!page.at(span).contains([',', ';', ':'])).then_some(span)
    })
}

fn movement(page: &Page, sentence: &Sentence, index: usize, word: &str) -> Option<Movement> {
    static INDEX: std::sync::OnceLock<BTreeMap<&str, Vec<(&str, MovementKind)>>> =
        std::sync::OnceLock::new();
    let index_map = INDEX.get_or_init(|| {
        let mut map = BTreeMap::<_, Vec<_>>::new();
        for (phrases, kind) in [
            (ENTERS, MovementKind::Enters),
            (LEAVES, MovementKind::Leaves),
        ] {
            for &phrase in phrases {
                map.entry(phrase.split(' ').next().unwrap())
                    .or_default()
                    .push((phrase, kind));
            }
        }
        map
    });
    let candidates = index_map.get(word)?;
    let read = |kind: MovementKind| {
        let phrases = candidates;
        phrases
            .iter()
            .filter(|(_, k)| *k == kind)
            .filter_map(|(phrase, _)| page.reads(sentence, index, phrase))
            .max_by_key(|span| span[1])
    };
    let (kind, trigger) = read(MovementKind::Enters)
        .map(|span| (MovementKind::Enters, span))
        .or_else(|| read(MovementKind::Leaves).map(|span| (MovementKind::Leaves, span)))?;
    // Somebody who had left, or would arrive, does not move now.
    let before = index
        .checked_sub(1)
        .map(|b| page.lower(sentence.words[b]))
        .unwrap_or_default();
    if matches!(
        before.as_ref(),
        "had" | "have" | "has" | "would" | "to" | "he'd" | "she'd"
    ) {
        return None;
    }
    Some(Movement {
        character: page.distant_subject(sentence, index)?.id.clone(),
        kind,
        trigger,
        span: sentence.span,
    })
}

/// Whoever speaks, is spoken to, moves or does something in the narration of a scene is there.
fn present(page: &Page, scenes: &mut [Scene], movements: &[Movement]) {
    let sure = |chance: Option<f32>| chance.map_or(true, |c| c >= crate::WORTH_QUOTING);
    let mut seen: Vec<(Span, &str)> = movements
        .iter()
        .map(|m| (m.trigger, m.character.as_str()))
        .collect();
    for line in &page.document.dialogue.lines {
        let speaker = line.speaker.as_deref().filter(|_| sure(line.confidence));
        let listener = line
            .listener
            .as_deref()
            .filter(|_| sure(line.listener_confidence));
        seen.extend(
            speaker
                .into_iter()
                .chain(listener)
                .map(|id| (line.span, id)),
        );
    }
    for event in &page.document.propositions {
        let happens = event.utterance.is_none()
            && event.polarity == crate::Polarity::Asserted
            && event.factuality == crate::Factuality::Asserted
            && event.modality == crate::Modality::Actual;
        if !happens || page.is_spoken(event.predicate[0]) || page.is_past_perfect(event.predicate) {
            continue;
        }
        seen.extend(event.arguments.iter().filter_map(|argument| {
            let acts = argument.role == crate::SemanticRole::Agent;
            Some((argument.span, argument.entity.as_deref().filter(|_| acts)?))
        }));
    }
    seen.sort_unstable();
    let mut last_scene = BTreeMap::new();
    for (span, id) in seen {
        let after = scenes.partition_point(|s| s.span[0] <= span[0]);
        let Some(scene) = after.checked_sub(1).map(|i| &mut scenes[i]) else {
            continue;
        };
        if span[0] < scene.span[1] && last_scene.insert(id, after) != Some(after) {
            scene.present.push(Presence {
                character: id.to_owned(),
                evidence: span,
            });
        }
    }
}
