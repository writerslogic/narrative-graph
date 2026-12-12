//! Tests run on invented text. The model-free ones use a one-node ONNX graph that has the
//! profile's input names but computes nothing, so they cover loading, limits, window
//! preparation and decoding; `SPEAKER_MODEL_DIR` points the ignored test at a real export.

use super::*;
use crate::joint::runtime::{choose, pick, INPUTS, MAX_ROSTER};
use crate::narrative_model::NarrativeFailureKind;
use crate::speaker_model::SpeakerQuantization;
use crate::CharacterProfile;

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
    graph_with_output(input_names, "out")
}

fn graph_with_output(input_names: &[&str], output: &str) -> Vec<u8> {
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
    bytes_field(2, output.as_bytes(), &mut node);
    bytes_field(4, b"Identity", &mut node);
    let mut graph = Vec::new();
    bytes_field(1, &node, &mut graph);
    bytes_field(2, b"stub", &mut graph);
    for name in input_names {
        bytes_field(11, &value_info(name), &mut graph);
    }
    bytes_field(12, &value_info(output), &mut graph);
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
    scorer("stub")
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

fn load(model: &[u8]) -> Result<SpeakerModel, NarrativeModelError> {
    let tokenizer = tokenizer();
    SpeakerModel::from_bytes(&manifest(model, &tokenizer), model, &tokenizer)
}

#[test]
fn a_graph_the_runtime_cannot_read_its_scores_from_is_incompatible() {
    let outputs = (
        NarrativeFailureKind::Incompatible,
        "speaker_model_outputs".into(),
    );
    let inputs = (
        NarrativeFailureKind::Incompatible,
        "speaker_model_inputs".into(),
    );
    // No output, an output that is not the speaker head, and a head of the wrong type and rank.
    for model in [
        scoring_graph_with("none", |_| {}, &[]),
        scoring_graph_with("renamed", |_| {}, &["scores"]),
        graph_with_output(&INPUTS, "speaker"),
    ] {
        assert_eq!(error(load(&model)), outputs);
    }
    // Inputs with the right names but another element type or rank.
    let edits: [fn(&mut Table); 3] = [
        |inputs| inputs[0].1 = 6,
        |inputs| inputs[6].1 = 7,
        |inputs| inputs[4].2.push(Ok(1)),
    ];
    for edit in edits {
        let model = scoring_graph_with("inputs", edit, &["speaker"]);
        assert_eq!(error(load(&model)), inputs);
    }
}

#[test]
fn a_window_of_one_quotation_runs_with_a_pairwise_head_in_the_graph() {
    let model = load(&scoring_graph_with("pairs", |_| {}, &["speaker", "pairs"])).unwrap();
    let analysis = model
        .analyze("Mrs. \u{c9}lodie Varga met Mr. Tomas Brandt. \u{201c}Good morning,\u{201d} said \u{c9}lodie.\n")
        .unwrap();
    assert_eq!((analysis.windows, analysis.quotes.len()), (1, 1));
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

#[test]
fn a_long_s_in_a_role_word_or_a_title_does_not_panic() {
    let model = stub();
    for text in [
        "The nur\u{17f}e Orla Venn waited. \u{201c}Is it late?\u{201d} asked the nur\u{17f}e.\n",
        "Mademoi\u{17f}elle Quill met Mr. Tomas Brandt. \u{201c}Good day,\u{201d} said Mademoi\u{17f}elle Quill.\n",
        "The \u{17f}ervant bowed. General Brandt nodded. \u{201c}Go,\u{201d} said the general.\n",
    ] {
        model.plan(text).unwrap();
    }
}

/// The first choice of every window's roster, with probability `0.5`.
fn first_roster(plan: &SpeakerPlan) -> Vec<Vec<WindowChoice>> {
    plan.windows
        .iter()
        .map(|window| {
            let window = &window.scene;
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
    let analysis = plan.assemble(&first_roster(&plan));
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
    assert_eq!(character.name, "Mrs. Élodie Varga");
    assert_eq!(character.aliases, ["Élodie"]);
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
    let analysis = plan.assemble(&first_roster(&plan));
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
        assert!(plan.windows[quote.window.unwrap()]
            .scene
            .roster
            .contains(&analysis.characters[speaker].id));
    }
}

#[test]
fn every_quotation_is_in_exactly_one_window() {
    let model = stub();
    let plan = model.plan(&long_text()).unwrap();
    assert!(plan.windows.len() > 2);
    for site in &plan.sites {
        let carriers = plan
            .windows
            .iter()
            .filter(|window| window.scene.turns.contains(&site.turn))
            .count();
        assert_eq!(carriers, 1, "turn {}", site.turn);
    }
    let carried: usize = plan
        .windows
        .iter()
        .map(|window| window.scene.turns.len())
        .sum();
    assert_eq!(carried, plan.sites.len());
}

#[test]
fn a_quotation_keeps_its_most_probable_decision() {
    let model = stub();
    let text = long_text();
    let plan = model.plan(&text).unwrap();
    let turn = plan.windows[0].scene.turns[0];
    let choice = |speaker: &str, probability| WindowChoice {
        turn,
        speaker: speaker.into(),
        probability,
    };
    let mut results = first_roster(&plan);
    results[0] = vec![choice("tomas_brandt", 0.6)];
    let quote = |results: &[Vec<WindowChoice>]| {
        let analysis = plan.assemble(results);
        let site = plan
            .sites
            .iter()
            .position(|site| site.turn == turn)
            .unwrap();
        let quote = analysis.quotes[site].clone();
        (
            analysis.characters[quote.speaker.unwrap()].id.clone(),
            quote.window.unwrap(),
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
    let analysis = plan.assemble(&empty);
    assert_eq!(analysis.quotes.len(), 4);
    assert!(analysis.quotes.iter().all(|quote| quote.speaker.is_none()
        && quote.probability == 0.0
        && quote.window == Some(0)));
}

#[test]
fn an_unscored_quotation_names_its_first_window() {
    let model = stub();
    let text = long_text();
    let plan = model.plan(&text).unwrap();
    let analysis = plan.assemble(&vec![Vec::new(); plan.windows.len()]);
    assert_eq!(analysis.quotes.len(), 180);
    for (quote, site) in analysis.quotes.iter().zip(&plan.sites) {
        let first = plan
            .windows
            .iter()
            .position(|window| window.scene.turns.contains(&site.turn));
        assert!(quote.speaker.is_none() && quote.probability == 0.0);
        assert_eq!(quote.window, first);
    }
    assert!(analysis.quotes.iter().any(|quote| quote.window > Some(0)));
}

/// Invented text with one quotation far longer than a window body, between two short ones.
fn text_with_a_very_long_quotation() -> String {
    let speech = "the barley is stored and the mill is quiet. ".repeat(400);
    format!(
        "Mrs. Élodie Varga met Mr. Tomas Brandt at the mill. “Good morning,” said Élodie.\n\n“{speech}” said Tomas.\n\n“Then we wait,” said Tomas.\n"
    )
}

#[test]
fn a_quotation_longer_than_a_window_is_listed_unscored() {
    let model = stub();
    let text = text_with_a_very_long_quotation();
    let plan = model.plan(&text).unwrap();
    let analysis = plan.assemble(&first_roster(&plan));
    let spans: Vec<_> = analysis
        .quotes
        .iter()
        .map(|quote| (quote.end - quote.start, &text[quote.start..quote.start + 3]))
        .collect();
    assert_eq!(analysis.quotes.len(), 3, "{spans:?}");
    let long = &analysis.quotes[1];
    assert!(long.end - long.start > 16_000);
    assert!(analysis.quotes[0].end <= long.start && long.end <= analysis.quotes[2].start);
    assert_eq!(
        (long.speaker, long.probability, long.window),
        (None, 0.0, None),
        "no window carried it"
    );
    for scored in [&analysis.quotes[0], &analysis.quotes[2]] {
        assert!(scored.speaker.is_some() && scored.window.is_some());
    }
    let carried: usize = plan
        .windows
        .iter()
        .map(|window| window.scene.turns.len())
        .sum();
    assert_eq!(carried, 2);
}

/// Two invented speakers who trade the lead: the first half reports Tomas, the second Élodie, so
/// the windows of the second half list the cast in the other order.
fn two_voices() -> String {
    let part = |lead: &str| -> String {
        (0..120)
            .map(|index| {
                format!(
                    "Mrs. Élodie Varga and Mr. Tomas Brandt walked past mill number {index}.\n\n“Is the wheat ready?” asked {lead}.\n\n“It is,” said {lead}, “but the cart is late.”\n\n"
                )
            })
            .collect::<String>()
    };
    part("Tomas") + &part("Élodie")
}

fn slot(window: &Scene, id: &str) -> usize {
    window.roster.iter().position(|slot| slot == id).unwrap()
}

/// A window's logits with `strength` on the slots `chosen` names and `0` elsewhere, padding
/// slots included.
fn favour(window: &Scene, chosen: &[(usize, f32)]) -> Vec<Vec<f32>> {
    window
        .turns
        .iter()
        .map(|_| {
            let mut row = vec![0.0; MAX_ROSTER];
            for &(at, strength) in chosen {
                row[at] = strength;
            }
            row
        })
        .collect()
}

#[test]
fn a_character_in_different_slots_is_one_character() {
    let model = stub();
    let plan = model.plan(&two_voices()).unwrap();
    let ids: Vec<_> = plan.characters.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["tomas_brandt", "élodie_varga"]);
    for window in &plan.windows {
        assert!(window
            .scene
            .roster
            .iter()
            .all(|id| ids.contains(&id.as_str())));
    }
    let slots: Vec<_> = plan
        .windows
        .iter()
        .map(|window| slot(&window.scene, "élodie_varga"))
        .collect();
    assert!(slots.contains(&0) && slots.contains(&1), "{slots:?}");

    // Even windows pick Élodie and odd ones Tomas, each by its own slot.
    let results: Vec<_> = plan
        .windows
        .iter()
        .enumerate()
        .map(|(index, window)| {
            let id = if index % 2 == 0 {
                "élodie_varga"
            } else {
                "tomas_brandt"
            };
            let strength = 3.0 + 0.1 * index as f32;
            let window = &window.scene;
            choose(window, &favour(window, &[(slot(window, id), strength)]))
        })
        .collect();
    let analysis = plan.assemble(&results);
    assert_eq!(analysis.characters.len(), 2);
    for (quote, site) in analysis.quotes.iter().zip(&plan.sites) {
        let last = (0..plan.windows.len())
            .rev()
            .find(|&index| plan.windows[index].scene.turns.contains(&site.turn))
            .unwrap();
        assert_eq!(quote.window, Some(last));
        let expected = if last % 2 == 0 {
            "élodie_varga"
        } else {
            "tomas_brandt"
        };
        assert_eq!(analysis.characters[quote.speaker.unwrap()].id, expected);
    }
    // Quotations were decided in windows that list Élodie in each of the two slots.
    let decided: Vec<_> = analysis
        .quotes
        .iter()
        .map(|quote| slot(&plan.windows[quote.window.unwrap()].scene, "élodie_varga"))
        .collect();
    assert!(decided.contains(&0) && decided.contains(&1));
}

#[test]
fn a_padded_slot_is_never_the_speaker() {
    let model = stub();
    let plan = model.plan(SCENE).unwrap();
    let window = &plan.windows[0].scene;
    let real = window.roster.len();
    assert!(real < MAX_ROSTER);
    // The best score of every row is on the last, padded slot; the best real slot is the second.
    let logits = favour(window, &[(MAX_ROSTER - 1, 10.0), (1, 2.0), (0, 1.0)]);
    let choices = choose(window, &logits);
    assert_eq!(choices.len(), window.turns.len());
    for choice in &choices {
        assert_eq!(choice.speaker, window.roster[1]);
    }
    let mut results = vec![Vec::new(); plan.windows.len()];
    results[0] = choices;
    let analysis = plan.assemble(&results);
    for quote in &analysis.quotes {
        let speaker = quote.speaker.unwrap();
        assert!(window.roster.contains(&analysis.characters[speaker].id));
    }
}

fn row(scores: &[(usize, f32)]) -> Vec<f32> {
    let mut row = vec![-1.0e4; MAX_ROSTER];
    for &(slot, score) in scores {
        row[slot] = score;
    }
    row
}

#[test]
fn equal_scores_keep_the_earlier_roster_slot() {
    let logits = [
        row(&[(0, 1.0), (1, 1.0), (2, 0.0)]),
        row(&[(0, 0.0), (1, 2.0), (2, 2.0)]),
        // The tie is with a padded slot, which never wins.
        row(&[(0, 1.0), (1, 0.5), (3, 1.0)]),
    ];
    let slots: Vec<_> = pick(&logits, 3).iter().map(|&(slot, _)| slot).collect();
    assert_eq!(slots, [0, 1, 0]);
}

#[test]
fn a_one_slot_roster_always_picks_its_slot() {
    // The probability is a softmax over every slot, padding included: e^-5 / (1 + e^-5).
    let logits = [row(&[(0, 0.0), (1, 5.0)]), row(&[(0, 3.0)])];
    assert_eq!(pick(&logits, 1), [(0, 0.0067), (0, 1.0)]);
}

#[test]
fn quotation_decisions_compare_the_rounded_probability() {
    let model = stub();
    let plan = model.plan(&two_voices()).unwrap();
    // Windows 8 and 9 list the cast in opposite orders; window 9's first decision is given the
    // turn of window 8's, as if both carried that quotation.
    let (first, second) = (&plan.windows[8].scene, &plan.windows[9].scene);
    let shared = first.turns[0];
    // A two-slot softmax with the padding switched off: `x` on one slot gives about 0.5 + x / 4.
    let decide = |tomas: f32, elodie: f32| {
        let row = |window: &Scene, id: &str, x: f32| {
            let mut row = vec![-1.0e4; MAX_ROSTER];
            row[0] = 0.0;
            row[1] = 0.0;
            row[slot(window, id)] = x;
            vec![row; window.turns.len()]
        };
        let mut results = vec![Vec::new(); plan.windows.len()];
        results[8] = choose(first, &row(first, "tomas_brandt", tomas));
        results[9] = choose(second, &row(second, "élodie_varga", elodie));
        results[9].truncate(1);
        results[9][0].turn = shared;
        let analysis = plan.assemble(&results);
        let site = plan
            .sites
            .iter()
            .position(|site| site.turn == shared)
            .unwrap();
        let quote = &analysis.quotes[site];
        (
            analysis.characters[quote.speaker.unwrap()].id.clone(),
            quote.window.unwrap(),
            quote.probability,
        )
    };
    // 0.50001 against 0.50004: both are stored as 0.5, so the earlier window keeps the quotation.
    assert_eq!(decide(4.0e-5, 1.6e-4), ("tomas_brandt".into(), 8, 0.5));
    // 0.5004 against 0.5000 once rounded: the later window is more probable.
    assert_eq!(decide(4.0e-5, 1.6e-3), ("élodie_varga".into(), 9, 0.5004));
}

#[test]
fn the_canonical_name_is_the_cast_line_of_the_character() {
    let profile = |aliases: &[&str]| CharacterProfile {
        id: "mara_voss".into(),
        aliases: aliases.iter().map(|alias| (*alias).into()).collect(),
        gender: None,
        family: Vec::new(),
    };
    assert_eq!(canonical_name(None, "mara_voss"), "mara_voss");
    assert_eq!(
        canonical_name(Some(&profile(&[])), "mara_voss"),
        "mara_voss"
    );
    assert_eq!(
        canonical_name(Some(&profile(&[" ", "Mara \n Voss", "Mara"])), "mara_voss"),
        "Mara Voss"
    );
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
        // again; `analysis.quotes` lists every line of the passage, in order.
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

fn value_info(name: &str, element: u64, dims: &[Result<u64, &str>]) -> Vec<u8> {
    let mut shape = Vec::new();
    for dim in dims {
        let mut one = Vec::new();
        match dim {
            Ok(size) => varint_field(1, *size, &mut one),
            Err(symbol) => bytes_field(2, symbol.as_bytes(), &mut one),
        }
        bytes_field(1, &one, &mut shape);
    }
    let mut tensor = Vec::new();
    varint_field(1, element, &mut tensor);
    bytes_field(2, &shape, &mut tensor);
    let mut kind = Vec::new();
    bytes_field(1, &tensor, &mut kind);
    let mut info = Vec::new();
    bytes_field(1, name.as_bytes(), &mut info);
    bytes_field(2, &kind, &mut info);
    info
}

/// An ONNX model with the profile's inputs that scores each quotation from its own token span:
/// the `[1, quotes, 2]` span repeated across the 24 roster slots. Scores follow the quotations'
/// positions, so windows score differently, and `name` only tells models apart.
type Table = [(&'static str, u64, Vec<Result<u64, &'static str>>)];

fn scoring_graph(name: &str) -> Vec<u8> {
    scoring_graph_with(name, |_| {}, &["speaker"])
}

/// [`scoring_graph`] with its input table changed by `edit` and `outputs` declared in place of
/// the one `speaker` output; the scores are the first output, and the others repeat them.
fn scoring_graph_with(name: &str, edit: impl FnOnce(&mut Table), outputs: &[&str]) -> Vec<u8> {
    let (int, float, boolean) = (7, 1, 9);
    let (t, q, m) = (Err("tokens"), Err("quotes"), Err("mentions"));
    let mut inputs = [
        ("ids", int, vec![Ok(1), t]),
        ("quote", int, vec![Ok(1), q, Ok(2)]),
        ("name", int, vec![Ok(1), Ok(24), Ok(2)]),
        ("mention", int, vec![Ok(1), m, Ok(2)]),
        ("kind", int, vec![Ok(1), m]),
        ("linked", int, vec![Ok(1), m]),
        ("cue", boolean, vec![Ok(1), q, Ok(24), Ok(3)]),
        ("act", int, vec![Ok(1), q, Ok(2)]),
        ("st", int, vec![Ok(1), Ok(1), Ok(2)]),
        ("kn", int, vec![Ok(1), Ok(1), Ok(2)]),
        ("kn_char", int, vec![Ok(1), Ok(1)]),
        ("ctx", int, vec![Ok(1), Ok(1), Ok(2)]),
    ];
    edit(&mut inputs);
    assert!(inputs.iter().map(|input| input.0).eq(INPUTS));
    let mut cast = Vec::new();
    bytes_field(1, b"quote", &mut cast);
    bytes_field(2, b"spans", &mut cast);
    bytes_field(4, b"Cast", &mut cast);
    let mut to = Vec::new();
    bytes_field(1, b"to", &mut to);
    varint_field(3, 1, &mut to);
    varint_field(20, 2, &mut to);
    bytes_field(5, &to, &mut cast);
    let mut tile = Vec::new();
    bytes_field(1, b"spans", &mut tile);
    bytes_field(1, b"repeats", &mut tile);
    bytes_field(
        2,
        outputs.first().unwrap_or(&"unused").as_bytes(),
        &mut tile,
    );
    bytes_field(4, b"Tile", &mut tile);
    let mut repeats = Vec::new();
    varint_field(1, 3, &mut repeats);
    varint_field(2, 7, &mut repeats);
    bytes_field(8, b"repeats", &mut repeats);
    let raw: Vec<u8> = [1i64, 1, 12].iter().flat_map(|n| n.to_le_bytes()).collect();
    bytes_field(9, &raw, &mut repeats);
    let mut graph = Vec::new();
    bytes_field(1, &cast, &mut graph);
    bytes_field(1, &tile, &mut graph);
    bytes_field(2, name.as_bytes(), &mut graph);
    bytes_field(5, &repeats, &mut graph);
    if outputs.contains(&"pairs") {
        // A head over the quotations after the first, like the export's pairwise heads: with
        // one quotation its matrix product has no rows.
        let (mut slice, mut product) = (Vec::new(), Vec::new());
        for input in ["spans", "from", "to_end", "axis"] {
            bytes_field(1, input.as_bytes(), &mut slice);
        }
        bytes_field(2, b"rest", &mut slice);
        bytes_field(4, b"Slice", &mut slice);
        bytes_field(1, b"rest", &mut product);
        bytes_field(1, b"weights", &mut product);
        bytes_field(2, b"pairs", &mut product);
        bytes_field(4, b"MatMul", &mut product);
        bytes_field(1, &slice, &mut graph);
        bytes_field(1, &product, &mut graph);
        let constant = |name: &str, dims: &[u64], element: u64, raw: Vec<u8>| {
            let mut tensor = Vec::new();
            for &dim in dims {
                varint_field(1, dim, &mut tensor);
            }
            varint_field(2, element, &mut tensor);
            bytes_field(8, name.as_bytes(), &mut tensor);
            bytes_field(9, &raw, &mut tensor);
            tensor
        };
        let ints = |values: [i64; 1]| values.iter().flat_map(|n| n.to_le_bytes()).collect();
        for tensor in [
            constant("from", &[1], 7, ints([1])),
            constant("to_end", &[1], 7, ints([i64::from(i32::MAX)])),
            constant("axis", &[1], 7, ints([1])),
            constant("weights", &[2, 96], 1, vec![0; 2 * 96 * 4]),
        ] {
            bytes_field(5, &tensor, &mut graph);
        }
    }
    for (input, element, dims) in &inputs {
        bytes_field(11, &value_info(input, *element, dims), &mut graph);
    }
    for output in outputs {
        let shape = match *output {
            "pairs" => [Ok(1), Err("pairs"), Ok(96)],
            _ => [Ok(1), q, Ok(24)],
        };
        bytes_field(12, &value_info(output, float, &shape), &mut graph);
    }
    let mut opset = Vec::new();
    varint_field(2, 13, &mut opset);
    let mut model = Vec::new();
    varint_field(1, 8, &mut model);
    bytes_field(7, &graph, &mut model);
    bytes_field(8, &opset, &mut model);
    model
}

fn scorer(name: &str) -> SpeakerModel {
    scorer_with(name, tokenizer())
}

fn scorer_with(name: &str, tokenizer: Vec<u8>) -> SpeakerModel {
    let model = scoring_graph(name);
    SpeakerModel::from_bytes(&manifest(&model, &tokenizer), &model, &tokenizer).unwrap()
}

/// A word-level tokenizer that tells the words of the texts apart; anything else is unknown.
fn vocabulary(texts: &[&str]) -> Vec<u8> {
    let mut words = std::collections::BTreeSet::new();
    for text in texts {
        words.extend(
            text.split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty()),
        );
    }
    let vocab: Vec<String> = std::iter::once("\"[UNK]\":0".to_string())
        .chain(
            words
                .iter()
                .enumerate()
                .map(|(at, word)| format!("\"{word}\":{}", at + 1)),
        )
        .collect();
    format!(
        r#"{{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,
"pre_tokenizer":{{"type":"Whitespace"}},"post_processor":null,"decoder":null,
"model":{{"type":"WordLevel","vocab":{{{}}},"unk_token":"[UNK]"}}}}"#,
        vocab.join(",")
    )
    .into_bytes()
}

#[test]
fn the_model_and_its_steps_cross_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<SpeakerModel>();
    shared::<SpeakerPlan>();
    shared::<WindowResult>();
}

#[test]
fn a_window_key_follows_its_inputs_and_the_model() {
    let text = long_text();
    // One character changed in the last paragraph.
    let edited = text.replacen("mill number 89", "mill number 80", 1);
    let words = vocabulary(&[&text, &edited]);
    let model = scorer_with("first", words.clone());
    let plan = model.plan(&text).unwrap();
    let keys =
        |plan: &SpeakerPlan| -> Vec<[u8; 32]> { plan.windows().iter().map(|w| w.key).collect() };
    assert!(keys(&plan).len() > 2);
    assert_eq!(keys(&plan), keys(&model.plan(&text).unwrap()));
    assert_eq!(
        keys(&plan),
        keys(&scorer_with("first", words.clone()).plan(&text).unwrap())
    );

    // The first window is unchanged and the last, which carries the paragraph, is not.
    assert_ne!(text, edited);
    let after = keys(&model.plan(&edited).unwrap());
    let before = keys(&plan);
    assert_eq!(before.len(), after.len());
    assert_eq!(before[0], after[0]);
    assert_ne!(before.last(), after.last());

    // The same text under another model shares no key.
    let other = keys(&scorer_with("second", words).plan(&text).unwrap());
    assert!(before.iter().all(|key| !other.contains(key)));
}

#[test]
fn decode_takes_results_in_any_order() {
    let model = scorer("first");
    let text = long_text();
    let plan = model.plan(&text).unwrap();
    let mut results: Vec<_> = (0..plan.windows().len())
        .map(|index| model.run_window(&plan, index).unwrap())
        .collect();
    assert!(results.iter().any(|result| !result.picks.is_empty()));
    let analysis = model.analyze(&text).unwrap();
    assert_eq!(plan.decode(&results).unwrap(), analysis);
    results.reverse();
    assert_eq!(plan.decode(&results).unwrap(), analysis);
    results.rotate_left(2);
    assert_eq!(plan.decode(&results).unwrap(), analysis);
}

#[test]
fn windows_on_four_threads_equal_the_serial_run() {
    let model = scorer("first");
    let plan = model.plan(&long_text()).unwrap();
    let count = plan.windows().len();
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let (model, plan, results) = (&model, &plan, &results);
            scope.spawn(move || {
                for index in (thread..count).step_by(4) {
                    let result = model.run_window(plan, index).unwrap();
                    results.lock().unwrap().push(result);
                }
            });
        }
    });
    let results = results.into_inner().unwrap();
    assert_eq!(results.len(), count);
    let serial: Vec<_> = (0..count)
        .map(|index| model.run_window(&plan, index).unwrap())
        .collect();
    assert_eq!(
        plan.decode(&results).unwrap(),
        plan.decode(&serial).unwrap()
    );
    assert_eq!(
        plan.decode(&serial).unwrap(),
        model.analyze(&long_text()).unwrap()
    );
}

