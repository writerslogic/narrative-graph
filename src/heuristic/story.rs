//! Reads [`Story`] evidence from a finished English document.

mod page;
mod scenes;
mod states;
mod turns;
mod voices;

use crate::{DocumentAnalysis, Story};
use std::collections::BTreeSet;

pub(super) fn read(
    text: &str,
    document: &DocumentAnalysis,
    supplied: &BTreeSet<[usize; 2]>,
    threads: usize,
    include_states: bool,
) -> Story {
    let page = page::Page::new(text, document);
    let (scenes, movements, thoughts, states, turns, voices) = std::thread::scope(|scope| {
        let worker = (include_states && threads > 1)
            .then(|| {
                std::thread::Builder::new()
                    .spawn_scoped(scope, || states::read(&page))
                    .ok()
            })
            .flatten();
        let (scenes, movements, thoughts) = scenes::read(&page);
        let turns = turns::read(text, document);
        let voices = voices::read(&page, &turns, &thoughts, supplied);
        let states = match worker {
            Some(handle) => handle
                .join()
                .unwrap_or_else(|err| std::panic::resume_unwind(err)),
            None if include_states => states::read(&page),
            None => states::States::default(),
        };
        (scenes, movements, thoughts, states, turns, voices)
    });
    Story {
        turns,
        scenes,
        movements,
        thoughts,
        feelings: states.feelings,
        knowledge: states.knowledge,
        traits: states.traits,
        possessions: states.possessions,
        untruths: states.untruths,
        voices,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        analyze_document, KnowledgeStep, MovementKind, Options, PossessionKind, Story, TraitKind,
        UntruthKind,
    };

    const TEXT: &str = "Mary Hale stood in the old kitchen. She was afraid of Tom Reed. Tom Reed was a carpenter. He had no idea that she had sold the farm.\n\n\"I was at home all night,\" Tom lied.\n\nMary wondered whether he would ever tell the truth. Tom found a letter and left the room.\n\nThe next morning Mary walked in the garden. Tom Reed was not angry.\n";

    fn story(text: &str) -> Story {
        analyze_document(text, &Options::default()).unwrap().story
    }

    #[test]
    fn a_scene_yields_its_place_people_and_states() {
        let story = story(TEXT);
        let at = |[a, b]: [usize; 2]| &TEXT[a..b];
        assert_eq!(story.scenes.len(), 2, "{:?}", story.scenes);
        assert_eq!(at(story.scenes[0].place.unwrap()), "the old kitchen");
        assert_eq!(at(story.scenes[1].time.unwrap()), "The next morning");
        assert_eq!(at(story.scenes[1].place.unwrap()), "the garden");
        assert_eq!(story.scenes[0].present.len(), 2);

        assert_eq!(story.feelings.len(), 1, "{:?}", story.feelings);
        assert_eq!(story.feelings[0].emotion, "fear");
        assert!(story.feelings[0].toward.is_some());
        assert_eq!(at(story.traits[0].value), "carpenter");
        assert_eq!(story.traits[0].kind, TraitKind::Job);
        assert_eq!(story.knowledge[0].step, KnowledgeStep::Unaware);
        assert_eq!(at(story.knowledge[0].content), "that she had sold the farm");
        assert_eq!(story.untruths[0].kind, UntruthKind::Lie);
        assert_eq!(at(story.untruths[0].cue), "lied");
        assert_eq!(
            at(story.thoughts[0].span),
            "whether he would ever tell the truth"
        );
        assert_eq!(at(story.possessions[0].thing), "a letter");
        assert_eq!(story.possessions[0].kind, PossessionKind::Finds);
        assert_eq!(story.movements[0].kind, MovementKind::Leaves);
        assert_eq!(at(story.movements[0].trigger), "left the room");
    }

    #[test]
    fn presence_keeps_the_first_evidence_in_each_scene() {
        let text = "Mary entered the room. Tom entered the room. Mary left the room.\n\nThe next morning Mary entered the room.";
        let result = story(text);
        let names = |index: usize| {
            result.scenes[index]
                .present
                .iter()
                .map(|p| p.character.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), ["mary", "tom"]);
        assert_eq!(names(1), ["mary"]);
        assert_eq!(result.scenes[0].present[0].evidence, [0, 4]);
        let start = text.rfind("Mary").unwrap();
        assert_eq!(result.scenes[1].present[0].evidence, [start, start + 4]);
    }

    #[test]
    fn a_quoted_first_person_can_have_questions_but_a_narrator_cannot() {
        let text = "Mary thought that Jane had returned. Mary wondered whether Jane was well. Where had Jane gone? Why did she leave? \"I left at dawn,\" Mary said. I walked back.";
        let mut doc = analyze_document(text, &Options::default()).unwrap();
        let questions = |doc: &crate::DocumentAnalysis| {
            super::read(text, doc, &Default::default(), 1, true)
                .thoughts
                .into_iter()
                .filter(|t| t.cue.is_none())
                .map(|t| t.character)
                .collect::<Vec<_>>()
        };
        let mut first = doc
            .mentions
            .iter()
            .find(|m| &text[m.span[0]..m.span[1]] == "I")
            .unwrap()
            .clone();
        assert_eq!(questions(&doc), ["mary", "mary"]);
        let start = text.rfind("I walked").unwrap();
        first.span = [start, start + 1];
        doc.mentions.push(first);
        assert!(questions(&doc).is_empty());
    }

    #[test]
    fn phrase_matching_keeps_original_spans_and_prefers_longer_cues() {
        let text = "Mary Hale CAME INTO THE ROOM. Mary Hale FOUND OUT THAT Tom Reed had lied. Mary Hale didn’t know that Tom Reed had left.";
        let result = story(text);
        let at = |[a, b]: [usize; 2]| &text[a..b];
        assert_eq!(at(result.movements[0].trigger), "CAME INTO THE ROOM");
        let cues = result
            .knowledge
            .iter()
            .map(|item| at(item.cue))
            .collect::<Vec<_>>();
        assert_eq!(cues, ["FOUND OUT THAT", "didn’t know"]);
    }

    #[test]
    fn what_is_denied_asked_or_supposed_is_not_reported() {
        let story = story(
            "Mary Hale looked at Tom Reed. Mary was not angry. Was Tom afraid? If Tom was rich, nobody knew. Tom had left the room before Mary came. Mary did not take the letter.\n",
        );
        assert!(story.feelings.is_empty(), "{:?}", story.feelings);
        assert!(story.traits.is_empty(), "{:?}", story.traits);
        assert!(story.movements.is_empty(), "{:?}", story.movements);
        assert!(story.possessions.is_empty(), "{:?}", story.possessions);
    }

    #[test]
    fn odd_text_is_read_without_a_fault() {
        for text in [
            "I",
            "So did I",
            "\"I\" I",
            "Tom -- I",
            "I.\n\n* * *\n\n’ I",
            "Éva’s I—I",
            "",
        ] {
            let _ = story(text);
        }
        story("Tom Reed and I went home. Nobody was as tired as I");
    }

    #[test]
    fn spaces_wider_than_a_byte_leave_every_span_on_a_character() {
        let text = format!(
            "{TEXT}\n\"Oh, Mr. Reed! Is it you?\" said Mary, in a low voice. \"Go, Tom.\"\n"
        );
        for space in ["\u{a0}", "\u{2003}", " \u{a0}"] {
            let text = text.replace(' ', space);
            let story = story(&text);
            assert!(!story.turns.is_empty());
            for scene in &story.scenes {
                assert!(text.get(scene.span[0]..scene.span[1]).is_some());
            }
        }
    }

    #[cfg(feature = "json")]
    #[test]
    fn stories_saved_before_a_field_existed_still_load() {
        let old: Story = serde_json::from_str(r#"{"turns":[]}"#).unwrap();
        assert_eq!(old, Story::default());
    }
}
