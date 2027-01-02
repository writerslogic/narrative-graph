<img src="./assets/logo.svg" alt="narrative-graph logo" width="100" align="left" />

### narrative-graph
Find the characters, speakers, relationships and events of a story, with the evidence for each, in Rust and Node.js.

<br clear="left"/>

[![CI](https://img.shields.io/github/actions/workflow/status/writerslogic/narrative-graph/ci.yml?branch=main&label=CI)](https://github.com/writerslogic/narrative-graph/actions/workflows/ci.yml)
[![CodeQL](https://github.com/writerslogic/narrative-graph/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/writerslogic/narrative-graph/actions/workflows/codeql.yml)
[![OpenSSF Scorecard](https://img.shields.io/ossf-scorecard/github.com/writerslogic/narrative-graph)](https://securityscorecards.dev/viewer/?uri=github.com/writerslogic/narrative-graph)
[![crates.io](https://img.shields.io/crates/v/narrative-graph.svg)](https://crates.io/crates/narrative-graph)
[![npm](https://img.shields.io/npm/v/narrative-graph.svg)](https://www.npmjs.com/package/narrative-graph)
[![License](https://img.shields.io/badge/license-AGPL--3.0--only-blue)](https://github.com/writerslogic/narrative-graph/blob/main/LICENSE)

[Why](#why-narrative-graph) • [Install](#install) • [What It Extracts](#what-it-extracts) • [Accuracy](#accuracy) • [API](#api) • [Guides](#guides) • [Contributing](#contributing)

---

narrative-graph reads a story and returns what the text says: who the characters are, who speaks each line, how people are related, what happens, and where each scene takes place. Every answer carries a confidence and the exact place in the text it came from. It runs on your machine, stores nothing, and leaves it to you what to keep.

> **Input:**
> ```
> Elena is Marco's sister. Marco mentors Dev, who works at the Archive.
> ```
>
> **Output** of `narrative-graph extract`:
> ```
> dev --works_at--> archive 0.75 [39..68]
> elena --sister_of--> marco 0.85 [0..23]
> marco --mentors--> dev 0.78 [25..42]
> ```

## Why narrative-graph

| | Hand-written rules | General NLP toolkit | LLM service | **narrative-graph** |
|---|:-:|:-:|:-:|:-:|
| Speakers of lines without "she said" | you build it | not included | depends on the prompt | **yes, with a confidence** |
| Nicknames, titles and narrators joined to one character | you build it | partly | depends on the prompt | **yes** |
| Relationships, scenes, movements and continuity | you build it | you build it | depends on the prompt | **yes** |
| Source range for every answer | you build it | partly | not reliably | **yes** |
| The text stays on your machine | yes | yes | no | **yes** |
| Same text, same answer | yes | yes | not guaranteed | **yes** |

- **It says when it is unsure.** A line that may belong to one of two people names both with their chances, and a line nobody fits stays open.
- **It is fast.** The rules and small decision trees read 1,000 words in about 10 ms. An optional 82 MB network names more speakers in about a second, on the CPU.
- **It is light.** The default Rust build has no dependencies, and CI fails if that changes.
- **It is measured.** The [accuracy](#accuracy) figures come with the kind of test behind them, including where it loses.

A large language model is the better tool for open questions about a book. Use narrative-graph when an application needs the same structured, checkable evidence for every chapter, or combine the two: it can [hand its uncertain lines to a model](./docs/INTEGRATION.md#uncertain-speakers).

## Install

```bash
npm install narrative-graph
```

```toml
[dependencies]
narrative-graph = "0.12.4"
```

It needs Node.js 18+ or Rust 1.77+. Prebuilt Node binaries cover macOS and Windows (x64, arm64) and Linux (x64, arm64, on musl or glibc 2.35 and newer).

```js
const { readDocument } = require('narrative-graph')

const text = '“You are late,” said Elena.\n\n“The train was late,” Marco said. “I was not.”'
readDocument(text).then(({ dialogue }) => {
  for (const line of dialogue.lines) console.log(line.speaker, line.confidence)
})
```

```rust
use narrative_graph::{extract_candidate_triples, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = "Elena is Marco's sister. Marco mentors Dev, who works at the Archive.";
    for t in extract_candidate_triples(text, &Options::default())? {
        println!("{} --{}--> {} {:.2} {:?}", t.subject, t.relation, t.object, t.confidence, t.span);
    }
    Ok(())
}
```

### The dialogue model

The npm package brings the [dialogue model](./docs/INTEGRATION.md#dialogue-model) along, and `readDocument` uses it for English. For the command line and Rust, unpack it once:

```bash
# On macOS the folder is ~/Library/Application Support/narrative-graph
mkdir -p ~/.local/share/narrative-graph
curl -L https://github.com/writerslogic/narrative-graph/releases/download/v0.11.0/dialogue-model.tar.gz | tar -xz -C ~/.local/share/narrative-graph
```

Without it, or with `--graph-only`, the rules and decision trees read alone.

### Cargo features

| Feature | Adds | Dependencies |
|---|---|---|
| *(default)* | The rule-based reader | none |
| `serde` | `Serialize`/`Deserialize` on the public types | `serde` |
| `json` | JSON output | `serde`, `serde_json` |
| `bindings` | TypeScript declarations | `serde`, `ts-rs` |
| `node-api` | The Node addon | `napi`, `napi-derive`, `napi-build` |
| `wasm` | The [WebAssembly](./docs/INTEGRATION.md#webassembly) build | `serde`, `serde_json`, `wasm-bindgen` |
| `cli` | The `narrative-graph` program | `clap`, `anyhow` |
| `model` | The dialogue model and other local models | Tract, SentencePiece, tokenizers, sha2, regex |
| `pos` | Part-of-speech tags for English | none |
| `ud` | Tagging and parsing for German, Spanish, French, Italian and Portuguese, with [separate models](https://huggingface.co/Writerslogic/narrative-graph-ud) | none |

## What It Extracts

`analyze_document` (`analyzeDocumentNapi` in Node) returns all of this from one pass, with source ranges.

| Part | Contents |
|---|---|
| `mentions`, `characters` | Names, nicknames, titles, pronouns and descriptions, linked to one ID per character |
| `dialogue` | Every quoted line with its speaker, listener, confidence and, where two people fit, both |
| `aggregates`, `conflicts` | Relationships such as `sister_of`, `mentors` and `works_at`, and claims that cannot both be true |
| `timeline`, `events` | Marriages, friendships, duels, journeys and deaths in text order, with who claims them and whether they are stated, denied, dreamed or doubted |
| `story` | Scenes, viewpoint, entrances and exits, thoughts, feelings, traits, possessions, and what a line does (asks, apologises, threatens) |
| `propositions`, `knowledge` | Who does what to whom, causes and conditions, and who learned what from whom |
| `locks`, `transfers`, `attributes` | Continuity evidence: locked doors, objects that change hands, eye colour and age |

- **Confidence.** Treat a speaker at 0.85 or more as an answer to rely on. Below 0.35 it is a guess (`DialogueLine::is_guess`), and about four in ten are right.
- **Known characters.** Pass `cast` with each character's names, `aliases` to map a name to an ID, and `separate` to keep two people apart. [Options](./docs/INTEGRATION.md#options)
- **Whole books.** `Series` (`NarrativeSeries` in Node) reads a chapter at a time, rereads only what changed and reports the difference.
- **Languages.** English has everything above. Spanish, Portuguese, Italian, German, French and Chinese have relations and dialogue, with less coverage. [Languages](./docs/LANGUAGES.md)

[How each part is read](./docs/INTEGRATION.md#propositions-and-links), [story evidence](./docs/INTEGRATION.md#story-evidence)

## Accuracy

Share of spoken turns in English fiction, by authors the program had not seen:

| Test | Reader | Right speaker | Wrong speaker |
|---|---|:-:|:-:|
| Blind, 117 passages | Graph 0.10 with a local Qwen3.5-9B reader | **88.4%** | 6.8% |
| | [ModernBookNLP](https://github.com/gasmichel/ModernBookNLP_QA) | 84.9% | 10.6% |
| | Graph 0.10 alone | 72.1% | 14.8% |
| Blind, 120 other passages | Graph 0.11 with the dialogue model | 85.0% | 9.7% |
| | ModernBookNLP | 85.8% | 10.4% |
| | Graph 0.11 alone | 78.4% | 14.5% |

- **With a local reader** Graph is ahead of ModernBookNLP by 3.6 points (95% interval 1.1 to 6.4). This needs [the reader set-up](./docs/INTEGRATION.md#using-a-reader-that-detects-its-own-quotations).
- **With the dialogue model** it is level in right speakers (−0.8 points, −4.2 to 2.6) and in grouping lines by speaker (−1.7 F1, −4.3 to 0.9). Language models made this answer key and no person checked it, so the two tests are not comparable with each other.
- **On published benchmarks** Graph without a reader is behind: 83.8% against 94.5% on 22 novels of PDNC for Graph alone, and 69.4 against 80.3 F1 on 21 works of LitBank with the dialogue model.
- Of 300 relations drawn from 52 unseen novels, 257 were right. Story evidence has not been measured on held-out text, and confidences are calibrated for English only.

See [the evaluation](./docs/EVALUATION.md) for every test.

## API

<details>
<summary><strong>Rust</strong></summary>

| Item | What it does |
|------|-------------|
| `extract_candidate_triples(text, &Options)` | Relations, one entry per statement: `subject`, `relation`, `object`, `confidence`, `span` and `rule` |
| `extract_evidence(text, &Options)` | Grouped relations, state endings, knowledge, supported speaker–addressee pairs and evidence that crosses voices |
| `extract_aggregates(text, &Options)` | One entry per fact, with every span that states it |
| `find_conflicts(text, &Options)` | Pairs of claims that cannot both be true |
| `analyze(text, &Options)` | All three from one pass |
| `analyze_document(text, &Options)` | Everything under [What It Extracts](#what-it-extracts) |
| `analyze_names_and_dialogue(text, &Options)` | Mentions and dialogue lines only |
| `analyze_names_and_speech(text, &Options)` | UTF-8 ranges of names and spoken passages, with a separate range for each part of an interrupted line |
| `WordBoundaries::new(text, words)` | Reuse an editor's word offsets for names, speech and English tags |
| `pos::tag_without_features(text, language)` | Token ranges and part-of-speech tags with empty feature strings (feature `pos`) |
| `read_document(text, &Options, Context)` | `analyze_document` with the installed dialogue model (feature `model`) |
| `Options` | `aliases`, `cast`, `separate`, `min_confidence`, `rejections`, `ontology`, `selection` and `language` |
| `Context` | What the caller already knows: the narrator, resolved identities, speakers, a thread limit and a cancellation flag |
| `Series::update_chapter`, `Series::refresh_all` | Add or replace chapters and read the merged graph |
| `DocumentAnalysis::speaker_questions(text, certain)` | Questions about uncertain speakers for a model or a person; `SpeakerQuestion::answers` reads the reply |

`extract_evidence_in(text, &options, &context)` shares the document reader's attribution and identity resolution. It skips conflict detection and character state profiles. Each knowledge fact has a `span` for the statement and `content` for the proposition or topic. Both are half-open UTF-8 byte offsets in the input. Check `cross_voice_spans` for each supporting span before using it as a claim. An aggregate can have both valid and mixed evidence.

`Extraction::addresses` gives one speaker and live addressee per supported pair, with the whole turn as evidence. For a full read use `DocumentAnalysis::supported_addresses()` and `DocumentAnalysis::cross_voice_spans()`. The `prose` module also exposes quotation scopes and speech tags for callers that work on individual paragraphs or supply their own cast.


</details>

<details>
<summary><strong>Node.js</strong></summary>

| Function | What it does |
|----------|-------------|
| `readDocument(text, opts?, evidence?)` | The full analysis with the dialogue model, on the worker pool |
| `analyzeDocumentNapi(text, opts?, evidence?)` | The full analysis without the model |
| `analyzeNamesAndDialogueNapi(text, opts?, evidence?)` | Mentions and dialogue lines only |
| `analyzeNamesAndSpeechNapi(text, opts?, evidence?)` | UTF-16 ranges of names and spoken passages |
| `tagPartsOfSpeech(text, language)`, `tagWithoutFeatures(text, language)` | English part-of-speech tags with or without grammatical features |
| `extractCandidateTriplesNapi`, `extractAggregatesNapi`, `findConflictsNapi`, `analyzeNapi` | Relations, as in Rust |
| `analyzeAsyncNapi`, `analyzeDocumentAsyncNapi` | The same on the worker pool |
| `speakerQuestions`, `speakerAnswers` | Ask about uncertain speakers, and turn the reply into `evidence` |
| `DialogueModel` | Load a dialogue model yourself |
| `new NarrativeSeries(opts?)` | Chapters of a book or series |

Spans in Node are UTF-16 offsets, so `text.slice(span[0], span[1])` is the evidence. Rust reports UTF-8 byte offsets.

</details>

<details>
<summary><strong>Command line</strong></summary>

```bash
cargo install narrative-graph --features cli,model
narrative-graph document chapter.txt
narrative-graph document chapter.txt --names-speech-only
narrative-graph extract chapter.txt --min-confidence 0.6 --format json
narrative-graph extract chapter.txt --format dot | dot -Tsvg > graph.svg
narrative-graph extract 紅樓夢.txt --language chinese
narrative-graph document chapter.txt --ask http://127.0.0.1:8080
```

`--format graphml` writes the same graph for Gephi and yEd. `--ask` puts uncertain speakers to a local model server and prints a refined result as a second line. [Command line](./docs/INTEGRATION.md#cli)

</details>

## Guides

- **[Integration](./docs/INTEGRATION.md)**: options, results, models, WebAssembly and storing evidence
- **[Architecture](./docs/ARCHITECTURE.md)**: how the reader works
- **[Evaluation](./docs/EVALUATION.md)**: what is measured, how, and what is not
- **[Languages](./docs/LANGUAGES.md)**: the readers and parser models for each language

## Development

```bash
git clone https://github.com/writerslogic/narrative-graph.git
cd narrative-graph
cargo test --all-features
npm install && npm run build && npm test
```

The types in `bindings/` and `native.d.ts` are generated from the Rust source.

## Contributing

Contributions of all sizes are welcome: see [CONTRIBUTING.md](./CONTRIBUTING.md) and the [issue tracker](https://github.com/writerslogic/narrative-graph/issues). For a new relation or language rule, open an issue with the prose it should read and how the result will be measured.

Help is especially welcome with relation patterns for the languages other than English, and with checked passages that measure them.

## Security

Please report vulnerabilities privately: see [SECURITY.md](./SECURITY.md).

## Credits

The built-in speaker, listener and pronoun models were fitted in part on the [Project Dialogism Novel Corpus](https://github.com/Priya22/project-dialogism-novel-corpus) and [LitBank](https://github.com/dbamman/litbank), both under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The English part-of-speech lexicon and rules were written for this crate. [Third-party notices](./THIRD-PARTY-NOTICES.md)

## License

AGPL-3.0-only, or a commercial license for software not released under the AGPL: see [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md) or write to licensing@writerslogic.com. Versions up to 0.7.0 were released under Apache-2.0.

&copy; [WritersLogic, Inc.](https://github.com/writerslogic)

<p align="center">
  <a href="https://github.com/writerslogic/narrative-graph">GitHub</a> &middot;
  <a href="https://www.npmjs.com/package/narrative-graph">npm</a> &middot;
  <a href="https://crates.io/crates/narrative-graph">crates.io</a> &middot;
  <a href="https://github.com/writerslogic/narrative-graph/issues">Issues</a> &middot;
  <a href="./CHANGELOG.md">Changelog</a>
</p>

## Who is being addressed?

The optional [manuscript reader](examples/addressees/README.md) uses the Graph
`scene` command to propose a set of listeners for each line. For example, a later
reply can help identify a second listener who was silent when the question was
asked. Each JSON row reports the quotation’s UTF-8 byte range, inferred speaker,
supported listeners and model proposals separately.

The example ships in the source, crate and npm archives under
`examples/addressees/`. It runs locally with Python, scikit-learn and training
data you prepare. See the example for development results with marked turns
and a known roster. Accuracy on raw manuscripts remains unmeasured.

## Sharing a scene read

In Rust call `analyze_document_in` once for a scene up to 1 MiB. Keep the result
in an `Arc` for concurrent readers. `document.evidence()` returns the same compact
relations as `extract_evidence_in` on those inputs. `document.supported_turns()`
also retains unresolved dialogue, the reporting tag and interrupted spoken pieces.
Use `supported_addresses()` for live pairs. A speaker can have no known listener.

For longer scenes use `analyze_long_document_in` or retain one `LongReader` per active
scene. Inspect `gaps` before publishing. `complete()` yields a legacy document only
for a fully covered scene. See [the reader contract](docs/ARCHITECTURE.md#bounded-scene-evidence).
