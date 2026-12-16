#![cfg(feature = "json")]

use narrative_graph::heuristic::{analyze_document_in, Context};
use narrative_graph::{analyze_document, DocumentAnalysis, Options, ResolvedSpeaker};

/// Two named people, then a voice that nothing in the text identifies.
const TEXT: &str = "Nora and Élodie met Victor by the gate. Élodie laughed.\n\n\
“It is late,” said Nora.\n\n“Then we should go.”\n\nThe bell rang twice across the empty yard, \
and all three of them looked up.\n\n“Who rang it?”\n";

fn read(context: &Context) -> DocumentAnalysis {
    analyze_document_in(TEXT, &Options::default(), context).unwrap()
}

#[test]
fn questions_cover_every_uncertain_line_once_and_mark_the_certain_ones() {
    let document = analyze_document(TEXT, &Options::default()).unwrap();
    let questions = document.speaker_questions(TEXT, 0.999);
    let asked: Vec<_> = questions
        .iter()
        .flat_map(|q| &q.lines)
        .map(|l| l.quote)
        .collect();
    let spoken: Vec<_> = document
        .dialogue
        .lines
        .iter()
        .map(|l| l.spoken_spans[0])
        .collect();
    assert_eq!(asked, spoken);
    let prompt = questions[0].prompt(TEXT);
    for mark in ["[1]“It is late", "[2]“Then we", "[3]“Who rang", "A = "] {
        assert!(prompt.contains(mark), "{prompt}");
    }

    let questions = document.speaker_questions(TEXT, 0.9);
    let known: Vec<_> = questions
        .iter()
        .flat_map(|q| &q.lines)
        .filter(|l| l.known.is_some())
        .collect();
    assert!(known.len() <= 1 && !known.iter().any(|l| l.quote != spoken[0]));
    assert!(document
        .speaker_questions(TEXT, 0.0)
        .iter()
        .all(|q| q.lines.iter().any(|l| l.known.is_none())));
}

#[test]
fn replies_are_read_by_line_and_letter() {
    let document = analyze_document(TEXT, &Options::default()).unwrap();
    let question = &document.speaker_questions(TEXT, 0.999)[0];
    let answers = |reply: &str| -> Vec<(usize, String)> {
        question
            .answers(reply, 0.7)
            .into_iter()
            .map(|a| {
                let line = question
                    .lines
                    .iter()
                    .position(|l| l.quote == a.quote)
                    .unwrap();
                (line + 1, a.speaker)
            })
            .collect()
    };
    let person = |i: usize| question.people[i].id.clone();
    assert_eq!(
        answers(r#"{"1":"A","3":"B"}"#),
        [(1, person(0)), (3, person(1))]
    );
    assert_eq!(answers("1: B\n2: ?\n"), [(1, person(1))]);
    // No such line, no such person, and no line at all.
    assert!(answers(r#"{"0":"A","9":"A","1":"Z"} A"#).is_empty());
}

#[test]
fn an_answer_is_weighed_against_the_reading() {
    let plain = read(&Context::default());
    let line = &plain.dialogue.lines[1];
    let (speaker, own) = (line.speaker.clone().unwrap(), line.confidence.unwrap());
    assert!(own < 0.97 && line.tag_span.is_none());
    let supplied = |who: &str, confidence| {
        let context = Context::default().with_resolved_speakers(vec![ResolvedSpeaker {
            quote: line.spoken_spans[0],
            speaker: who.into(),
            confidence,
        }]);
        read(&context).dialogue.lines[1].clone()
    };
    let agreed = supplied(&speaker, 0.9);
    assert_eq!(agreed.speaker.as_ref(), Some(&speaker));
    assert!(agreed.confidence.unwrap() > own && !agreed.supplied);

    let doubted = supplied("Nora", 0.01);
    assert_eq!(doubted.speaker.as_ref(), Some(&speaker));
    assert!(doubted.confidence.unwrap() <= own && !doubted.supplied);

    let replaced = supplied("Nora", 0.999);
    assert_eq!(replaced.speaker.as_deref(), Some("nora"));
    assert!(replaced.supplied);
}
