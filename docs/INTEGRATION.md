# Integration

## Installing

```bash
npm install narrative-graph
```

The npm archive bundles the native addon for macOS (arm64 and x64), Linux
(arm64 and x64 on glibc and musl), and Windows (arm64 and x64). It includes
CommonJS and ESM entry points with their own TypeScript declarations. The
declarations use the generated N-API types and shared Rust enum literals.
Both entry points load the addon from the installed archive. Remove any
direct dependency on the legacy `narrative-graph-<platform>` packages when
upgrading.

## Node (CommonJS)

```js
const { extractCandidateTriplesNapi } = require('narrative-graph')

const candidates = extractCandidateTriplesNapi("Elena is Marco's sister.")
// [{ subject: 'elena', relation: 'sister_of', object: 'marco',
//    confidence: 0.85, span: [0, 23], rule: 'possessive-sister-pattern' }]
```

## Node (ESM)

```js
import { extractCandidateTriplesNapi } from 'narrative-graph'

const candidates = extractCandidateTriplesNapi('Marco mentors Dev.')
```

## TypeScript

Import the functions and their option and result types from the package root.

```ts
import { extractCandidateTriplesNapi, NapiOptions, NapiTripleCandidate } from 'narrative-graph'

const opts: NapiOptions = {
  aliases: { Marcus: 'marcus_hale', 'Mr Marcus Hale': 'marcus_hale' },
  minConfidence: 0.7,
  ontology: { mentors: 'mentorship' },
}

const candidates: NapiTripleCandidate[] = extractCandidateTriplesNapi(text, opts)
```

`opts` is optional — omit it, or pass `undefined`/`null`, to run with
defaults (no aliases, no confidence floor, no ontology remapping).

### Options

| Field | Type | Default | Effect |
|---|---|---|---|
| `aliases` | `Record<string, string>` | `{}` | Surface form → canonical entity name. Any mention matching a key resolves to the mapped value. A key carrying an uppercase character matches the mention's surface form exactly — the capitalized run with `.` dropped as a separator, so `Mr Marcus Hale`. A wholly lowercase key is a lexicon entry: the phrase is searched for as a literal, word-bounded, case-insensitive match and becomes a mention of the mapped name (`the detective` → `marcus`), unless it overlaps a mention already detected, in which case it is dropped — so a lexicon key is for a phrase carrying no capitalized name, and `ms. chen` never fires because the run `Ms Chen` is already there. A pronoun can take a lexicon mention as its referent, and a pronoun the mention covers is replaced by it. |
| `minConfidence` | `number` (0.0–1.0) | `0.0` (all candidates) | Candidates below this score are filtered out. Passing a value outside `[0.0, 1.0]` throws. |
| `rejections` | `Array<{ subject, relation, object }>` | `[]` | Triples the caller has already judged wrong; a candidate matching one is not emitted. The three values are the normalized ones as they appeared on the candidate, so `relation` is the name *after* any `ontology` remapping. Keying on the triple rather than the span means a rejection survives an edit to the manuscript, at the cost of applying document-wide. The crate persists nothing: the set is yours to store and hand back on the next run. A rejection suppresses and does nothing else — it reweights no other candidate. |
| `ontology` | `Record<string, string>` | `{}` | Recognized relation name → caller-supplied vocabulary. Relations not present in the map pass through with their heuristic default name. |
| `cast` | `Array<{ id, aliases? }>` | `[]` | The known characters. Each alias resolves to the member's `id` as an `aliases` entry would, written with or without periods (`Mr. Voss` matches the text's `Mr Voss`). A character whose names match one member exactly, by a Mr./Monsieur title (`Mr. Voss` and `Voss`), or by an untitled diminutive (`Ned` and `Edward`) takes the member's id. In `analyzeDocumentNapi`, a dialogue speaker or listener who is no member becomes `null`; characters outside the cast keep their own profiles. An `aliases` key wins over a cast alias, and an alias two members share resolves to neither. |
| `separate` | `Array<[string, string]>` | `[]` | Pairs of names that are different people, each matched against a character's id or aliases without case or periods. No character joins two separated names, directly or through a third. It undoes the reader's joins only: names that `aliases` or `cast` map to one id stay one character. An entry that is not two strings throws. |
| `selection` | `"high_precision" \| "standard" \| "discovery"` | `"standard"` | Which statements reach candidates, aggregates and conflicts. `"standard"` leaves out what the text only imagines, wishes, doubts or calls possible. `"high_precision"` also leaves out what characters say and what turn-taking implies. `"discovery"` keeps everything. `timeline` marks each fact with its `factuality`, `modality` and `speaker`. |

