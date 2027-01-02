use anyhow::Context;
use clap::{Parser, ValueEnum};
use narrative_graph::error::{NarrativeGraphError, TEXT_LIMIT};
use narrative_graph::heuristic::{
    analyze_document_with_hypotheses, analyze_document_with_resolution, QuoteMerging, Resolution,
};
use narrative_graph::{
    analyze_document_in, analyze_document_with_syntax_in, analyze_names_and_dialogue_in,
    analyze_names_and_speech_in, extract_candidate_triples, DocumentAnalysis, Language, Options,
    ReaderEvidence, ResolvedAddressee, ResolvedMention, ResolvedSpeaker, Selection, SourcePassage,
    SyntaxInference, SyntaxToken,
};
mod ask;
mod export;

use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

/// How to install the dialogue model.
#[cfg(feature = "model")]
const MODEL_GUIDE: &str =
    "https://github.com/writerslogic/narrative-graph#name-more-speakers-with-the-dialogue-model";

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
    Document(Box<DocumentArgs>),
    /// Read bounded local evidence, source turns and coverage as schema 1 JSON
    Scene {
        /// Input file (or - for stdin)
        input: PathBuf,
        #[arg(long, value_enum, default_value_t = Lang::English)]
        language: Lang,
        /// Scene-relative identity and attribution evidence
        #[arg(long)]
        resolved: Option<PathBuf>,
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

#[derive(clap::Args, Debug)]
struct DocumentArgs {
    /// Input file (or - for stdin)
    #[arg(value_name = "FILE")]
    input: PathBuf,

    /// Read only character mentions and attributed dialogue
    #[arg(long, conflicts_with_all = ["ask", "syntax", "parse_local", "resolution", "speaker_candidates"])]
    names_dialogue_only: bool,

    /// Read just the UTF-8 byte ranges of names and spoken passages, without a model
    #[arg(long, conflicts_with_all = ["names_dialogue_only", "ask", "syntax", "parse_local", "resolution", "speaker_candidates", "reader_evidence", "passages"])]
    #[cfg_attr(feature = "model", arg(conflicts_with = "dialogue_model"))]
    names_speech_only: bool,

    /// Language of the text
    #[arg(long, value_enum, default_value_t = Lang::English)]
    language: Lang,

    /// Which statements reach candidates, aggregates and conflicts
    #[arg(long, value_enum, default_value_t = Level::Standard)]
    selection: Level,

    /// JSON identities resolved elsewhere, as {"narrator", "mentions", "speakers"} with
    /// half-open UTF-8 byte offsets. Mentions fill what the text leaves unresolved; speakers are weighed against the reading
    #[arg(long, value_name = "FILE", conflicts_with_all = ["resolution", "speaker_candidates"])]
    resolved: Option<PathBuf>,

    /// Folder of a dialogue model, which reads the scene around each English quotation and names
    /// its speaker together with Graph
    #[cfg(feature = "model")]
    #[arg(long, value_name = "DIRECTORY", conflicts_with_all = ["resolution", "speaker_candidates"])]
    dialogue_model: Option<PathBuf>,

    /// Read with Graph alone, without the installed dialogue model. It is a hundred times as fast and
    /// names fewer speakers
    #[cfg(feature = "model")]
    #[arg(long, conflicts_with = "dialogue_model")]
    graph_only: bool,

    /// Most threads to read a long text with. The default is the available cores, up to six
    #[arg(long, conflicts_with_all = ["resolution", "speaker_candidates"])]
    threads: Option<usize>,

    /// Address of a model server with an OpenAI-style chat endpoint, such as
    /// http://127.0.0.1:8080. Two results are written, one per line: the usual one at once, then
    /// one refined by the model's answers about uncertain speakers. Those passages are sent to
    /// this address. Without a server there, the second result is the first again
    #[arg(long, value_name = "URL", conflicts_with_all = ["syntax", "parse_local", "resolution", "speaker_candidates"])]
    ask: Option<String>,

    /// Name of the model, for a server that holds several
    #[arg(long, value_name = "NAME", requires = "ask")]
    ask_model: Option<String>,

    /// Most seconds to wait for answers. Lines not reached in time keep their first reading
    #[arg(long, value_name = "SECONDS", default_value_t = 120, requires = "ask")]
    ask_seconds: u64,

    /// How often the model names the right speaker, from 0 to 1
    #[arg(long, value_name = "SHARE", default_value_t = 0.6, requires = "ask")]
    ask_trust: f32,

    /// Combine Graph's confident speakers with an external reader's source quotes and speakers
    #[arg(long, value_name = "FILE", conflicts_with_all = ["ask", "names_dialogue_only", "passages", "speaker_candidates"])]
    reader_evidence: Option<PathBuf>,

    /// Print what to ask the external reader about the lines where it and Graph differ
    #[arg(long, requires = "reader_evidence")]
    reader_questions: bool,

    /// JSON dependency tokens with half-open UTF-8 byte offsets
    #[arg(long, value_name = "FILE", conflicts_with = "parse_local")]
    syntax: Option<PathBuf>,

    /// Parse bounded English passages locally with an installed spaCy model
    #[arg(long, conflicts_with_all = ["syntax", "resolution", "speaker_candidates"])]
    parse_local: bool,

    /// Python interpreter with spaCy and the parser model installed
    #[arg(long, default_value = "python3", requires = "parse_local")]
    parser_python: String,

    /// Locally installed spaCy model to use with --parse-local
    #[arg(long, default_value = "en_core_web_sm", requires = "parse_local")]
    parser_model: String,

    /// Emit proposition evidence with owners from a JSON array of source passages
    #[arg(long, value_name = "FILE")]
    passages: Option<PathBuf>,

    /// Dependency decoding strategy
    #[arg(long, value_enum, default_value_t = SyntaxMode::Joint, requires = "syntax", hide = true)]
    syntax_mode: SyntaxMode,

    #[arg(long, value_enum, hide = true, conflicts_with_all = ["syntax", "parse_local"])]
    resolution: Option<ResolutionMode>,

    #[arg(long, value_enum, hide = true, requires = "resolution")]
    quote_merge: Option<MergeMode>,

    #[arg(long, hide = true, conflicts_with_all = ["syntax", "passages"])]
    speaker_candidates: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Lang {
    English,
    Chinese,
    Spanish,
    Portuguese,
    Italian,
    German,
    French,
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

#[derive(Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolved {
    narrator: Option<String>,
    #[serde(default)]
    mentions: Vec<ResolvedMention>,
    #[serde(default)]
    speakers: Vec<ResolvedSpeaker>,
    #[serde(default)]
    addressees: Vec<ResolvedAddressee>,
}

impl From<Resolved> for narrative_graph::Context {
    fn from(resolved: Resolved) -> Self {
        let context = Self::default()
            .with_resolved_mentions(resolved.mentions)
            .with_resolved_speakers(resolved.speakers)
            .with_resolved_addressees(resolved.addressees);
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
    if let Command::Scene {
        input,
        language,
        resolved,
    } = command
    {
        let limits = narrative_graph::ReadLimits::default();
        let text = read_bounded(&input, limits.max_sections * limits.section_bytes)?;
        let opts = Options {
            language: language.into(),
            ..Options::default()
        };
        let context = resolved_context(read_resolved(resolved.as_deref())?, None);
        let scene = narrative_graph::analyze_long_document_in(&text, &opts, &context, &[], limits)?;
        return write_json_line(
            &mut BufWriter::new(io::stdout().lock()),
            &scene.scene_evidence(),
        );
    }
    if let Command::Document(args) = command {
        let DocumentArgs {
            input,
            names_dialogue_only,
            names_speech_only,
            language,
            selection,
            resolved,
            #[cfg(feature = "model")]
            dialogue_model,
            #[cfg(feature = "model")]
            graph_only,
            threads,
            ask,
            ask_model,
            ask_seconds,
            ask_trust,
            reader_evidence,
            reader_questions,
            syntax,
            parse_local,
            parser_python,
            parser_model,
            passages,
            syntax_mode,
            resolution,
            quote_merge,
            speaker_candidates,
        } = *args;
        let text = read_input(&input)?;
        let options = Options {
            language: language.into(),
            selection: selection.into(),
            ..Options::default()
        };
        let mut out = BufWriter::new(io::stdout().lock());
        if names_speech_only {
            let context = resolved_context(read_resolved(resolved.as_deref())?, threads);
            let result = analyze_names_and_speech_in(&text, &options, &context)?;
            return write_json_line(&mut out, &result);
        }
        // The model server, the external reader and the parser are measured with Graph alone.
        #[cfg(feature = "model")]
        let automatic = options.language == Language::English
            && !(graph_only
                || ask.is_some()
                || reader_evidence.is_some()
                || syntax.is_some()
                || parse_local);
        let read_context = |resolved: Resolved| -> anyhow::Result<narrative_graph::Context> {
            let context = resolved_context(resolved, threads);
            #[cfg(feature = "model")]
            if let Some(directory) = &dialogue_model {
                let model = narrative_graph::DialogueModel::load(directory)
                    .with_context(|| format!("Load {}", directory.display()))?;
                return Ok(model.read(&text, &options, context)?);
            }
            #[cfg(feature = "model")]
            if automatic {
                let model = narrative_graph::DialogueModel::installed()
                    .context("Load the installed dialogue model (--graph-only reads without it)")?;
                if let Some(model) = model {
                    return Ok(model.read(&text, &options, context)?);
                }
                if io::IsTerminal::is_terminal(&io::stderr()) {
                    eprintln!("No dialogue model is installed, so fewer speakers are named. See {MODEL_GUIDE}");
                }
            }
            Ok(context)
        };
        if names_dialogue_only {
            let context = read_context(read_resolved(resolved.as_deref())?)?;
            let result = analyze_names_and_dialogue_in(&text, &options, &context)?;
            return write_json_line(&mut out, &result);
        }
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
        if parse_local && options.language != Language::English {
            anyhow::bail!("--parse-local requires --language english");
        }
        let reader = if let Some(path) = reader_evidence {
            let file = fs::File::open(&path).with_context(|| format!("Open {}", path.display()))?;
            let evidence: ReaderEvidence =
                serde_json::from_reader(BufReader::new(file.take(16 * TEXT_LIMIT as u64)))
                    .with_context(|| format!("Read reader evidence from {}", path.display()))?;
            Some(evidence)
        } else {
            None
        };
        let document = if syntax.is_some() || parse_local {
            let tokens: Vec<SyntaxToken> = if let Some(path) = syntax {
                let file =
                    fs::File::open(&path).with_context(|| format!("Open {}", path.display()))?;
                serde_json::from_reader(BufReader::new(file))
                    .with_context(|| format!("Read dependency tokens from {}", path.display()))?
            } else {
                parse_with_local_model(&text, &parser_python, &parser_model)?
            };
            let context = read_context(read_resolved(resolved.as_deref())?)?;
            analyze_document_with_syntax_in(&text, &options, &context, &tokens, syntax_mode.into())?
        } else if let Some(mode) = resolution {
            analyze_document_with_resolution(&text, &options, mode.into(), merging)?
        } else {
            let resolved = read_resolved(resolved.as_deref())?;
            let given = resolved.speakers.clone();
            let context = read_context(resolved)?;
            if let Some(evidence) = reader.as_ref().filter(|_| !reader_questions) {
                let result = narrative_graph::analyze_reader_dialogue_in(
                    &text, evidence, &options, &context,
                )?;
                return write_json_line(&mut out, &result);
            }
            let first = analyze_document_in(&text, &options, &context)?;
            match ask {
                None => first,
                Some(url) => {
                    let limit = std::time::Duration::from_secs(ask_seconds);
                    let server = ask::Server::new(&url, ask_model.as_deref(), ask_trust, limit)?;
                    write_document(&mut out, &text, &first, passages.as_deref())?;
                    let mut speakers = server.ask(&text, &first);
                    speakers.splice(0..0, given);
                    let context = context.with_resolved_speakers(speakers);
                    analyze_document_in(&text, &options, &context)?
                }
            }
        };
        if let Some(evidence) = reader {
            if reader_questions {
                let questions = document.reader_questions(&text, &evidence, &options)?;
                return write_json_line(&mut out, &questions);
            }
            return write_json_line(
                &mut out,
                &document.reconcile_reader_dialogue_with(&text, &evidence, &options)?,
            );
        }
        return write_document(&mut out, &text, &document, passages.as_deref());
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
            Lang::Portuguese => Self::Portuguese,
            Lang::Italian => Self::Italian,
            Lang::German => Self::German,
            Lang::French => Self::French,
        }
    }
}

fn read_resolved(path: Option<&Path>) -> anyhow::Result<Resolved> {
    let Some(path) = path else {
        return Ok(Resolved::default());
    };
    let file = fs::File::open(path).with_context(|| format!("Open {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("Read resolved evidence from {}", path.display()))
}

fn resolved_context(resolved: Resolved, threads: Option<usize>) -> narrative_graph::Context {
    let context = narrative_graph::Context::from(resolved);
    match threads {
        Some(threads) => context.with_threads(threads),
        None => context,
    }
}

fn parse_with_local_model(
    text: &str,
    python: &str,
    model: &str,
) -> anyhow::Result<Vec<SyntaxToken>> {
    let mut child = ProcessCommand::new(python)
        .arg("-c")
        .arg(include_str!("prepare_dependency_syntax.py"))
        .args(["-", "-", "--model", model])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Start local parser with {python}"))?;
    let mut stdin = child.stdin.take().context("Local parser has no stdin")?;
    let source = text.as_bytes().to_vec();
    let sender = std::thread::spawn(move || stdin.write_all(&source));
    let output = child.wait_with_output();
    let sent = sender
        .join()
        .map_err(|_| anyhow::anyhow!("Local parser input failed"))?;
    let output = output.context("Wait for local parser")?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let reason = detail.lines().last().unwrap_or("unknown parser error");
        anyhow::bail!("Local parser failed: {reason}");
    }
    sent.context("Write input to local parser")?;
    serde_json::from_slice(&output.stdout).context("Read local dependency predictions")
}

/// Reads at most `TEXT_LIMIT` bytes into memory and refuses a longer input.
fn read_input(input: &Path) -> anyhow::Result<String> {
    read_bounded(input, TEXT_LIMIT)
}

fn read_bounded(input: &Path, ceiling: usize) -> anyhow::Result<String> {
    let limit = ceiling as u64 + 1;
    let mut bytes = Vec::new();
    if input.as_os_str() == "-" {
        io::stdin()
            .lock()
            .take(limit)
            .read_to_end(&mut bytes)
            .context("failed to read stdin")?;
        if bytes.len() > ceiling {
            anyhow::bail!(
                "stdin is over the {ceiling}-byte limit; split it into chapters or sections"
            );
        }
        return String::from_utf8(bytes).context("stdin is not UTF-8");
    }
    let failed = || format!("failed to read {}", input.display());
    let file = fs::File::open(input).with_context(failed)?;
    let length = file.metadata().with_context(failed)?.len();
    if length > ceiling as u64 {
        return Err(NarrativeGraphError::TextTooLong {
            length: usize::try_from(length).unwrap_or(usize::MAX),
            limit: ceiling,
        }
        .into());
    }
    file.take(limit)
        .read_to_end(&mut bytes)
        .with_context(failed)?;
    if bytes.len() > ceiling {
        anyhow::bail!(
            "{} grew past the {ceiling}-byte limit while it was read",
            input.display()
        );
    }
    String::from_utf8(bytes).with_context(|| format!("{} is not UTF-8", input.display()))
}

/// Write the document, or with `passages` its proposition evidence, as one line of JSON.
fn write_document(
    out: impl Write,
    text: &str,
    document: &DocumentAnalysis,
    passages: Option<&Path>,
) -> anyhow::Result<()> {
    let Some(path) = passages else {
        return write_json_line(out, document);
    };
    let file = fs::File::open(path).with_context(|| format!("Open {}", path.display()))?;
    let passages: Vec<SourcePassage> = serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("Read source passages from {}", path.display()))?;
    write_json_line(out, &document.proposition_evidence(text, &passages)?)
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