#[test]
fn decode_rejects_missing_duplicate_and_foreign_results() {
    let model = scorer("first");
    let plan = model.plan(&long_text()).unwrap();
    let results: Vec<_> = (0..plan.windows().len())
        .map(|index| model.run_window(&plan, index).unwrap())
        .collect();
    let rejected = |results: &[WindowResult]| error(plan.decode(results));
    let failure = |code: &str| (NarrativeFailureKind::Execution, code.to_string());

    assert_eq!(rejected(&results[1..]), failure("speaker_result_missing"));
    assert_eq!(rejected(&[]), failure("speaker_result_missing"));
    let mut twice = results.clone();
    twice.push(results[0].clone());
    assert_eq!(rejected(&twice), failure("speaker_result_duplicate"));

    // A result for the right index but another window's key, and one past the windows.
    let mut swapped = results.clone();
    swapped[0] = results[1].clone().at_window(0);
    assert_eq!(rejected(&swapped), failure("speaker_result_foreign"));
    let mut beyond = results.clone();
    beyond.push(results[0].clone().at_window(results.len()));
    assert_eq!(rejected(&beyond), failure("speaker_result_foreign"));

    // Results of another text's plan.
    let other = model.plan(SCENE).unwrap();
    let theirs: Vec<_> = (0..other.windows().len())
        .map(|index| model.run_window(&other, index).unwrap())
        .collect();
    assert_eq!(rejected(&theirs), failure("speaker_result_foreign"));
}

