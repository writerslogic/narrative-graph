//! Tests run on invented text. The model is a small hand-made graph with the real one's inputs and
//! output: a person scores 1 where the text names them by the quotation, and nobody scores as much
//! as the best person. `DIALOGUE_MODEL_DIR` points the ignored test at a real one.

use super::*;
use crate::narrative_model::NarrativeFailureKind;
use crate::onnx_test::{bytes_field, value_info, varint_field};
use crate::{analyze_document, analyze_document_in, DocumentAnalysis, ResolvedSpeaker};

const TOKENS: u64 = 256;
const FLOAT: u64 = 1;
const INT64: u64 = 7;

/// A node that reads `inputs` along `axis`, with the attributes every such node takes.
fn node(kind: &str, inputs: &[&str], output: &str, axis: u64, keep: Option<u64>) -> Vec<u8> {
    let mut node = Vec::new();
    for input in inputs {
        bytes_field(1, input.as_bytes(), &mut node);
    }
    bytes_field(2, output.as_bytes(), &mut node);
    bytes_field(4, kind.as_bytes(), &mut node);
    let mut attribute = |name: &str, field: u64, kind: u64, value: u64| {
        let mut out = Vec::new();
        bytes_field(1, name.as_bytes(), &mut out);
        varint_field(field, value, &mut out);
        varint_field(20, kind, &mut out);
        bytes_field(5, &out, &mut node);
    };
    match keep {
        Some(keep) => {
            attribute("axes", 8, 7, axis);
            attribute("keepdims", 3, 2, keep);
        }
        None => attribute("axis", 3, 2, axis),
    }
    node
}

fn graph(tokens: u64, first: &str, output: &str) -> Vec<u8> {
    let (one, quotes, mentions) = (Ok(1), Err("q"), Err("m"));
    let inputs = [
        value_info(first, INT64, &[one, Ok(tokens)]),
        value_info("quote", INT64, &[one, quotes, Ok(2)]),
        value_info("name", INT64, &[one, Ok(24), Ok(2)]),
        value_info("mention", INT64, &[one, mentions, Ok(2)]),
        value_info("kind", INT64, &[one, mentions]),
        value_info("linked", INT64, &[one, mentions]),
        value_info("cue", FLOAT, &[one, quotes, Ok(24), Ok(3)]),
    ];
    let mut graph = Vec::new();
    for node in [
        node("ReduceMax", &["cue"], "people", 3, Some(0)),
        node("ReduceMax", &["people"], "nobody", 2, Some(1)),
        node("Concat", &["people", "nobody"], output, 2, None),
    ] {
        bytes_field(1, &node, &mut graph);
    }
    bytes_field(2, b"stub", &mut graph);
    for input in &inputs {
        bytes_field(11, input, &mut graph);
    }
    bytes_field(
        12,
        &value_info(output, FLOAT, &[one, quotes, Ok(25)]),
        &mut graph,
    );
    let mut opset = Vec::new();
    varint_field(2, 13, &mut opset);
    let mut model = Vec::new();
    varint_field(1, 8, &mut model);
    bytes_field(7, &graph, &mut model);
    bytes_field(8, &opset, &mut model);
    model
}

/// A word-level tokenizer; every word is unknown, which is enough to window a text.
const TOKENIZER: &[u8] = br#"{"version":"1.0","truncation":null,"padding":null,
"added_tokens":[{"id":1,"content":"[PAD]","single_word":false,"lstrip":false,"rstrip":false,
"normalized":false,"special":true}],
"normalizer":null,"pre_tokenizer":{"type":"Whitespace"},"post_processor":null,"decoder":null,
"model":{"type":"WordLevel","vocab":{"[UNK]":0,"[PAD]":1},"unk_token":"[UNK]"}}"#;

fn weights(model: f64, graph: f64, nobody: f64) -> JoinWeights {
    JoinWeights {
        model,
        graph,
        nobody,
    }
}

fn manifest(model: &[u8], weights: JoinWeights, threshold: f64) -> DialogueManifest {
    let window = [TOKENS as usize, 64];
    let mut manifest =
        DialogueManifest::for_artifacts(model, TOKENIZER, window, weights, threshold);
    manifest.padding_token_id = 1;
    manifest
}

fn model(weights: JoinWeights, threshold: f64) -> DialogueModel {
    let graph = graph(TOKENS, "ids", "speaker");
    let manifest = manifest(&graph, weights, threshold).to_json().unwrap();
    DialogueModel::from_bytes(manifest.as_bytes(), &graph, TOKENIZER).unwrap()
}

