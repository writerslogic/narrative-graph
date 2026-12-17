//! Trains, scores and runs Universal Dependencies models.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use narrative_graph::ud::{
    evaluate, evaluate_tokens, read_conllu, Sentence, TrainingOptions, UdModel,
};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "narrative-graph-ud",
    about = "Train and run Universal Dependencies models"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Train a model on CoNLL-U files and score it on held-out files.
    Train {
        /// BCP 47 tag of the language.
        #[arg(long)]
        language: String,
        /// The treebanks and their licenses, stored in the model.
        #[arg(long)]
        provenance: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, num_args = 1.., required = true)]
        train: Vec<PathBuf>,
        /// Files scored after training.
        #[arg(long, num_args = 1..)]
        test: Vec<PathBuf>,
        #[arg(long, default_value_t = TrainingOptions::default().tagger_epochs)]
        tagger_epochs: usize,
        #[arg(long, default_value_t = TrainingOptions::default().parser_epochs)]
        parser_epochs: usize,
    },
    /// Score a model on CoNLL-U files.
    Evaluate {
        #[arg(long)]
        model: PathBuf,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Parse text files and print CoNLL-U-like lines, or with `--json` one line per file:
    /// `{"file", "words": [{"span", "lemma", "upos", "feats", "head", "deprel"}]}`.
    Parse {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
}

fn read(files: &[PathBuf]) -> Result<Vec<Sentence>> {
    let mut sentences = Vec::new();
    for file in files {
        let text =
            std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        sentences.extend(read_conllu(&text));
    }
    Ok(sentences)
}

fn report(model: &UdModel, name: &str, files: &[PathBuf]) -> Result<()> {
    for file in files {
        let sentences = read(std::slice::from_ref(file))?;
        let s = evaluate(model, &sentences);
        let (tokens, words) = evaluate_tokens(model, &sentences);
        println!(
            "{{\"set\":\"{name}\",\"file\":\"{}\",\"words\":{},\"upos\":{:.4},\"feats\":{:.4},\"lemma\":{:.4},\"uas\":{:.4},\"las\":{:.4},\"tokens_f1\":{:.4},\"words_f1\":{:.4}}}",
            file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            s.words, s.upos, s.feats, s.lemma, s.uas, s.las, tokens, words
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Train {
            language,
            provenance,
            out,
            train,
            test,
            tagger_epochs,
            parser_epochs,
        } => {
            let sentences = read(&train)?;
            let options = TrainingOptions {
                tagger_epochs,
                parser_epochs,
                ..TrainingOptions::default()
            };
            let model = UdModel::train(&language, &provenance, &sentences, options);
            std::fs::write(&out, model.to_bytes())
                .with_context(|| format!("writing {}", out.display()))?;
            eprintln!(
                "{} sentences, model {} bytes",
                sentences.len(),
                std::fs::metadata(&out)?.len()
            );
            report(&model, "test", &test)
        }
        Command::Evaluate { model, files } => {
            let model = UdModel::from_bytes(&std::fs::read(&model)?)?;
            report(&model, "evaluate", &files)
        }
        Command::Parse { model, json, files } => {
            let model = UdModel::from_bytes(&std::fs::read(&model)?)?;
            for file in files {
                let text = std::fs::read_to_string(&file)?;
                let words = model.parse(&text)?;
                if json {
                    let words: Vec<_> = words
                        .iter()
                        .map(|w| {
                            serde_json::json!({
                                "span": w.span,
                                "lemma": w.lemma,
                                "upos": w.upos,
                                "feats": w.feats,
                                "head": w.head,
                                "deprel": w.deprel,
                            })
                        })
                        .collect();
                    let line = serde_json::json!({ "file": file, "words": words });
                    println!("{line}");
                } else {
                    print_words(&words);
                }
            }
            Ok(())
        }
    }
}

fn print_words(words: &[narrative_graph::ud::UdWord]) {
    for (i, w) in words.iter().enumerate() {
        let head = w.head.map_or(0, |h| h + 1);
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            i + 1,
            w.form,
            w.lemma,
            w.upos,
            w.feats,
            head,
            w.deprel,
            w.sentence
        );
    }
}
