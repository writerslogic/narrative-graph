//! Tests run on invented text. The model-free ones use a one-node ONNX graph that has the
//! profile's input names but computes nothing, so they cover loading, limits, window
//! preparation and decoding; `SPEAKER_MODEL_DIR` points the ignored test at a real export.

use super::*;
use crate::joint::runtime::INPUTS;
use crate::narrative_model::NarrativeFailureKind;
use crate::speaker_model::SpeakerQuantization;

fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn varint_field(tag: u64, value: u64, out: &mut Vec<u8>) {
    varint(tag << 3, out);
    varint(value, out);
}

fn bytes_field(tag: u64, value: &[u8], out: &mut Vec<u8>) {
    varint(tag << 3 | 2, out);
    varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

/// An ONNX model whose graph takes the named int64 `[1, tokens]` inputs and passes the first
/// through to its output.
fn graph(input_names: &[&str]) -> Vec<u8> {
    let mut dims = Vec::new();
    let mut fixed = Vec::new();
    varint_field(1, 1, &mut fixed);
    bytes_field(1, &fixed, &mut dims);
    let mut symbolic = Vec::new();
    bytes_field(2, b"tokens", &mut symbolic);
    bytes_field(1, &symbolic, &mut dims);
    let mut tensor = Vec::new();
    varint_field(1, 7, &mut tensor);
    bytes_field(2, &dims, &mut tensor);
    let mut kind = Vec::new();
    bytes_field(1, &tensor, &mut kind);
    let value_info = |name: &str| {
        let mut info = Vec::new();
        bytes_field(1, name.as_bytes(), &mut info);
        bytes_field(2, &kind, &mut info);
        info
    };
    let mut node = Vec::new();
    bytes_field(1, input_names[0].as_bytes(), &mut node);
    bytes_field(2, b"out", &mut node);
    bytes_field(4, b"Identity", &mut node);
    let mut graph = Vec::new();
    bytes_field(1, &node, &mut graph);
    bytes_field(2, b"stub", &mut graph);
    for name in input_names {
        bytes_field(11, &value_info(name), &mut graph);
    }
    bytes_field(12, &value_info("out"), &mut graph);
    let mut opset = Vec::new();
    varint_field(2, 13, &mut opset);
    let mut model = Vec::new();
    varint_field(1, 8, &mut model);
    bytes_field(7, &graph, &mut model);
    bytes_field(8, &opset, &mut model);
    model
}

/// A word-level tokenizer; every word is unknown, which is enough to window a text.
fn tokenizer() -> Vec<u8> {
    br#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,
"pre_tokenizer":{"type":"Whitespace"},"post_processor":null,"decoder":null,
"model":{"type":"WordLevel","vocab":{"[UNK]":0},"unk_token":"[UNK]"}}"#
        .to_vec()
}

fn manifest(model: &[u8], tokenizer: &[u8]) -> Vec<u8> {
    SpeakerManifest::for_artifacts(model, tokenizer, SpeakerQuantization::None)
        .to_json()
        .unwrap()
        .into_bytes()
}

fn stub() -> SpeakerModel {
    let (model, tokenizer) = (graph(&INPUTS), tokenizer());
    SpeakerModel::from_bytes(&manifest(&model, &tokenizer), &model, &tokenizer).unwrap()
}

fn error(
    result: Result<impl std::fmt::Debug, NarrativeModelError>,
) -> (NarrativeFailureKind, String) {
    let error = result.unwrap_err();
    (error.kind, error.code)
}

#[test]
fn a_wrong_digest_is_incompatible() {
    let (model, tokenizer) = (graph(&INPUTS), tokenizer());
    let other = graph(&["x"]);
    let incompatible = NarrativeFailureKind::Incompatible;
    assert_eq!(
        error(SpeakerModel::from_bytes(
            &manifest(&other, &tokenizer),
            &model,
            &tokenizer
        )),
        (incompatible, "speaker_model_digest".into())
    );
    assert_eq!(
        error(SpeakerModel::from_bytes(
            &manifest(&model, b"other"),
            &model,
            &tokenizer
        )),
        (incompatible, "speaker_tokenizer_digest".into())
    );
    assert_eq!(
        error(SpeakerModel::from_bytes(b"{}", &model, &tokenizer)),
        (incompatible, "speaker_manifest_invalid".into())
    );
}