/// Several windows of tagged and untagged talk between two or three people.
fn chapter() -> String {
    let scene = "Mary Vane came into the kitchen, and John Hale looked up from his paper.\n\n\
        \"You are late,\" said John Hale.\n\n\"The train stood an hour at Dover.\"\n\n\
        \"Again?\"\n\n\"Again,\" said Mary Vane. She put down her bag.\n\n\
        The girl laughed. \"I told you so,\" said the girl.\n\n\
        \"Nobody asked you,\" John said to the girl.\n\n";
    scene.repeat(12)
}

fn read(model: &DialogueModel, text: &str, context: Context) -> DocumentAnalysis {
    let options = Options::default();
    let context = model.read(text, &options, context).unwrap();
    analyze_document_in(text, &options, &context).unwrap()
}

fn speakers(document: &DocumentAnalysis) -> Vec<Option<&str>> {
    let lines = document.dialogue.lines.iter();
    lines.map(|line| line.speaker.as_deref()).collect()
}

#[test]
fn graph_keeps_its_speakers_where_only_its_own_chances_count() {
    let text = chapter();
    let own = analyze_document(&text, &Options::default()).unwrap();
    let joined = read(
        &model(weights(0.0, 1.0, -100.0), 0.0),
        &text,
        Context::default(),
    );
    let named = speakers(&own).iter().flatten().count();
    assert!(named > 60, "{named} lines named");
    for (own, joined) in speakers(&own).iter().zip(speakers(&joined)) {
        assert!(own.is_none() || *own == joined, "{own:?} became {joined:?}");
    }
}

#[test]
fn a_line_that_is_likeliest_nobodys_has_no_speaker_and_no_measured_confidence() {
    let joined = read(
        &model(weights(1.0, 1.0, 100.0), 0.0),
        &chapter(),
        Context::default(),
    );
    assert!(!joined.dialogue.lines.is_empty());
    for line in &joined.dialogue.lines {
        assert_eq!((&line.speaker, line.confidence), (&None, None));
    }
}

#[test]
fn a_person_under_the_threshold_is_not_named() {
    let (sure, unsure) = (weights(1.0, 1.0, -1.0), 1.0);
    let joined = read(&model(sure, unsure), &chapter(), Context::default());
    assert!(speakers(&joined).iter().all(Option::is_none));
}

#[test]
fn the_same_text_reads_the_same_on_any_number_of_threads() {
    let (model, text) = (model(weights(0.4, 0.3, -0.9), 0.3), chapter());
    let one = read(&model, &text, Context::default().with_threads(1));
    let four = read(&model, &text, Context::default().with_threads(4));
    assert_eq!(
        serde_json::to_value(one).unwrap(),
        serde_json::to_value(four).unwrap()
    );
}

/// Four lines, of which Graph gives the third to Mary.
const TALK: &str = "Mary and John sat with Ruth.\n\n\"It is cold,\" said Mary.\n\n\
    \"It is,\" said John.\n\n\"Shut the door.\"\n\n\"I will,\" said John.\n";

fn decided(line: &str, speaker: Option<&str>, chance: Option<f32>) -> Decision {
    let start = TALK.find(line).unwrap();
    Decision {
        quotes: vec![[start, start + line.len()]],
        speaker: speaker.map(Into::into),
        chance,
        possible: speaker.map(|who| (who.into(), 0.9)).into_iter().collect(),
    }
}

fn analyze(context: &Context) -> DocumentAnalysis {
    analyze_document_in(TALK, &Options::default(), context).unwrap()
}

#[test]
fn a_decision_names_its_line_alone() {
    let own = analyze(&Context::default());
    assert_eq!(
        speakers(&own),
        [Some("mary"), Some("john"), Some("mary"), Some("john")]
    );
    let decisions = vec![decided("Shut the door.", Some("ruth"), Some(0.9))];
    let told = analyze(&Context::default().with_decisions(decisions));
    assert_eq!(
        speakers(&told),
        [Some("mary"), Some("john"), Some("ruth"), Some("john")]
    );
    let line = &told.dialogue.lines[2];
    assert_eq!(line.confidence, Some(0.9));
    assert_ne!(line.listener.as_deref(), Some("ruth"));
}

