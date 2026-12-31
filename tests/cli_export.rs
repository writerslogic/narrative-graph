#![cfg(feature = "cli")]

use std::io::Write;
use std::process::{Command, Stdio};

const PASSAGE: &str = "Mira Voss married Tomas Reyes. Mira Voss is not Dara Quill's sister. \
Tomas Reyes married Mira Voss.\n";

fn render(format: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_narrative-graph"))
        .args(["extract", "-", "--format", format])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(PASSAGE.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

fn aggregates() -> Vec<narrative_graph::AggregateTriple> {
    narrative_graph::analyze(PASSAGE, &narrative_graph::Options::default())
        .unwrap()
        .aggregates
}

#[test]
fn dot_has_one_edge_per_aggregate_and_marks_denials() {
    let facts = aggregates();
    assert!(facts
        .iter()
        .any(|f| f.polarity == narrative_graph::Polarity::Denied));
    let dot = render("dot");
    assert!(dot.starts_with("digraph narrative {\n") && dot.ends_with("}\n"));
    let edges: Vec<_> = dot.lines().filter(|l| l.contains(" -> ")).collect();
    assert_eq!(edges.len(), facts.len());
    for f in &facts {
        let want = format!(
            "\"{}\" -> \"{}\" [label=\"{}\", weight={}",
            f.subject,
            f.object,
            f.relation,
            f.spans.len()
        );
        let line = edges.iter().find(|l| l.contains(&want)).unwrap();
        assert_eq!(
            line.contains("style=dashed"),
            f.polarity == narrative_graph::Polarity::Denied
        );
    }
    let nodes = dot.lines().filter(|l| l.ends_with("\";")).count();
    let mut names: Vec<_> = facts.iter().flat_map(|f| [&f.subject, &f.object]).collect();
    names.sort();
    names.dedup();
    assert_eq!(nodes, names.len());
    if let Ok(mut dot_cmd) = Command::new("dot")
        .arg("-Tsvg")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
    {
        dot_cmd
            .stdin
            .take()
            .unwrap()
            .write_all(dot.as_bytes())
            .unwrap();
        assert!(dot_cmd.wait().unwrap().success());
    }
}

#[test]
fn graphml_counts_match_the_aggregates() {
    let facts = aggregates();
    let xml = render("graphml");
    assert!(xml.starts_with("<?xml") && xml.trim_end().ends_with("</graphml>"));
    let nodes = xml.matches("<node ").count();
    let edges = xml.matches("<edge ").count();
    let mut names: Vec<_> = facts.iter().flat_map(|f| [&f.subject, &f.object]).collect();
    names.sort();
    names.dedup();
    assert_eq!(nodes, names.len());
    assert_eq!(edges, facts.len());
    let denied = facts
        .iter()
        .filter(|f| f.polarity == narrative_graph::Polarity::Denied)
        .count();
    assert_eq!(xml.matches("\"denied\">true<").count(), denied);
    assert_eq!(xml.matches("<data key=\"denied\">").count(), facts.len());
    assert_eq!(xml.matches("<graph ").count(), 1);
}

#[test]
fn scene_keeps_all_utf8_source_coordinates_in_one_envelope() {
    let text = "🦊. Elena said, “Wait.”";
    let mut child = Command::new(env!("CARGO_BIN_EXE_narrative-graph"))
        .args(["scene", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let scene: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(scene["schema"], 1);
    assert_eq!(
        scene["read"]["sections"],
        serde_json::json!([[0, text.len()]])
    );
    assert_eq!(scene["read"]["gaps"], serde_json::json!([]));
    assert_eq!(
        scene["turns"][0]["line"],
        scene["read"]["document"]["dialogue"]["lines"][0]
    );
    assert!(scene["turns"][0]["line"].is_object());
}
