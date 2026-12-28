<img src="./assets/narrative-graph-logo.svg" alt="narrative-graph logo" width="100" align="left" />

### narrative-graph
Extract source-grounded propositions, identities and relationship evidence from prose locally in Rust and Node.

<br clear="left"/>

[![CI](https://img.shields.io/github/actions/workflow/status/writerslogic/narrative-graph/ci.yml?branch=main&label=CI)](https://github.com/writerslogic/narrative-graph/actions/workflows/ci.yml)
[![CodeQL](https://github.com/writerslogic/narrative-graph/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/writerslogic/narrative-graph/actions/workflows/codeql.yml)
[![OpenSSF Scorecard](https://img.shields.io/ossf-scorecard/github.com/writerslogic/narrative-graph)](https://securityscorecards.dev/viewer/?uri=github.com/writerslogic/narrative-graph)
[![crates.io](https://img.shields.io/crates/v/narrative-graph.svg)](https://crates.io/crates/narrative-graph)
[![npm](https://img.shields.io/npm/v/narrative-graph.svg)](https://www.npmjs.com/package/narrative-graph)
[![License](https://img.shields.io/badge/license-AGPL--3.0--only-blue)](https://github.com/writerslogic/narrative-graph/blob/main/LICENSE)

[Install](#install) • [What It Extracts](#what-it-extracts) • [API](#api) • [Guides](#guides) • [Contributing](#contributing)

---

narrative-graph reads prose and returns candidate `(subject, relation, object)` facts with a confidence score and the exact source span each one came from. No API key and no network call. Facts need no model. A small one that names speakers better is optional and runs on your CPU. It stores nothing and queries nothing — it's a producer you point at any store, or at no store at all.

**The default build has zero dependencies.** `cargo tree` prints the crate and nothing else; the extraction core compiles against the standard library alone, and CI fails if that ever stops being true. Serde, TypeScript bindings, the Node addon, and the CLI are each opt-in features that serve a boundary, never the core.

> **Input:**
> ```
> Elena is Marco's sister. Marco mentors Dev, who works at the Archive.
> ```
>
> **Output** (measured, `cargo run --features cli -- extract -`):
> ```
> dev --works_at--> archive 0.75 [39..68]
> elena --sister_of--> marco 0.85 [0..23]
> marco --mentors--> dev 0.78 [25..42]
> ```

Works with Rust 1.77+ and Node.js 18+, on macOS, Linux, and Windows. Pairs naturally with [`holographic-memory`](https://github.com/writerslogic/holographic-memory)'s Meaning Memory — `memorizeTriplet` / `relate_phase` expect exactly this shape — but has no dependency on it and no opinion on what you do with a candidate.

## Install

### npm

```bash
npm install narrative-graph
```

### Cargo

```toml
[dependencies]
narrative-graph = "0.3"
```

### First run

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

```js
const { extractCandidateTriplesNapi } = require('narrative-graph');

const text = "Elena is Marco's sister. Marco mentors Dev, who works at the Archive.";
for (const t of extractCandidateTriplesNapi(text)) {
  console.log(`${t.subject} --${t.relation}--> ${t.object}`, t.confidence.toFixed(2), t.span);
}
```

Prebuilt Node binaries cover macOS (arm64, x64), Linux (x64 and arm64 on glibc 2.35 or newer and musl), and Windows (x64, arm64).

### Cargo features

| Feature | Adds | Dependencies |
|---|---|---|
| *(default)* | The heuristic extraction pipeline | none |
| `serde` | `Serialize`/`Deserialize` on the public types | `serde` |
| `json` | JSON output | `serde`, `serde_json` |
| `bindings` | TypeScript declarations via `ts-rs` | `serde`, `ts-rs` |
| `node-api` | The Node addon | `napi`, `napi-derive`, `napi-build` |
| `cli` | The `narrative-graph` binary | `clap`, `anyhow` |
| `model` | Local DeBERTa relation extraction, the narrative coreference model, the dialogue model and the speaker model | Tract, SentencePiece, tokenizers, sha2, regex |
| `ud` | Universal Dependencies tagging, lemmatization and parsing for German, Spanish, French, Italian and Portuguese, with [separately downloaded models](https://huggingface.co/Writerslogic/narrative-graph-ud); with `cli`, the `narrative-graph-ud` binary | none |

## What It Extracts

### Sentences

Segmentation is hand-rolled rather than a naive split on `.`/`!`/`?`, because narrative prose is made of exactly the constructs a naive splitter breaks on: honorifics (`Dr. Smith went home.`), initials (`J. R. R. Tolkien`), ellipses (`She paused... then left.`), and quoted dialogue with attribution (`"Who are you?" she asked.` is one sentence, not two). Sentences are returned as borrowed slices of the input, so segmentation allocates nothing per sentence.

### Entities

The document's character profiles combine named mentions, unambiguous short forms, title and pronoun cues, and explicit family links. The same profiles resolve narration such as "he", "her sister", and "the old man" before the relation rules run. A description needs support in the text, such as "Mr. Hale, the old man," and a family role needs a unique referent. Caller aliases can supply identities the text leaves ambiguous.

> **You supply:** `{ aliases: { "Marcus": "marcus_hale", "Mr Marcus Hale": "marcus_hale" } }`
> **Result:** either mention resolves to `marcus_hale` in every candidate.
>
> Keys match the mention's surface form exactly, and `.` is a separator, so the key is `Mr Marcus Hale`.
>
> A wholly lowercase key is a lexicon entry instead: the phrase is searched for in the text as a literal, word-bounded, case-insensitive match and becomes a mention of the canonical name, which is how a phrase no capitalized-run detector can see reaches a referent. `{ aliases: { "the detective": "marcus" } }` turns "The detective is Ms. Chen's brother." into `marcus brother_of ms_chen`. A lexicon match overlapping a mention already detected is dropped, so a key adds a mention and never replaces one: with `"detective": "marcus"`, "Detective Marcus" stays `detective_marcus`. A lexicon key is therefore for a phrase carrying no capitalized name — a key like `"ms. chen"` spans one, and the run `Ms Chen` is already a mention, so the key never fires. A pronoun can take a lexicon mention as its referent, so "The detective said he was Ms. Chen's brother." reaches `marcus` rather than the sentence-opening `the`; a pronoun the mention itself covers is replaced by it.

### Relations

Verb-phrase heuristics between two entity candidates in the same clause — familial, social, professional, and spatial relations ("sister of," "mentors," "works at," "located in"). Surface forms normalize to a small controlled vocabulary (`sister_of`, `mentors`, `works_at`, ...) rather than passing through raw verb phrases, so "trains," "is the mentor of," and "mentors" all collapse to the same relation type. Supply your own ontology map to override or extend the defaults.

### Explainability

Every candidate reports the rule that produced it, not just a score — `possessive-sister-pattern`, `verb-mentor-pattern`, `verb-works-at-pattern`, `relative-mentor-pattern`, `relative-works-at-pattern`. A confidence number alone tells you nothing about *why* the pipeline believes something; the rule name does.

### Confidence and Span

Every candidate carries a confidence score from the extraction rule's pattern strength and how close the subject and object are in the source text, plus the byte offset of its extracted span — a range covering the subject, the object, and the token that licensed the relation. Gate on a threshold, route low-confidence candidates to human review, or fetch source context for display.

`analyze_document` adds a calibrated estimate to observations from rule families represented in the reviewed public sample. Use `facts_at_least` to filter those observations, or `calibratedConfidence` in Node. In 300 relations drawn from 52 novels that no rule had been checked on, 257 were right, so treat a relation as good evidence rather than as certain. [Evaluation](./docs/EVALUATION.md)

Each fact in the `timeline` also says how the text puts it forward: `factuality`, `modality`, the `speaker` who claims it, and an `evidence` breakdown with the sentence, the cue words and each participant's words. "Nora dreamed that Elena married Marcus" stays in the timeline as embedded and stays out of the aggregates. Set `selection` to report only what the narration states outright, or everything.

### Story history and events

`analyze_document` returns a `timeline` with each statement's span and polarity. Engagement, marriage, widowhood, divorce, friendship, enmity and alliance have state labels. The order follows the text, including when a story recounts earlier events. Explicit phrases such as "no longer Dev's friend" mark the end of a state. The specialized `events` view covers explicit duels, proposals, journeys and deaths. The English `propositions` view localizes open-class predicates and argument phrases with polarity, modality and factuality. `proposition_links` records supported causal, conditional, temporal, and complement links between predicate anchors. [Evidence contract and migration](./docs/INTEGRATION.md#propositions-and-links)

Continuity evidence comes in three lists, each from closed patterns in narration. `locks` records a thing locked or unlocked, with who did it when the text says ("Elena locked the study door", "the drawer was not locked"). `transfers` records an object passing from a giver to a receiver ("Marco gave Nora the key", "Dev took the lamp from Marco"). `attributes` records eye, hair and beard colour, complexion, skin and age ("Elena had grey eyes", "Nora was thirty years old"). Each entry carries the object or value text and its span, so equal strings can be compared without being taken for one object.

`story` holds English scene and turn evidence, read by closed rules that favour precision over coverage. `turns` gives what a line of dialogue does ("question", "apology"), the words that say how it is spoken, and any term of address with the person it calls on. `scenes` gives each scene's paragraphs, time, place, viewpoint and the people shown to be there; `movements` records entrances and exits. `thoughts`, `feelings`, `knowledge`, `traits`, `possessions` and `untruths` record what a character thinks without quotation marks, feels, learns or hides, is like, has or loses, and what the text itself calls untrue. Every entry points at its words. Coverage and accuracy have not been measured on held-out text yet. [Story evidence](./docs/INTEGRATION.md#story-evidence)

The `mentions` output shows the source spans linked to each character ID. The `knowledge` output preserves the proposition or topic and the recipient of a statement such as "Nora told her about Dev's departure." Grounded topics also produce `learned_about`, `knows_about`, or `told_about` relations. Direct acquaintance uses `knows`.

### Conversation view

`analyze_document` and `analyzeDocumentNapi` return `dialogue.lines` in source order. Each recognized quoted utterance has its own record, even when the same pair speaks repeatedly. `speaker` and `listener` are character IDs when the text supports an attribution. `dialogue.unattributed` counts lines missing either one. For a share-of-dialogue calculation, use `spoken_spans` in Rust or `spokenSpans` in Node to slice the quoted text around any interleaved narration. The ranges include quotation marks and use the same offsets as other evidence.

For names and attributed dialogue alone, use `analyze_names_and_dialogue` in Rust, `analyzeNamesAndDialogueNapi` in Node, or `narrative-graph document FILE --names-dialogue-only`. These return mentions and dialogue lines without extracting relations, events, propositions, or response links. The dialogue lines and mention spans match full document analysis; `dialogue.responses` is empty in this mode.

A line attributed by a speech tag carries the tag's range in `tag_span` (`tagSpan` in Node), such as `said Elena to Marco`. A line whose speaker comes from turn-taking has none.

`confidence` says how likely the speaker is right, and `listener_confidence` (`listenerConfidence` in Node) does the same for the listener. Treat 0.85 or more as an answer to rely on. A speaker below 0.35 is only a guess, which `DialogueLine::is_guess` tells: about four in ten are right. Where nobody is likely enough even for that, the line has no speaker. Linked pronouns in `mentions` carry a `confidence` too. These chances come from small decision-tree models built into the library, so they need no download and are the same on every machine. They are measured for English prose only.

When a line may well belong to one of two people, `possible_speakers` (`possibleSpeakers` in Node) names both with their chances, the likelier first. It is empty on every other line.

#### Ask a language model about the rest

Lines below 0.85 can go to anyone who can weigh a whole scene: a language model on your machine, a service, or a person. `speaker_questions` writes one question per passage with the possible speakers, `answers` reads the reply, and a second reading weighs the replies against the text. [Uncertain speakers](./docs/INTEGRATION.md#uncertain-speakers)

For the best accuracy, let a local model read the whole passage beside Graph and answer a second question where the two disagree. In a blind test on 117 passages of English fiction, Graph with a local Qwen3.5-9B reader named the right speaker on 88.4% of turns. [ModernBookNLP](https://github.com/gasmichel/ModernBookNLP_QA) named 84.9% (difference 3.6 points, 95% interval 1.1 to 6.4). Graph alone answers at once and named 72.1%. [Set up the reader](./docs/INTEGRATION.md#using-a-reader-that-detects-its-own-quotations), [the test](./docs/EVALUATION.md#blind-test-of-speakers-and-grouping-2026-12-27)

#### Name more speakers with the dialogue model

The [dialogue model](./docs/INTEGRATION.md#dialogue-model) is an 82 MB network that runs on the CPU and names speakers together with Graph. The npm package brings it along, and `readDocument` uses it. For the command line and Rust, unpack it once:

```bash
# On macOS the folder is ~/Library/Application Support/narrative-graph
mkdir -p ~/.local/share/narrative-graph
curl -L https://github.com/writerslogic/narrative-graph/releases/download/v0.11.0/dialogue-model.tar.gz | tar -xz -C ~/.local/share/narrative-graph
```

From then on `narrative-graph document` and `read_document` use it for English. Without it, or with `--graph-only`, Graph reads alone. On 182 development passages the right speaker is named on 86.7% of turns with the model and on 80.9% without it, and a wrong one on 10.3% and 14.7%. That is not a blind test. The model takes about a second for 1,000 words, Graph alone about a hundredth of that. [Details](./docs/EVALUATION.md#graph-with-the-dialogue-model-development-only-2026-12-28)

Pass `cast` when the characters are known: each member's id and the names the text uses for them. Every alias resolves to the member, names that match a member by title or diminutive join it ("Mr. Voss" joins an alias "Voss", "Ned" joins "Edward"), and speakers and listeners outside the cast are left unknown. Pass `separate` with pairs of names, taken from the ids and aliases the output shows, to keep two people apart that the reader joined. `aliases` and `cast` merge names; `separate` splits them.

The English reader uses speech tags, direct addresses and two-person turn-taking. The Chinese reader uses speech tags and direct addresses with names from caller aliases or recognized titles. It can also resolve singular first- and second-person pronouns within explicit role claims in attributed quotations, such as `我父親是林先生`. Document-wide character coreference, events and knowledge extraction use the English reader.

### Chapters and series

Use `Series` in Rust or `NarrativeSeries` in Node to analyze a chapter at a time. Assign each chapter a book number, chapter number and revision number. Updating an existing key replaces that chapter's evidence. Passing the cached revision reuses its analysis. The merged graph retains chapter-relative spans. Set a common ID in `Options.aliases` for forms such as `"Mr Darcy"` and `"Fitzwilliam Darcy"` to keep the same character across books and revisions. Query a pair with `relationship_history` in Rust or `relationshipHistory` in Node to read its state changes in book, chapter and source order.

## API

<details>
<summary><strong>Rust</strong> -- core extraction and types</summary>

| Item | What it does |
|------|-------------|
| `extract_candidate_triples(text, &Options)` | Run the heuristic pipeline over a passage |
| `Options { aliases, min_confidence, rejections, ontology, language, cast, separate, selection }` | Alias map, confidence floor, rejected triples, relation-vocabulary overrides, known characters, names to keep apart, which statements to report, and the text's language (`Language::English` by default, `Chinese`, `Spanish`, `Portuguese`, `Italian`, `German` or `French`) |
| `TripleCandidate { subject, relation, object, confidence, span, rule }` | One candidate fact; `span` is a byte range into the input, `rule` names the pattern that produced it |
| `extract_aggregates(text, &Options)` | Same pipeline, collapsed per fact instead of per sentence: one entry per triple, ordered by where the document first states it |
| `AggregateTriple { subject, relation, object, polarity, confidence, spans, rules }` | One fact with every span that stated it; `confidence` is the best of them, and repetition does not raise it |
| `find_conflicts(text, &Options)` | Claims a passage makes that cannot both be true: a fact and its denial, or two subjects where the relation admits one |
| `Conflict { kind, left, right }` | Both sides with their evidence; the crate does not decide which one the manuscript meant |
| `analyze(text, &Options)` | Candidates, aggregates and conflicts from one pass, as `Analysis { candidates, aggregates, conflicts }` |
| `analyze_document(text, &Options)` | Propositions and links, relationships, linked mentions, character profiles, dialogue, events, and knowledge |
| `read_document(text, &Options, Context)` | `analyze_document` with the installed dialogue model for English, or with Graph alone where there is none (feature `model`) |
| `DialogueLine { speaker, confidence, possible_speakers, .. }` | One line of dialogue; `is_guess()` tells a guessed speaker, and `possible_speakers` names two people where the line may be either's |
| `Series::update_chapter(position, revision, text)` | Add or replace a chapter and keep its current evidence in `Series::aggregates()` |
| `Series::refresh_all(chapters, workers)` | Read only the chapters whose text or context changed and return the facts added, changed and removed |
| `Context` | Narrator, shared name evidence, identities resolved elsewhere, the most threads to use, and a cancellation flag for the `_in` functions |
| `DocumentAnalysis::speaker_questions(text, certain)` | Questions about the lines whose speaker is less certain than `certain`; `SpeakerQuestion::answers` reads the reply |

</details>

<details>
<summary><strong>CLI</strong> -- extract from a file without embedding the library</summary>

```bash
narrative-graph extract chapter.txt --min-confidence 0.6 --format json
narrative-graph extract 紅樓夢.txt --language chinese
narrative-graph extract chapter.txt --format dot | dot -Tsvg > graph.svg
narrative-graph extract chapter.txt --format graphml > graph.graphml
narrative-graph document chapter.txt --ask http://127.0.0.1:8080
narrative-graph document chapter.txt --parse-local
```

`document --ask` writes the first result at once, puts the uncertain speakers to the model server at that address, and writes the refined result as a second line of JSON. Any server with an OpenAI-style chat endpoint works, such as `llama-server`. Without one, you get the first result twice and a warning.

`document --parse-local` uses an installed local Python spaCy English model to improve event arguments and assertion scope. See [predicted syntax](./docs/INTEGRATION.md#predicted-syntax-and-passage-ownership) for setup and parser options.

`--format dot` and `--format graphml` render the aggregated facts as a directed graph: nodes are entity names, each edge is labelled with its relation and weighted by the number of supporting spans, and denied facts are dashed in DOT or carry `denied=true` in GraphML. They cannot be combined with `--model`.

The CLI takes no alias map, so on Chinese text it finds only names written with a title (王夫人, 邢氏); bare given names such as 黛玉 need `aliases` through the library.

Installed alongside the crate (`cargo install narrative-graph --features cli` provides the `narrative-graph` binary), the same way `holographic-memory` ships `hms-admin` and `hms-eval` as bins in its own crate rather than separate packages. Useful for shell pipelines, CI checks, and inspecting output before wiring the library into an application.

For English prose, add the `model` feature to use a local student checkpoint alongside the rules. [Training and evaluation](./tests/corpus/README.md#local-student)

```bash
cargo run --release --features cli,model -- extract chapter.txt --model /path/to/checkpoint
```

In Rust, load the checkpoint once with `StudentModel::load` and call `extract_candidate_triples` or `extract_aggregates` on it. Both run locally on the CPU.

The same feature runs the narrative multi-task model ([`Writerslogic/narrative-multitask`](https://huggingface.co/Writerslogic/narrative-multitask), revision `v2`). It finds proper and nominal person mentions, links pronouns and aliases into character clusters, and names a speaker for each quotation. `NarrativeModel::load` checks `model.onnx` and `tokenizer.json` against the SHA-256 digests in the export's `manifest.json` and refuses a mismatch. `NarrativeModel::analyze(text, quotes)` returns the clusters with a confidence for every link.

```bash
cargo run --release --features model --example narrative_model -- /path/to/export chapter.txt
```

The speaker model is a second, separate export. It reads the raw text itself and returns every quotation with its speaker, a probability, and byte offsets, with a window plan API for caching and parallel runs. `SpeakerModel::load` verifies the export against its manifest digests. The npm binaries include the model runtime; no speaker model export is published yet, so you supply your own export directory or bytes. See [Speaker model](./docs/INTEGRATION.md#speaker-model).

The dialogue model is a small network that improves Graph's own speakers. `read_document(text, &options, Context::default())` uses the installed one, and reads with Graph alone where there is none. `DialogueModel::load` takes a folder of your own, and `DialogueModel::read` returns a `Context` for `analyze_document_in`, from which listeners, pronouns, facts and story follow. [Dialogue model](./docs/INTEGRATION.md#dialogue-model)

</details>

<details>
<summary><strong>Node.js</strong> -- extraction and types</summary>

| Function | What it does |
|----------|-------------|
| `extractCandidateTriplesNapi(text, opts?)` | Run the heuristic pipeline over a passage |
| `extractAggregatesNapi(text, opts?)` / `findConflictsNapi(text, opts?)` | Per-fact aggregates and conflicts, as in Rust |
| `analyzeNapi(text, opts?)` | All three results from one pass |
| `analyzeAsyncNapi(text, opts?)` | `analyzeNapi` on the libuv worker pool; returns a `Promise` and leaves the calling thread free |
| `analyzeDocumentNapi(text, opts?, evidence?)` | Relation analysis, linked mentions, character profiles, dialogue, timeline, events, and knowledge |
| `analyzeNamesAndDialogueNapi(text, opts?, evidence?)` | Linked mentions and attributed dialogue lines without event or relation extraction |
| `speakerQuestions(text, opts?, certain?, evidence?)` / `speakerAnswers(question, reply, confidence)` | Ask about uncertain speakers, and turn a reply into `evidence` for `analyzeDocumentNapi` |
| `readDocument(text, opts?, evidence?)` | `analyzeDocumentNapi` with the dialogue model of this package for English, on the worker pool; returns a `Promise` |
| `DialogueModel.installed()` or `DialogueModel.load(directory)`, then `analyzeDocument(text, opts?, evidence?)` or `analyzeDocumentAsync` | `analyzeDocumentNapi` with the speakers that a dialogue model and Graph find together |
| `new NarrativeSeries(opts?)` | Incrementally index chapters with `updateChapter(book, chapter, revision, text)`, or `refreshChapters(chapters, workers?)` to read what changed and get the difference |

Spans in Node are UTF-16 code unit offsets, so `text.slice(span[0], span[1])` returns the evidence. The Rust API reports UTF-8 byte offsets; the two differ on non-ASCII text.

`opts` accepts `aliases`, `minConfidence`, `rejections`, `ontology`, `cast`, `separate`, `selection` (`'high_precision'`, `'standard'` or `'discovery'`), and `language` (`'english'`, `'chinese'`, `'spanish'`, `'portuguese'`, `'italian'`, `'german'`, `'french'`, or a BCP 47 tag for one of them, such as `'pt-BR'`). The package exports TypeScript definitions through `index.d.ts`.

</details>

## Guides

- **[Architecture](./docs/ARCHITECTURE.md)** -- the extraction pipeline and confidence scoring
- **[Integration with holographic-memory](./docs/INTEGRATION.md)** -- extracting, thresholding, and feeding a Meaning Memory store
- **[Evaluation](./docs/EVALUATION.md)** -- what is measured, what is not, and the recall and precision numbers on real prose
- **[Languages](./docs/LANGUAGES.md)** -- the readers, dialogue rules and parser models for each language
- **[Contributing](./CONTRIBUTING.md)** -- development setup and conventions

## Requirements

- **Rust 1.77+** or **Node.js 18+**
- No API key, no network access, no external service of any kind

## Development

```bash
git clone https://github.com/writerslogic/narrative-graph.git
cd narrative-graph
cargo test                          # segmentation + heuristic pipeline
cargo test --all-features           # adds the ts-rs binding-export tests
cargo tree                          # should print this crate and nothing else
npm install && npm test             # node --test tests/node
npm run test:types                  # strict TS check against generated bindings
```

TypeScript definitions in `bindings/` are generated from the Rust types via `ts-rs` — don't hand-edit them.

## Why narrative-graph

| | Hand-written regex | General-purpose NLP toolkit | LLM-based extraction | **narrative-graph** |
|---|:-:|:-:|:-:|:-:|
| Runs offline, no API key | yes | yes | no | **yes** |
| Tuned for narrative prose (dialogue attribution, familial/social relations) | you build it | no | depends on prompt | **yes** |
| Confidence score per candidate | no | model-dependent | inconsistent across calls | **yes** |
| Source span on every candidate | you build it | sometimes | rarely | **yes** |
| Cost per extraction | free, but brittle | free, general-purpose | API cost + latency | **free, microsecond-scale** |
| Output shape ready for a relational store | you build it | you build it | you parse it | **yes -- matches `memorizeTriplet`/`relate_phase`** |

narrative-graph isn't trying to out-perform an LLM at open-domain relation extraction — it's trying to be the thing you reach for when a manuscript's characters and relationships need to become structured facts, offline, cheaply, and repeatably, with enough provenance on each candidate that a human or a downstream store can decide what to trust.

## Credits

The built-in speaker, listener and pronoun models were fitted in part on the [Project Dialogism Novel Corpus](https://github.com/Priya22/project-dialogism-novel-corpus) and [LitBank](https://github.com/dbamman/litbank), both published under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## Contributing

We welcome contributions of all sizes. Check the [issue tracker](https://github.com/writerslogic/narrative-graph/issues) for `good first issue` labels, or see [CONTRIBUTING.md](./CONTRIBUTING.md) for development setup.

The sentence-level pipeline, whole-document aggregation, cross-sentence pronoun linking, and contradiction detection are all in place; the design discussion behind each is preserved in the closed [enhancement issues](https://github.com/writerslogic/narrative-graph/issues?q=is%3Aissue+label%3Aenhancement). New relation forms and language packs follow the same path: open an issue stating the prose pattern and how the result will be measured, then a patch.

**Areas where help is especially welcome:**
- Additional relation-verb patterns for non-English narrative conventions
- Integration examples for stores other than `holographic-memory`

## Security

Found a vulnerability? Please report it privately — see [SECURITY.md](./SECURITY.md).

The `pos` feature's English lexicon, rules and test sentences were written for this crate and use
no third-party word list or corpus.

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