#[test]
fn a_graph_with_other_input_names_is_incompatible() {
    let tokenizer = tokenizer();
    let mut names = INPUTS.to_vec();
    names[1] = "quotes";
    for names in [names, vec!["ids"], INPUTS[..11].to_vec()] {
        let model = graph(&names);
        assert_eq!(
            error(SpeakerModel::from_bytes(
                &manifest(&model, &tokenizer),
                &model,
                &tokenizer
            )),
            (
                NarrativeFailureKind::Incompatible,
                "speaker_model_inputs".into()
            ),
            "{names:?}"
        );
    }
    let model = b"not an onnx file";
    assert_eq!(
        error(SpeakerModel::from_bytes(
            &manifest(model, &tokenizer),
            model,
            &tokenizer
        )),
        (
            NarrativeFailureKind::Incompatible,
            "speaker_model_load_failed".into()
        )
    );
    let model = graph(&INPUTS);
    let bad = b"not a tokenizer";
    assert_eq!(
        error(SpeakerModel::from_bytes(
            &manifest(&model, bad),
            &model,
            bad
        )),
        (
            NarrativeFailureKind::Incompatible,
            "speaker_tokenizer_invalid".into()
        )
    );
}

#[test]
fn a_missing_directory_is_unavailable() {
    let missing = std::env::temp_dir().join("speaker-model-directory-that-does-not-exist");
    assert_eq!(
        error(SpeakerModel::load(missing)),
        (
            NarrativeFailureKind::Unavailable,
            "model_file_missing".into()
        )
    );
}

#[test]
fn an_empty_text_is_an_execution_failure() {
    assert_eq!(
        error(stub().analyze("")),
        (NarrativeFailureKind::Execution, "speaker_text_empty".into())
    );
}

#[test]
fn the_text_limit_is_inclusive() {
    let model = stub();
    for length in [TEXT_LIMIT - 1, TEXT_LIMIT] {
        let analysis = model.analyze(&" ".repeat(length)).unwrap();
        assert_eq!(
            (analysis.windows, analysis.quotes.len()),
            (0, 0),
            "{length}"
        );
    }
    assert_eq!(
        error(model.analyze(&" ".repeat(TEXT_LIMIT + 1))),
        (NarrativeFailureKind::Execution, "speaker_text_limit".into())
    );
}

const SCENE: &str = "Mrs. Élodie Varga met Mr. Tomas Brandt at the mill. “Good morning,” said Élodie.\n\n“Is the wheat ready?” asked Mr. Brandt. Élodie nodded. “It is,” she said, “but the cart is late.”\n\nTomas laughed. “Then we wait,” he said.\n";

/// The first choice of every window's roster, with probability `0.5`.
fn first_roster(plan: &Plan) -> Vec<Vec<WindowChoice>> {
    plan.windows
        .iter()
        .map(|window| {
            window
                .turns
                .iter()
                .map(|&turn| WindowChoice {
                    turn,
                    speaker: window.roster[0].clone(),
                    probability: 0.5,
                })
                .collect()
        })
        .collect()
}

