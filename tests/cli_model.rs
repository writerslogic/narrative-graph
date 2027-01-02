#![cfg(all(feature = "cli", feature = "model"))]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const TEXT: &str = "“It is late,” said Nora.\n";

/// The output of `document` with `model` as the installed model.
fn document(model: &Path, more: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_narrative-graph"))
        .args(["document", "-"])
        .args(more)
        .env("NARRATIVE_GRAPH_MODEL", model)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A run that fails early closes its input first.
    let _ = child.stdin.take().unwrap().write_all(TEXT.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn a_damaged_or_missing_model_is_an_error_unless_it_is_not_wanted() {
    let folder = std::env::temp_dir().join(format!("narrative-graph-cli-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), "{}").unwrap();
    for model in [folder.as_path(), Path::new("/no/such/folder")] {
        let failed = document(model, &[]);
        assert!(!failed.status.success() && failed.stdout.is_empty());
        let errors = String::from_utf8(failed.stderr).unwrap();
        assert!(errors.contains("--graph-only"), "{errors}");
        assert!(!document(model, &["--names-dialogue-only"]).status.success());
        let spans = document(model, &["--names-speech-only"]);
        assert!(
            spans.status.success(),
            "{}",
            String::from_utf8_lossy(&spans.stderr)
        );
        let expected =
            narrative_graph::analyze_names_and_speech(TEXT, &Default::default()).unwrap();
        assert_eq!(
            serde_json::from_slice::<narrative_graph::NamesAndSpeech>(&spans.stdout).unwrap(),
            expected
        );
    }
    let alone = document(Path::new("off"), &[]);
    assert!(alone.status.success() && !alone.stdout.is_empty());
    for more in [&["--graph-only"][..], &["--language", "italian"]] {
        assert!(document(&folder, more).status.success(), "{more:?}");
    }
    assert_eq!(document(&folder, &["--graph-only"]).stdout, alone.stdout);
    assert!(
        !document(&folder, &["--names-speech-only", "--names-dialogue-only"])
            .status
            .success()
    );
    std::fs::remove_dir_all(folder).unwrap();
}
