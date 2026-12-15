use anyhow::Context;
use clap::{Parser, ValueEnum};
use narrative_graph::error::{NarrativeGraphError, TEXT_LIMIT};
use narrative_graph::heuristic::{
    analyze_document_with_hypotheses, analyze_document_with_resolution, QuoteMerging, Resolution,
};
use narrative_graph::{
    analyze_document_in, analyze_document_with_syntax, extract_candidate_triples, Language,
    Options, ResolvedMention, ResolvedSpeaker, Selection, SourcePassage, SyntaxInference,
    SyntaxToken,
};
mod export;

use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "narrative-graph")]
#[command(about = "Extract relational facts from prose")]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Parser, Debug)]
enum Command {
    /// Analyze a document and write its source evidence as JSON
    Document {
        /// Input file (or - for stdin)
        #[arg(value_name = "FILE")]
        input: PathBuf,

        /// Language of the text
        #[arg(long, value_enum, default_value_t = Lang::English)]
        language: Lang,

        /// Which statements reach candidates, aggregates and conflicts
        #[arg(long, value_enum, default_value_t = Level::Standard)]
        selection: Level,

        /// JSON identities resolved elsewhere, as {"narrator", "mentions", "speakers"} with
        /// half-open UTF-8 byte offsets. They fill what the text leaves unresolved
        #[arg(long, value_name = "FILE", conflicts_with_all = ["syntax", "resolution", "speaker_candidates"])]
        resolved: Option<PathBuf>,

        /// JSON dependency tokens with half-open UTF-8 byte offsets
        #[arg(long, value_name = "FILE")]
        syntax: Option<PathBuf>,

        /// Emit proposition evidence with owners from a JSON array of source passages
        #[arg(long, value_name = "FILE")]
        passages: Option<PathBuf>,

        /// Dependency decoding strategy
        #[arg(long, value_enum, default_value_t = SyntaxMode::Joint, requires = "syntax", hide = true)]
        syntax_mode: SyntaxMode,

        #[arg(long, value_enum, hide = true, conflicts_with = "syntax")]
        resolution: Option<ResolutionMode>,

        #[arg(long, value_enum, hide = true, requires = "resolution")]
        quote_merge: Option<MergeMode>,

        #[arg(long, hide = true, conflicts_with_all = ["syntax", "passages"])]
        speaker_candidates: bool,
    },
    /// Extract candidate triples from a file
    Extract {
        /// Input file (or - for stdin)
        #[arg(value_name = "FILE")]
        input: PathBuf,

        /// Minimum confidence threshold (0.0-1.0)
        #[arg(long, default_value = "0.0")]
        min_confidence: f32,

        /// Output format
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,

        /// Language of the text
        #[arg(long, value_enum, default_value_t = Lang::English)]
        language: Lang,

        /// Which statements to report
        #[arg(long, value_enum, default_value_t = Level::Standard)]
        selection: Level,

        /// Directory containing a local student checkpoint
        #[cfg(feature = "model")]
        #[arg(long, value_name = "DIRECTORY")]
        model: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Lang {
    English,
    Chinese,
    Spanish,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Level {
    /// Facts the narration states outright
    HighPrecision,
    /// Adds facts that characters state
    Standard,
    /// Adds possible, imagined and disputed claims
    Discovery,
}

impl From<Level> for Selection {
    fn from(level: Level) -> Self {
        match level {
            Level::HighPrecision => Self::HighPrecision,
            Level::Standard => Self::Standard,
            Level::Discovery => Self::Discovery,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolved {
    narrator: Option<String>,
    #[serde(default)]
    mentions: Vec<ResolvedMention>,
    #[serde(default)]
    speakers: Vec<ResolvedSpeaker>,
}

impl From<Resolved> for narrative_graph::Context {
    fn from(resolved: Resolved) -> Self {
        let context = Self::default()
            .with_resolved_mentions(resolved.mentions)
            .with_resolved_speakers(resolved.speakers);
        match resolved.narrator {
            Some(narrator) => context.with_narrator(&narrator),
            None => context,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Format {
    Json,
    Text,
    /// Graphviz digraph of aggregated facts; denied facts are dashed
    Dot,
    /// GraphML of aggregated facts; denied facts carry denied=true
    Graphml,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum SyntaxMode {
    Independent,
    Shared,
    Joint,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ResolutionMode {
    Contextual,
    Tracker,
    Local,
    Legacy,
}

impl From<ResolutionMode> for Resolution {
    fn from(mode: ResolutionMode) -> Self {
        match mode {
            ResolutionMode::Contextual => Self::Contextual,
            ResolutionMode::Tracker => Self::Tracker,
            ResolutionMode::Local => Self::Local,
            ResolutionMode::Legacy => Self::Legacy,
        }
    }
}

impl From<SyntaxMode> for SyntaxInference {
    fn from(mode: SyntaxMode) -> Self {
        match mode {
            SyntaxMode::Independent => Self::Independent,
            SyntaxMode::Shared => Self::Shared,
            SyntaxMode::Joint => Self::Joint,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum MergeMode {
    Frozen,
    V4e,
    Continuation,
    Reconstructed,
    Guarded,
}

impl From<MergeMode> for QuoteMerging {
    fn from(mode: MergeMode) -> Self {
        match mode {
            MergeMode::Frozen => Self::Frozen,
            MergeMode::V4e => Self::V4e,
            MergeMode::Continuation => Self::Continuation,
            MergeMode::Reconstructed => Self::Reconstructed,
            MergeMode::Guarded => Self::Guarded,
        }
    }
}

fn main() -> anyhow::Result<()> {
    let command = Args::parse().command;
    if let Command::Document {
        input,
        language,
        selection,
        resolved,
        syntax,
        passages,
        syntax_mode,
        resolution,
        quote_merge,
        speaker_candidates,
    } = command
    {
        let text = read_input(&input)?;
        let options = Options {
            language: language.into(),
            selection: selection.into(),
            ..Options::default()
        };
        let mut out = BufWriter::new(io::stdout().lock());
        let merging = quote_merge.map(QuoteMerging::from).unwrap_or_default();
        if speaker_candidates {
            let analysis = analyze_document_with_hypotheses(
                &text,
                &options,
                resolution.map(Resolution::from).unwrap_or_default(),
                merging,
            )?;
            return write_json_line(&mut out, &analysis);
        }
        let document = if let Some(path) = syntax {
            let file = fs::File::open(&path).with_context(|| format!("Open {}", path.display()))?;
            let tokens: Vec<SyntaxToken> = serde_json::from_reader(BufReader::new(file))
                .with_context(|| format!("Read dependency tokens from {}", path.display()))?;
            analyze_document_with_syntax(&text, &options, &tokens, syntax_mode.into())?
        } else if let Some(mode) = resolution {
            analyze_document_with_resolution(&text, &options, mode.into(), merging)?
        } else {
            let context = match resolved {
                Some(path) => {
                    let file = fs::File::open(&path)
                        .with_context(|| format!("Open {}", path.display()))?;
                    serde_json::from_reader::<_, Resolved>(BufReader::new(file))
                        .with_context(|| format!("Read resolved evidence from {}", path.display()))?
                        .into()
                }
                None => Default::default(),
            };
            analyze_document_in(&text, &options, &context)?
        };
        if let Some(path) = passages {
            let file = fs::File::open(&path).with_context(|| format!("Open {}", path.display()))?;
            let passages: Vec<SourcePassage> = serde_json::from_reader(BufReader::new(file))
                .with_context(|| format!("Read source passages from {}", path.display()))?;
            let evidence = document.proposition_evidence(&text, &passages)?;
            return write_json_line(&mut out, &evidence);
        }
        return write_json_line(&mut out, &document);
    }
    let Command::Extract {
        input,
        min_confidence,
        format,
        language,
        selection,
        #[cfg(feature = "model")]
        model,
    } = command
    else {
        unreachable!();
    };
    let text = read_input(&input)?;

    let opts = Options {
        aliases: Default::default(),
        min_confidence: Some(min_confidence),
        rejections: Default::default(),
        ontology: Default::default(),
        language: language.into(),
        selection: selection.into(),
        ..Options::default()
    };
    if matches!(format, Format::Dot | Format::Graphml) {
        #[cfg(feature = "model")]
        anyhow::ensure!(
            model.is_none(),
            "--model cannot be combined with --format dot or graphml"
        );
        let analysis = narrative_graph::analyze(&text, &opts)?;
        let rendered = match format {
            Format::Dot => export::dot(&analysis.aggregates),
            _ => export::graphml(&analysis.aggregates),
        };
        let mut out = BufWriter::new(io::stdout().lock());
        return output_result(
            out.write_all(rendered.as_bytes())
                .and_then(|()| out.flush()),
        );
    }
    #[cfg(feature = "model")]
    let candidates = match model {
        Some(path) => {
            narrative_graph::StudentModel::load(&path)?.extract_candidate_triples(&text, &opts)?
        }
        None => extract_candidate_triples(&text, &opts)?,
    };
    #[cfg(not(feature = "model"))]
    let candidates = extract_candidate_triples(&text, &opts)?;

    output_result(write_candidates(&candidates, format))
}

impl From<Lang> for Language {
    fn from(value: Lang) -> Self {
        match value {
            Lang::English => Self::English,
            Lang::Chinese => Self::Chinese,
            Lang::Spanish => Self::Spanish,
        }
    }
}

/// Reads at most `TEXT_LIMIT` bytes into memory and refuses a longer input.
fn read_input(input: &std::path::Path) -> anyhow::Result<String> {
    let limit = TEXT_LIMIT as u64 + 1;
    let mut bytes = Vec::new();
    if input.as_os_str() == "-" {
        io::stdin()
            .lock()
            .take(limit)
            .read_to_end(&mut bytes)
            .context("failed to read stdin")?;
        if bytes.len() > TEXT_LIMIT {
            anyhow::bail!(
                "stdin is over the {TEXT_LIMIT}-byte limit; split it into chapters or sections"
            );
        }
        return String::from_utf8(bytes).context("stdin is not UTF-8");
    }
    let failed = || format!("failed to read {}", input.display());
    let file = fs::File::open(input).with_context(failed)?;
    let length = file.metadata().with_context(failed)?.len();
    if length > TEXT_LIMIT as u64 {
        return Err(NarrativeGraphError::TextTooLong {
            length: usize::try_from(length).unwrap_or(usize::MAX),
            limit: TEXT_LIMIT,
        }
        .into());
    }
    file.take(limit)
        .read_to_end(&mut bytes)
        .with_context(failed)?;
    if bytes.len() > TEXT_LIMIT {
        anyhow::bail!(
            "{} grew past the {TEXT_LIMIT}-byte limit while it was read",
            input.display()
        );
    }
    String::from_utf8(bytes).with_context(|| format!("{} is not UTF-8", input.display()))
}

fn write_json_line(mut out: impl Write, value: &impl serde::Serialize) -> anyhow::Result<()> {
    let result = serde_json::to_writer(&mut out, value)
        .map_err(io::Error::from)
        .and_then(|()| {
            writeln!(out)?;
            out.flush()
        });
    output_result(result)
}

fn output_result(result: io::Result<()>) -> anyhow::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other.context("failed to write output"),
    }
}

fn write_candidates(
    candidates: &[narrative_graph::TripleCandidate],
    format: Format,
) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    match format {
        Format::Json => {
            serde_json::to_writer_pretty(&mut out, candidates)?;
            writeln!(out)?;
        }
        Format::Dot | Format::Graphml => unreachable!("graph formats render aggregates"),
        Format::Text => {
            for c in candidates {
                writeln!(
                    out,
                    "{} --{}--> {} {:.2} [{}..{}]",
                    c.subject, c.relation, c.object, c.confidence, c.span[0], c.span[1]
                )?;
            }
        }
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ClosedPipe;

    impl Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn json_output_ends_in_a_newline() {
        let mut out = Vec::new();
        write_json_line(&mut out, &vec![1, 2]).unwrap();
        assert_eq!(out, b"[1,2]\n");
    }

    #[test]
    fn json_output_treats_a_closed_pipe_as_success() {
        write_json_line(ClosedPipe, &vec![1, 2]).unwrap();
    }
}