#[test]
fn offsets_are_byte_offsets_into_multi_byte_text() {
    let model = stub();
    let plan = model.plan(SCENE).unwrap();
    let analysis = plan.decode(&first_roster(&plan));
    assert!(analysis.windows >= 1);
    let quotes: Vec<_> = analysis
        .quotes
        .iter()
        .map(|quote| &SCENE[quote.start..quote.end])
        .collect();
    assert_eq!(
        quotes,
        [
            "“Good morning,”",
            "“Is the wheat ready?”",
            "“It is,” she said, “but the cart is late.”",
            "“Then we wait,”",
        ]
    );
    // The first quotation sits after multi-byte characters, so a character offset would differ.
    assert_ne!(
        analysis.quotes[0].start,
        SCENE.chars().position(|c| c == '“').unwrap()
    );
    let names = [
        "Élodie",
        "Élodie Varga",
        "Tomas",
        "Mr. Brandt",
        "Mr. Tomas Brandt",
    ];
    let character = analysis
        .characters
        .iter()
        .find(|character| character.id == "élodie_varga")
        .unwrap();
    assert!(!character.mentions.is_empty());
    for &(start, end) in &character.mentions {
        let surface = &SCENE[start..end];
        assert!(
            ["Mrs. Élodie Varga", "Élodie", "she"].contains(&surface),
            "{surface}"
        );
    }
    assert!(analysis
        .characters
        .iter()
        .flat_map(|character| &character.mentions)
        .all(|&(start, end)| names
            .iter()
            .chain(&["Mrs. Élodie Varga", "she", "he"])
            .any(|name| &SCENE[start..end] == *name)));
    assert_eq!(character.name, "Élodie");
    assert!(character.aliases.contains(&"Mrs. Élodie Varga".to_string()));
    assert!(!character.aliases.contains(&character.name));
}

/// A text of many invented paragraphs: enough tokens for several windows.
fn long_text() -> String {
    (0..90)
        .map(|index| {
            format!(
                "Mrs. Élodie Varga and Mr. Tomas Brandt walked past mill number {index}.\n\n“Is the wheat ready?” asked Tomas.\n\n“It is,” said Élodie, “but the cart is late.”\n\n"
            )
        })
        .collect()
}

#[test]
fn every_window_decodes_to_one_character_list() {
    let model = stub();
    let text = long_text();
    let plan = model.plan(&text).unwrap();
    assert!(plan.windows.len() > 2, "{} windows", plan.windows.len());
    let analysis = plan.decode(&first_roster(&plan));
    assert_eq!(analysis.windows, plan.windows.len());
    assert_eq!(analysis.quotes.len(), 180);
    let ids: Vec<_> = analysis.characters.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["tomas_brandt", "élodie_varga"]);
    let mut last = 0;
    for quote in &analysis.quotes {
        assert!(quote.start >= last);
        last = quote.end;
        assert!(text[quote.start..quote.end].starts_with('“'));
        assert!(text[quote.start..quote.end].ends_with('”'));
        let speaker = quote.speaker.unwrap();
        assert!(speaker < analysis.characters.len());
        assert!(plan.windows[quote.window]
            .roster
            .contains(&analysis.characters[speaker].id));
    }
}

#[test]
fn a_quotation_keeps_its_most_probable_decision() {
    let model = stub();
    let text = long_text();
    let plan = model.plan(&text).unwrap();
    let turn = plan.windows[0].turns[0];
    let choice = |speaker: &str, probability| WindowChoice {
        turn,
        speaker: speaker.into(),
        probability,
    };
    let mut results = first_roster(&plan);
    results[0] = vec![choice("tomas_brandt", 0.6)];
    let quote = |results: &[Vec<WindowChoice>]| {
        let analysis = plan.decode(results);
        let site = plan
            .sites
            .iter()
            .position(|site| site.turn == turn)
            .unwrap();
        let quote = analysis.quotes[site].clone();
        (
            analysis.characters[quote.speaker.unwrap()].id.clone(),
            quote.window,
        )
    };
    assert_eq!(quote(&results), ("tomas_brandt".into(), 0));
    results[1].push(choice("élodie_varga", 0.9));
    assert_eq!(quote(&results), ("élodie_varga".into(), 1));
    results[2].push(choice("tomas_brandt", 0.9));
    assert_eq!(
        quote(&results),
        ("élodie_varga".into(), 1),
        "a tie keeps the earlier window"
    );
}

#[test]
fn a_quotation_without_a_decision_has_no_speaker() {
    let model = stub();
    let plan = model.plan(SCENE).unwrap();
    let empty = vec![Vec::new(); plan.windows.len()];
    let analysis = plan.decode(&empty);
    assert_eq!(analysis.quotes.len(), 4);
    assert!(analysis
        .quotes
        .iter()
        .all(|quote| quote.speaker.is_none() && quote.probability == 0.0 && quote.window == 0));
}