### Result shape

Each `NapiTripleCandidate`:

| Field | Type | Meaning |
|---|---|---|
| `subject` | `string` | Normalized subject entity (lowercase, spaces → underscores) |
| `relation` | `string` | Relation type, after ontology remapping if applicable |
| `object` | `string` | Normalized object entity |
| `confidence` | `number` | 0.0–1.0 |
| `span` | `number[]` | `[start, end)` byte range in the input text |
| `rule` | `string` | Name of the extraction rule that produced this candidate |

### Aggregating a whole document

`extractCandidateTriplesNapi` works sentence by sentence and keeps the
highest-confidence candidate per triple, so the spans of every other statement
of the same fact are discarded. `extractAggregatesNapi(text, opts?)` runs the
same rules and keeps them:

```ts
const aggregates = extractAggregatesNapi(
  "Elena is Marco's enemy. Dev works at the Archive. Elena is Marco's ally.",
)
// → enemy_of, works_at, ally_of — in the order the passage states them
```

Each `NapiAggregateTriple` carries `subject`, `relation`, `object`, plus:

| Field | Type | Meaning |
|---|---|---|
| `polarity` | `"asserted" \| "denied"` | Whether the passage states the fact or states that it does not hold. Text that settles neither — a conditional, a modal, a question, a complement its main verb holds open — produces no entry at all. |
| `confidence` | `number` | The best of its supporting candidates. Repetition does not raise it: a restatement in fiction is not independent evidence, so `spans.length` is what reports corroboration and the score deliberately ignores it. |
| `spans` | `number[][]` | Every `[start, end)` that stated the fact, in document order |
| `rules` | `string[]` | The rules that produced them, first occurrence first, without repeats |
| `reported` | `boolean` | Only characters state the fact, never the narration |

A relation that reads the same both ways, such as `friend_of` or `spouse_of`,
lists its two IDs alphabetically, so either phrasing gives one entry.

The array is ordered by each entry's first span, so two facts about the same
pair can be read in the order the story states them — which is what makes
`enemy_of` in chapter 2 and `ally_of` in chapter 20 a character arc rather
than a contradiction. `extractCandidateTriplesNapi` keeps its own order, by
triple, and is unaffected.

### Finding contradictions

`findConflictsNapi(text, opts?)` returns the claims a passage makes that cannot
both be true. Each `NapiConflict` carries `kind` plus `left` and `right`, two
`NapiAggregateTriple`s with their own spans:

| `kind` | Means |
|---|---|
| `"denial"` | The passage asserts a fact and denies the same fact. |
| `"cardinality"` | The relation admits one subject per object — `mother_of`, `father_of` — and two subjects are asserted over one object. |

`left` is the claim the passage makes first. Neither side is marked true:
deciding that needs the manuscript, so both carry their evidence and the
decision stays with you.

A relation that simply changes over a story is never a conflict. `enemy_of`
early and `ally_of` late is what a narrative does, and reporting it would bury
real continuity errors under every character arc in the book.

Two limits worth knowing. A denial has to be phrasable as a triple, so "Elena
is not Marco's sister" is representable and "Elena was an only child" is not —
the latter names no second entity, so no rule fires on it either way. And a
denial expressed outside the text between the two mentions is invisible: "It
was a lie. Elena is Marco's sister." reads as a plain assertion.

### Error handling

The only error the current pipeline raises is an out-of-range
`minConfidence`. It surfaces as a thrown `Error` (Rust's
`napi::Status::GenericFailure`) with a message containing "confidence
threshold":

```js
try {
  extractCandidateTriplesNapi(text, { minConfidence: 1.5 })
} catch (err) {
  // err.message: "Confidence threshold must be between 0.0 and 1.0, got 1.5"
}
```

## Rust

```toml
[dependencies]
narrative-graph = "0.3"
```

```rust
use narrative_graph::{extract_candidate_triples, Options};

let candidates = extract_candidate_triples(
    "Elena is Marco's sister.",
    &Options::default(),
)?;
```

## Propositions and links