#[test]
fn speech_quoted_inside_a_line_keeps_its_own_decision() {
    let text = "Mary and John sat with Ruth.\n\n\u{201c}It is cold,\u{201d} said Mary.\n\n\
        \u{201c}I met Tom,\u{201d} said John. \u{201c}\u{2018}Shut the door,\u{2019} said Tom. \
        So I did.\u{201d}\n";
    let analyze = |context| analyze_document_in(text, &Options::default(), &context).unwrap();
    let own = analyze(Context::default());
    let expected = [Some("mary"), Some("john"), Some("tom")];
    assert_eq!(speakers(&own), expected);
    let decisions = own.dialogue.lines.iter().map(|line| Decision {
        quotes: line.spoken_spans.clone(),
        speaker: line.speaker.clone(),
        chance: Some(0.9),
        possible: Vec::new(),
    });
    let told = analyze(Context::default().with_decisions(decisions.collect()));
    assert_eq!(speakers(&told), expected);
}

#[test]
fn a_line_decided_to_be_nobodys_stays_nobodys() {
    let decisions = vec![decided("Shut the door.", None, None)];
    let told = analyze(&Context::default().with_decisions(decisions));
    assert_eq!(
        speakers(&told),
        [Some("mary"), Some("john"), None, Some("john")]
    );
}

#[test]
fn a_surer_speaker_from_the_caller_outweighs_a_decision() {
    let start = TALK.find("\"Shut the door.\"").unwrap();
    let told = |confidence: f32| {
        let speaker = ResolvedSpeaker {
            quote: [start, start + "\"Shut the door.\"".len()],
            speaker: "mary".into(),
            confidence,
        };
        let decisions = vec![decided("Shut the door.", Some("ruth"), Some(0.8))];
        let context = Context::default().with_resolved_speakers(vec![speaker]);
        let told = analyze(&context.with_decisions(decisions));
        told.dialogue.lines[2].speaker.clone()
    };
    assert_eq!(told(0.95).as_deref(), Some("mary"));
    assert_eq!(told(0.5).as_deref(), Some("ruth"));
}

#[test]
fn a_text_in_another_language_keeps_its_context() {
    let options = Options {
        language: Language::Spanish,
        ..Options::default()
    };
    let context = model(weights(1.0, 1.0, 0.0), 0.0)
        .read("—Hola —dijo María.", &options, Context::default())
        .unwrap();
    assert_eq!(format!("{context:?}"), format!("{:?}", Context::default()));
}

#[test]
fn a_cancelled_reading_stops() {
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let context = Context::default().with_cancellation(flag);
    let error = model(weights(1.0, 1.0, 0.0), 0.0)
        .read(TALK, &Options::default(), context)
        .unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str()),
        (NarrativeFailureKind::Execution, "dialogue_cancelled")
    );
}

#[test]
fn chances_are_weighed_and_the_first_of_equals_wins() {
    let joined = join(&[0.5, 0.25, 0.25], &[0.0, 1.0], &weights(1.0, 1.0, 0.0));
    let scores = [0.5 * 1e-4, 0.25, 0.25];
    let total: f64 = scores.iter().sum();
    for (joined, score) in joined.iter().zip(scores) {
        assert!((joined - score / total).abs() < 1e-12);
    }
    let first = likeliest([("a", 0.2), ("b", 0.4), ("c", 0.4)].into_iter());
    assert_eq!(first, Some(("b", 0.4)));
}

#[test]
fn a_manifest_that_does_not_fit_the_runtime_is_rejected() {
    let good = manifest(b"model", weights(0.4, 0.3, -0.9), 0.38);
    let json = good.to_json().unwrap();
    assert_eq!(DialogueManifest::from_json(json.as_bytes()).unwrap(), good);
    let changes = [
        ("schemaVersion", "2", "dialogue_manifest_version"),
        ("kind", "\"speaker_scorer\"", "dialogue_manifest_kind"),
        (
            "profile",
            "\"dialogue_model_v2\"",
            "dialogue_manifest_profile",
        ),
        ("modelSha256", "\"ab\"", "dialogue_manifest_digest"),
        ("maxTokens", "255", "dialogue_manifest_window"),
        ("maxTokens", "2049", "dialogue_manifest_window"),
        ("stride", "0", "dialogue_manifest_window"),
        ("stride", "97", "dialogue_manifest_window"),
        ("rosterSlots", "25", "dialogue_manifest_roster_slots"),
        ("paddingTokenId", "-1", "dialogue_manifest_padding"),
        ("inputs", "[\"ids\"]", "dialogue_manifest_inputs"),
        (
            "weights",
            "{\"model\":101,\"graph\":1,\"nobody\":0}",
            "dialogue_manifest_weights",
        ),
        ("threshold", "1.01", "dialogue_manifest_threshold"),
        ("extra", "1", "dialogue_manifest_invalid"),
    ];
    for (field, value, code) in changes {
        let mut changed: serde_json::Value = serde_json::from_str(&json).unwrap();
        changed[field] = serde_json::from_str(value).unwrap();
        let error = DialogueManifest::from_json(changed.to_string().as_bytes()).unwrap_err();
        assert_eq!(error.code, code, "{field} = {value}");
    }
}