#[test]
fn a_window_runs_only_for_the_plan_of_its_model() {
    let (first, second) = (scorer("first"), scorer("second"));
    let plan = first.plan(SCENE).unwrap();
    let failure = |code: &str| (NarrativeFailureKind::Execution, code.to_string());
    assert_eq!(
        error(second.run_window(&plan, 0)),
        failure("speaker_plan_foreign")
    );
    assert_eq!(
        error(first.run_window(&plan, plan.windows().len())),
        failure("speaker_window_index")
    );
}

#[test]
#[ignore = "needs SPEAKER_MODEL_DIR: a directory holding manifest.json, model.onnx and tokenizer.json"]
fn a_real_export_gives_one_result_serial_reordered_and_threaded() {
    let dir = std::env::var_os("SPEAKER_MODEL_DIR").expect("SPEAKER_MODEL_DIR");
    let model = SpeakerModel::load(dir).unwrap();
    let text = long_text();
    let analysis = model.analyze(&text).unwrap();
    assert!(analysis.windows > 2);
    assert!(analysis.quotes.iter().any(|quote| quote.speaker.is_some()));

    let plan = model.plan(&text).unwrap();
    let count = plan.windows().len();
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let (model, plan, results) = (&model, &plan, &results);
            scope.spawn(move || {
                for index in (thread..count).step_by(4) {
                    let result = model.run_window(plan, index).unwrap();
                    results.lock().unwrap().push(result);
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    assert_eq!(plan.decode(&results).unwrap(), analysis);
    results.sort_by_key(|result| std::cmp::Reverse(result.index()));
    assert_eq!(plan.decode(&results).unwrap(), analysis);
}
