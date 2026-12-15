//! End-to-end check of the narrative model on a local export. Weights are not
//! in the repository, so the test runs only when `NARRATIVE_GRAPH_NARRATIVE_MODEL`
//! names an export directory (`manifest.json`, `model.onnx`, `tokenizer.json`).
#![cfg(feature = "model")]

use narrative_graph::narrative_model::{NarrativeMentionKind, NarrativeModel};

const TEXT: &str = "Alice Bennet walked into the parlour and sat by the fire. \"Come in, Jane,\" said Alice to her sister. Jane Bennet looked up from her book. \"I will,\" she replied, closing it.";

fn span(needle: &str) -> (usize, usize) {
    let start = TEXT.find(needle).expect("needle present");
    (start, start + needle.len())
}

#[test]
fn a_local_export_yields_well_formed_mentions_clusters_and_speakers() {
    let Some(directory) = std::env::var_os("NARRATIVE_GRAPH_NARRATIVE_MODEL") else {
        eprintln!("skipping: NARRATIVE_GRAPH_NARRATIVE_MODEL is not set");
        return;
    };
    let model = NarrativeModel::load(directory).unwrap();
    let quotes = [span("\"Come in, Jane,\""), span("\"I will,\"")];
    let analysis = model.analyze(TEXT, &quotes).unwrap();
    assert_eq!(analysis.windows, 1);
    for entity in &analysis.entities {
        assert_eq!(&TEXT[entity.2..entity.3], entity.0);
    }
    let proper: Vec<_> = analysis
        .mentions
        .iter()
        .filter(|mention| mention.kind == NarrativeMentionKind::Proper)
        .map(|mention| &TEXT[mention.start..mention.end])
        .collect();
    assert!(proper.contains(&"Alice Bennet"), "{proper:?}");
    assert!(
        proper.iter().any(|name| name.starts_with("Jane")),
        "{proper:?}"
    );
    let pronouns = analysis
        .mentions
        .iter()
        .filter(|mention| mention.kind == NarrativeMentionKind::Pronoun)
        .count();
    assert_eq!(pronouns, 3, "her, her, she");
    // Which antecedent or speaker the model picks on a toy passage varies
    // between exports; the contract is that every decision is well-formed.
    for (index, mention) in analysis.mentions.iter().enumerate() {
        assert!(mention.cluster < analysis.cluster_names.len());
        assert!(mention
            .antecedent
            .map_or(true, |antecedent| antecedent < index));
        assert!((0.0..=1.0).contains(&mention.confidence));
        if mention.kind == NarrativeMentionKind::Proper {
            assert!(analysis.mention_name(index).is_some());
        }
    }
    assert_eq!(analysis.quotes.len(), 2);
    for (quote, expected) in analysis.quotes.iter().zip(quotes) {
        assert_eq!((quote.start, quote.end), expected);
        assert!((0.0..=1.0).contains(&quote.confidence));
        assert!(quote
            .speaker
            .map_or(true, |speaker| speaker < analysis.mentions.len()));
    }
}

#[test]
fn a_tampered_artifact_is_rejected_before_it_runs() {
    let Some(directory) = std::env::var_os("NARRATIVE_GRAPH_NARRATIVE_MODEL") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    let manifest = narrative_graph::narrative_model::NarrativeManifest::from_json(
        &std::fs::read(directory.join("manifest.json")).unwrap(),
    )
    .unwrap();
    let mut model = std::fs::read(directory.join("model.onnx")).unwrap();
    let tokenizer = std::fs::read(directory.join("tokenizer.json")).unwrap();
    model[0] ^= 1;
    let error = NarrativeModel::from_bytes(manifest, &model, &tokenizer).unwrap_err();
    assert_eq!(error.code, "model_digest_mismatch");
}