#[test]
fn artifacts_that_do_not_belong_together_are_rejected() {
    let load = |manifest: &DialogueManifest, graph: &[u8], tokenizer: &[u8]| {
        let manifest = manifest.to_json().unwrap();
        let error = DialogueModel::from_bytes(manifest.as_bytes(), graph, tokenizer).unwrap_err();
        assert_eq!(error.kind, NarrativeFailureKind::Incompatible);
        error.code
    };
    let of = |graph: &[u8]| manifest(graph, weights(1.0, 1.0, 0.0), 0.0);
    let good = graph(TOKENS, "ids", "speaker");
    assert_eq!(
        load(&of(b"other"), &good, TOKENIZER),
        "dialogue_model_digest"
    );
    assert_eq!(load(&of(&good), &good, b"{}"), "dialogue_tokenizer_digest");
    assert_eq!(
        load(&of(b"none"), b"none", TOKENIZER),
        "dialogue_model_load_failed"
    );
    for (graph, code) in [
        (graph(TOKENS, "tokens", "speaker"), "dialogue_model_inputs"),
        (graph(TOKENS * 2, "ids", "speaker"), "dialogue_model_inputs"),
        (graph(TOKENS, "ids", "scores"), "dialogue_model_outputs"),
    ] {
        assert_eq!(load(&of(&graph), &graph, TOKENIZER), code);
    }
    let mut pads_with_a_word = of(&good);
    pads_with_a_word.padding_token_id = 0;
    assert_eq!(
        load(&pads_with_a_word, &good, TOKENIZER),
        "dialogue_manifest_padding"
    );
    let error = DialogueModel::load("no such directory").unwrap_err();
    assert_eq!(error.kind, NarrativeFailureKind::Unavailable);
}

/// Writes the chances the model gives each line of the texts in `DIALOGUE_IN`, one JSON object
/// with `key` and `text` a line, to `DIALOGUE_OUT`, to compare them with the ones it was trained
/// and judged with.
#[test]
#[ignore = "needs DIALOGUE_MODEL_DIR, DIALOGUE_IN and DIALOGUE_OUT"]
fn write_chances() {
    use std::io::Write;
    let path = |name| std::path::PathBuf::from(std::env::var_os(name).expect(name));
    let model = DialogueModel::load(path("DIALOGUE_MODEL_DIR")).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(path("DIALOGUE_OUT")).unwrap());
    for line in std::fs::read_to_string(path("DIALOGUE_IN"))
        .unwrap()
        .lines()
    {
        let input: serde_json::Value = serde_json::from_str(line).unwrap();
        let text = input["text"].as_str().unwrap();
        let rows = model
            .study(
                text,
                &Options::default(),
                &Context::default(),
                |windows, rows, people| {
                    let mut lines = Vec::new();
                    for (window, rows) in windows.iter().zip(rows) {
                        let named = |chances: &[f64]| -> serde_json::Map<_, _> {
                            let people = window.roster.iter().map(String::as_str).chain([""]);
                            people
                                .zip(chances)
                                .map(|(id, &chance)| (id.to_string(), chance.into()))
                                .collect()
                        };
                        let own = people.chances(window);
                        for ((&turn, row), own) in window.turns.iter().zip(rows).zip(&own) {
                            lines.push(serde_json::json!({
                                "key": input["key"],
                                "spans": people.line(turn).unwrap().spoken_spans,
                                "who": named(row),
                                "prior": named(own),
                            }));
                        }
                    }
                    lines
                },
            )
            .unwrap();
        for row in rows {
            writeln!(out, "{row}").unwrap();
        }
    }
}