Use `analyze_document`, `analyzeDocumentNapi`, or a chapter from `Series` /
`NarrativeSeries`. English analysis returns two source-ordered arrays.
Existing document records continue to carry the four specialized `events`
and the relationship, knowledge, lock, transfer, attribute, and dialogue
evidence. Serialized Rust documents from older versions deserialize with
empty proposition arrays.

| Field | Meaning |
| --- | --- |
| `propositions[].predicate` | Anchor in the exact input. Slice it to read the surface predicate. |
| `propositions[].span` | Clause span. Controlled or coordinated arguments and clause-leading time cues can use source spans outside this range. |
| `arguments[].role`, `span`, `entity` | Candidate semantic role, exact phrase span, and mention or dialogue identity when resolved. A surface phrase without an identity can still participate. |
| `kind`, `rule` | Candidate semantic class and the observed construction used to extract it. The same predicate can appear at different anchors. |
| `factuality`, `modality`, `polarity` | Source stance, overt modal force, and positive or negative phrasing. `asserted` factuality with `actual` modality is an unmodalized assertion by the narrative. A positive polarity on a question, quote, or embedded clause does not establish that it occurred. |
| `speaker`, `listener`, `utterance` | Canonical dialogue attribution and the exact spoken fragment containing the anchor, when available. |
| `proposition_links` / `propositionLinks` | Directed links. `from` and `to` are predicate anchors in the same analysis. `cue` points to the words expressing the link. |

On `state_change`, `source` identifies a stated prior state and `state`
identifies a stated result. An onset can carry only `state`. An explicit
termination such as “was no longer open” carries only `source`. In an active
construction with a separately named affected participant, `patient`
identifies the state holder. An omitted role leaves that part of the
transition unspecified. Read polarity, modality and factuality before using
the transition as evidence of occurrence.

`time` can cover a prepositional phrase with its cue, such as “until noon”,
or a relative phrase, such as “two hours earlier”. A `before` link can point
opposite to source order. In a sequence separated by a semicolon, “then” is
the link cue and a `time` argument on the following clause. The clause span
starts after the cue. Across paragraph boundaries, an anchored phrase such
as “two hours earlier” or “the following day” can select an unambiguous
preceding assertion.

Graph compares successive positive narrator assertions with a single
calendar anchor of the form `in YYYY` or `on YYYY-MM-DD`. A `before` link
requires disjoint calendar ranges. Both endpoints retain their `time`
arguments, and `cue` addresses the phrase in the second clause in source
order. “Until noon” supplies an applicability endpoint. Dayparts in
separate passages require shared date evidence to be comparable.

`cause` runs cause to effect. `condition` runs an if-clause to its dependent
clause. `prerequisite` records necessity expressed with `only if`.
`before` runs earlier to later. `overlap` records a temporal association
licensed by a connective such as `when` or `while`.
`content` and `purpose` run from the governing clause to its complement.
Keep the status of both endpoints when projecting links, including causes
expressed inside quotations or questions. Cross-sentence causal continuations
require an overt cue and an unambiguous preceding assertion. This can span
a paragraph boundary.
Chinese continues to produce the established evidence arrays.

All spans are half-open. Rust and CLI JSON report UTF-8 bytes. Node uses
UTF-16 code units, including for arguments, utterances and link endpoints.
Keep the original input or a revision key next to any stored evidence.
Predicate spans identify occurrences within one revision. For identities
across chapters or revisions, use caller cast IDs and aliases.

Rust projectors can compare `Proposition::canonical_key(text)` across
occurrences. The key uses normalized predicate forms, semantic roles and
supported participant IDs. A definite surface phrase can provide a local
comparison key when no character ID is available. `state_key(text, role)`
compares an observed or resulting `State` with a stated prior `Source`.
The helpers return optional opaque keys scoped to this document. Keep the
original source anchors and assertion context when comparing keys.

### Predicted syntax and passage ownership

`analyze_document_with_syntax` accepts an English dependency forest alongside
the source text. Tokens are sorted by nonoverlapping UTF-8 byte spans. Each
governor is an index in the same array, and a root points to itself. The
joint mode uses these predictions for governed assertion scope, controlled
and coordinated arguments, and proposition-level quote attribution.
`analyzeDocumentWithSyntaxNapi` accepts the same token structure with UTF-16
source spans and returns the usual document view. Reject and regenerate
the forest if the source revision changes.

For a local parser and the CLI, prepare the dependency tokens with
`tests/corpus/tools/prepare_dependency_syntax.py` and call
`narrative-graph document chapter.txt --syntax syntax.json`. This script
parses bounded source windows and rebases tokens before decoding. The
extractor resolves identities and evidence over the full input document.