#[test]
#[ignore = "needs SPEAKER_MODEL_DIR: a directory holding manifest.json, model.onnx and tokenizer.json"]
fn a_real_export_names_the_speakers_of_a_scene() {
    let dir = std::env::var_os("SPEAKER_MODEL_DIR").expect("SPEAKER_MODEL_DIR");
    let model = SpeakerModel::load(dir).unwrap();
    let analysis = model.analyze(SCENE).unwrap();
    let speakers: Vec<_> = analysis
        .quotes
        .iter()
        .map(|quote| {
            let speaker = quote.speaker.map(|at| analysis.characters[at].id.as_str());
            assert!((0.0..=1.0).contains(&quote.probability));
            (&SCENE[quote.start..quote.end], speaker)
        })
        .collect();
    assert_eq!(
        speakers,
        [
            ("“Good morning,”", Some("élodie_varga")),
            ("“Is the wheat ready?”", Some("tomas_brandt")),
            (
                "“It is,” she said, “but the cart is late.”",
                Some("élodie_varga")
            ),
            ("“Then we wait,”", Some("tomas_brandt")),
        ]
    );
}

/// Runs `SpeakerModel::analyze` on the text of every `*.json` input in `SPEAKER_PARITY_IN`
/// (each holds a `text` field; the rest is ignored) and writes `pred-<stem>.json` to
/// `SPEAKER_PARITY_OUT` in the format of the scored joint predictions: `{stem: {turn: {name,
/// prob, span}}}`. A turn is the quotation's index among the passage's lines and `span` its
/// first quoted span in characters, so the files can be compared with, and merged like, the
/// predictions of the internal joint path.
#[test]
#[ignore = "needs SPEAKER_MODEL_DIR, SPEAKER_PARITY_IN and SPEAKER_PARITY_OUT"]
fn analyze_writes_the_scored_prediction_format() {
    let var = |name: &str| std::path::PathBuf::from(std::env::var_os(name).expect(name));
    let model = SpeakerModel::load(var("SPEAKER_MODEL_DIR")).unwrap();
    let out = var("SPEAKER_PARITY_OUT");
    std::fs::create_dir_all(&out).unwrap();
    let mut inputs: Vec<_> = std::fs::read_dir(var("SPEAKER_PARITY_IN"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    inputs.sort();
    for path in inputs {
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let input: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let text = input["text"].as_str().unwrap();
        let started = std::time::Instant::now();
        let analysis = model.analyze(text).unwrap();

        // The turn and character-offset span of each quotation come from preparing the text
        // again; `analysis.quotes` lists the passage's lines that some window carried, in order.
        let mut document = analyze_document(text, &Options::default()).unwrap();
        let source = Source::new(text);
        let mut anchors = Vec::new();
        let (passage, windows) =
            document_windows(&source, &mut document, &mut anchors, &model.tokenizer).unwrap();
        assert_eq!(windows.len(), analysis.windows, "{stem}");
        let mut turns = passage.lines.iter().enumerate();
        let mut rows = serde_json::Map::new();
        for quote in &analysis.quotes {
            let (turn, line) = turns
                .by_ref()
                .find(|(_, line)| {
                    source.byte_span(hull(&line.spoken_spans)) == [quote.start, quote.end]
                })
                .unwrap_or_else(|| panic!("{stem}: no line at {}..{}", quote.start, quote.end));
            let Some(speaker) = quote.speaker else {
                continue;
            };
            rows.insert(
                turn.to_string(),
                serde_json::json!({
                    "name": analysis.characters[speaker].id,
                    "prob": (quote.probability * 10_000.).round() / 10_000.,
                    "span": line.spoken_spans[0],
                }),
            );
        }
        eprintln!(
            "{stem}: {} quotes, {} with a speaker, {} windows, {:.0?}",
            analysis.quotes.len(),
            rows.len(),
            analysis.windows,
            started.elapsed()
        );
        let result = serde_json::json!({ stem.clone(): rows });
        std::fs::write(
            out.join(format!("pred-{stem}.json")),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
}