To project across scenes, supply sorted, disjoint `SourcePassage` records
with an ID, text revision and byte range to
`DocumentAnalysis::proposition_evidence`. The CLI `--passages` option
emits the same owned evidence view. Each predicate, argument, utterance,
and link cue retains its document range and any passage-local placement.
Store cross-passage links with both endpoint owners. The view reports
unowned spans, unresolved participant identities and unattributed
quoted propositions.

Calendar comparisons carry derived provenance. An earlier state match
requires a distinct actual narrator assertion about the same grounded
holder and a supported ordering anchor. Its scope is the stated earlier
state.
`canonical_key_with_lemma` accepts an independently predicted lemma for
content comparison. Use each occurrence's original predicate and source
revision as its identity.

### Narrative Lens

The frozen projector consumes `events`, `knowledge`, and `timeline`.
Upgrading the package alone preserves that path. A proposition-aware
projector needs to map explicit supported roles and link endpoints to Lens
facts and premises, retain attribution and stance, and resolve each anchor
to an exact scene-local source span. Keep the inference engine unchanged
when evaluating the projection. The evaluation harness exercises the
existing annotation input as a separate mapping condition. [Evaluation](./EVALUATION.md)

### Supplying coreference and speakers

Pass identities resolved elsewhere, such as `narrative-multitask` output, as the
third argument of `analyzeDocumentNapi`, or through `Context` in Rust:

```ts
analyzeDocumentNapi(text, opts, {
  mentions: [{ span: [16, 32], name: 'Nora', confidence: 0.8 }],
  speakers: [{ quote: [40, 58], speaker: 'Elena', confidence: 0.9 }],
})
```

They fill gaps and never replace what the reader resolved. A name must match one
character the text or options already establish. `evidence.subject.supplied` and
`dialogue.lines[].supplied` show where they were used. The CLI reads the same
object from `--resolved FILE`, with UTF-8 byte offsets.

### Updating a graph after an edit

`NarrativeSeries.refreshChapters(chapters, workers)` reads only the chapters whose
text or evidence changed and returns `{ read, added, changed, removed }`. Apply
`removed` and `changed` by `(subject, relation, object, polarity)`. Spans move when
text before them changes, so an edited chapter can report facts as `changed` for
position alone. In Rust, use `Series::refresh_all`, or `refresh_chapter` for one.

### StoryLogic

Upgrade the Rust dependency to 0.4 only after the release is available.
The existing paragraph importer gates document analysis on its legacy
knowledge and state-end prefilters. Read propositions through the document
path independently of those prefilters. Persist the source key, revision,
window origin, and local spans. If the importer chunks a paragraph into
smaller parts, analyze the complete paragraph to retain supported
cross-sentence links. Translate both endpoints before storing them. Enable
automatic use of a new role or link only when its projection is validated
for reader visibility and temporal scope.

## CLI

```bash
cargo install narrative-graph --features cli
narrative-graph extract chapter.txt --min-confidence 0.6 --format json
narrative-graph document chapter.txt
narrative-graph extract chapter.txt --selection high-precision
```

Reads a file (or `-` for stdin) and writes candidates as `text` (default) or
`json` to stdout — useful for a shell pipeline or a CI check without
embedding the library.

## Feeding a downstream store

`TripleCandidate` / `NapiTripleCandidate` are plain `(subject, relation,
object)` facts with no opinion on storage. The shape lines up directly with
a relational-fact store's write API — for example
[`holographic-memory`](https://github.com/writerslogic/holographic-memory)'s
`memorizeTriplet(id, subject, relation, object)`:

```js
const { extractCandidateTriplesNapi } = require('narrative-graph')
const { HolographicMemorySystem } = require('holographic-memory')

const hms = new HolographicMemorySystem(16384, './storage', { meaningEnabled: true })

const candidates = extractCandidateTriplesNapi(chapterText, { minConfidence: 0.7 })
for (const [i, c] of candidates.entries()) {
  await hms.memorizeTriplet(`fact-${i}`, c.subject, c.relation, c.object)
}
```

narrative-graph does not depend on `holographic-memory`, or on any store —
this is one integration pattern, not a requirement. Filter on `confidence`
before writing, and keep `span`/`rule` alongside the fact in your own store
if you need to show provenance or support later correction.
