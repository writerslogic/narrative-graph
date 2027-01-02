# Integration

## Installing

```bash
npm install narrative-graph
```

The npm archive bundles the native addon for macOS (arm64 and x64), Linux
(arm64 and x64 on glibc and musl), and Windows (arm64 and x64). It includes
CommonJS and ESM entry points with their own TypeScript declarations. The
declarations use the generated N-API types and shared Rust enum literals.
The Linux GNU addons are built and tested on Ubuntu 22.04 with glibc 2.35.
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

## WebAssembly

The opt-in `wasm` feature exports `analyze`, `analyzeScene` and `analyzeNamesAndSpeech`.
Each takes `(text, optionsJson?)` with Rust field names such as `min_confidence`.
Each returns JSON with UTF-8 byte offsets. Invalid options throw. Add the `pos`
feature to expose `tag_parts_of_speech(text, language)` and
`tag_without_features(text, language)`. Leave `model` disabled for Wasm builds.

```sh
cargo build --release --target wasm32-unknown-unknown --features wasm
wasm-bindgen --target nodejs --out-dir pkg target/wasm32-unknown-unknown/release/narrative_graph.wasm
```

The `wasm-bindgen` CLI version must equal the pinned `wasm-bindgen` crate version. The
generated `pkg/` is a build output and is not committed or published.

## Rust

```toml
[dependencies]
narrative-graph = "0.12.4"
```

```rust
use narrative_graph::{extract_candidate_triples, Options};

let candidates = extract_candidate_triples(
    "Elena is Marco's sister.",
    &Options::default(),
)?;
```

## Names and speech

Use `analyze_names_and_speech` or `analyze_names_and_speech_in` to highlight
name mentions and spoken passages. The result contains two arrays of half-open
byte ranges. `names` includes only mentions of kind `Name`. `spoken` follows
`Dialogue::spoken_passages()`, so a speech tag between two quoted parts stays
outside both ranges. This result has no speaker, listener or pronoun identities.
The CLI flag `document --names-speech-only` skips the installed dialogue model.
Node's `analyzeNamesAndSpeechNapi(text, opts?, evidence?)` uses UTF-16 ranges.

An editor can reuse existing word boundaries on the same text. Supply ordered,
nonempty, nonoverlapping UTF-8 byte ranges. Omitted words, compounds and punctuation
still follow Graph's own segmentation rules. The following Rust example uses
the `pos` feature.

```rust
use narrative_graph::{Context, Options, WordBoundaries};

fn main() -> narrative_graph::Result<()> {
    let text = "Nora ran quickly.";
    let words = WordBoundaries::new(text, [[0, 4], [5, 8], [9, 16]])?;
    let ranges = words.analyze_names_and_speech_in(&Options::default(), &Context::default())?;
    let tags = words.tag_without_features("en")?;
    println!("{ranges:?} {tags:?}");
    Ok(())
}
```

For text without existing boundaries, use `pos::tag_without_features` in Rust
or `tagWithoutFeatures` in Node. These return the usual token ranges, quality
and tags with empty `feats` strings. Use `pos::tag` or `tagPartsOfSpeech`
when you also need grammatical features.

When a caller needs only character mentions and attributed dialogue lines,
`analyze_names_and_dialogue` and `analyze_names_and_dialogue_in` return those
fields without the event and relation passes. Node callers can use
`analyzeNamesAndDialogueNapi`. The CLI accepts `document --names-dialogue-only`.
Mention spans and dialogue lines have the same source offsets and attribution
as full document analysis. Response links require propositions and are empty in
this mode.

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
`enables` and `prevents` run from the stated enabling or blocking event to its
possible or blocked result. They require an explicit cue and do not establish
that the result occurred; the result proposition remains `embedded`. A
`counterfactual` factuality labels both sides of an explicit past conditional
construction such as “If she had opened it, he would have escaped.” It does not
assert the opposite of either clause as fact.
`before` runs earlier to later. `overlap` records a temporal association
licensed by a connective such as `when` or `while`.
`content` and `purpose` run from the governing clause to its complement.
Keep the status of both endpoints when projecting links, including causes
expressed inside quotations or questions. Cross-sentence causal continuations
require an overt cue and an unambiguous preceding assertion. This can span
a paragraph boundary.
`applies_from` and `applies_until` qualifiers attach an explicit `since`/`from` or
`until` time phrase to the proposition it bounds. The qualifier's `cue` is the
original time-argument span. These are unary applicability bounds: a time phrase
does not provide a second predicate for `proposition_links`. A bound does not
by itself establish a separate state-change event.
Chinese continues to produce the established evidence arrays.

### Spanish, Portuguese, Italian, German and French

`Options.language` selects a reader: `Language::Spanish`, `Portuguese`, `Italian`, `German` or
`French` (`"spanish"` and so on in Node, `--language spanish` in the CLI). Node also accepts a BCP
47 tag such as `"pt-BR"` or `"fr-CA"`, and `Language::from_tag` maps one to a reader, or to `None`
for a language without one. Each reader knows its language's honorifics, subject pronouns, speech
verbs, kinship nouns joined by its genitive ("la hermana de Marco", "a irmã do Paulo"), plural
kinship, marriage and work phrases, and section labels such as "Capítulo 3", "Kapitel IV" and
"Prologue", which are read as headings, not names. Dialogue in « », „ “, » « or curly quotes is
attributed to the speaker its tag names.

- Spanish, Portuguese and Italian read dash dialogue: a paragraph opening with a raya or travessão
  is a speaker turn whose tag sits between dashes, and the speech resumes after the tag, whether
  the closing dash is spaced ("— disse Ana — e não volto") or written against the tag ("—dijo
  Ana—. No vuelvo"). A tag after the turn's own question or exclamation stays with it.
- French also reads dash turns, tags written inside the quotation (« Oui, dit-il, je viens. »),
  inverted tags ("dit-il", "s'écria-t-elle") and elided articles ("d'Élodie", "l'oncle de Marc").
- German capitalizes every noun, so its reader rules out a capitalized word that its noun list,
  a noun suffix (-ung, -heit, -keit, -schaft) or a preceding article marks as a noun. A name that
  takes the genitive s only before nouns ("Annas Bruder") joins the plain name the text also uses;
  "Andreas" beside "Andrea" stays apart.

These readers use the original mention and dialogue proposals rather than the contextual resolver,
so `Resolution` has no effect. Events, propositions and knowledge extraction remain English-only.
Known gaps: clitic pronouns and null subjects are not resolved; a dash turn whose tag puts a clitic before the verb
("— No, gli disse Elena.") has no speaker; a French pronoun tag names
a speaker only when the character's gender is known; German "Annas Bruder Max" yields no relation
(the "von" form does), and verb-final clauses ("hat Max geheiratet") are missed.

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
`analyze_document_with_syntax_in` also accepts the same `Context` as ordinary
document extraction, including supplied identities, cancellation and thread
limits. The CLI accepts `--resolved` and `--threads` together with `--syntax`.
`analyzeDocumentWithSyntaxNapi` accepts the same token structure with UTF-16
source spans and optional resolved evidence as its fourth argument; it returns
the usual document view. Reject and regenerate
the forest if the source revision changes.

For a local parser and the CLI, prepare the dependency tokens with
`src/bin/prepare_dependency_syntax.py` and call
`narrative-graph document chapter.txt --syntax syntax.json`. This script
parses bounded source windows and rebases tokens before decoding. The
extractor resolves identities and evidence over the full input document.
With Python, spaCy, and a local English model installed, the CLI can do both
steps in one call: `narrative-graph document chapter.txt --parse-local`.
`--parser-python` selects the interpreter and `--parser-model` selects the
installed model. This option runs the same bounded parser script used by the
evaluation tools and does not change the default dependency-free reader.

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

### Reviewing a cast in Rust

Use `analyze_with_identities_in` to retain the ordinary document and its
identity alternatives in one read. For a separate cast review,
`CastReader::read` matches literal names and English pronouns against
caller-supplied agreement hints. Inspect `truncated` and the link basis before
using a result. `CastReader::agreement` estimates hints from titles, given
names and unquoted prose. An unknown or conflicting hint leaves the group
undecided. These grammatical hints carry no author approval.

`group_mentions` accepts observed spellings with optional context vectors.
Pass an empty slice for missing context. `CandidateKind::Person` preserves
name order and `CandidateKind::Thing` keeps symbol punctuation. Use
`identity_tokens` for matching keys and retain the original spellings.

### Supplying coreference and speakers

Pass identities resolved elsewhere, such as `narrative-multitask` output, as the
third argument of `analyzeDocumentNapi`, or through `Context` in Rust:

```ts
analyzeDocumentNapi(text, opts, {
  mentions: [{ span: [16, 32], name: 'Nora', confidence: 0.8 }],
  speakers: [{ quote: [40, 58], speaker: 'Elena', confidence: 0.9 }],
})
```

Supplied mentions fill gaps. Supplied speakers are weighed by `confidence`
against the reader's own: one that agrees makes the line surer, and a surer one
replaces a guess. A speech tag always stands. A name must match one
character the text or options already establish. `evidence.subject.supplied` and
`dialogue.lines[].supplied` show where they were used. The CLI reads the same
object from `--resolved FILE`, with UTF-8 byte offsets.

### Guesses and two possible speakers

A line gets a speaker when somebody is likely enough. On 182 development passages the speakers were
right this often:

| `confidence` | Meaning | Graph alone | With the dialogue model |
|---|---|---:|---:|
| 0.85 and more | an answer to rely on | 95% | 96% |
| 0.70 to 0.85 | likely | 78% | 76% |
| 0.50 to 0.70 | the likeliest of several | 63% | 70% |
| 0.35 to 0.50 | uncertain | 53% | 56% |
| below 0.35 | a guess | 37% | 44% |

A line without a speaker had nobody likely enough even for a guess.

`DialogueLine::is_guess` is true for the guesses. To leave them out, treat such a line as one without
a speaker. Graph alone adds its guesses last, so no listener, pronoun, fact or other line is drawn
from them, and a reader's answer always replaces one. The dialogue model's guesses count as its
answers, and the rest of the reading follows from them.

`possible_speakers` (`possibleSpeakers` in Node) names two people, the likelier first, where the
second has a chance of at least 0.15. The first is always the line's `speaker`. The person spoken to
is never one of them. An editor can offer both names for a click. On development passages one of the
two is right on 75% of such lines with Graph alone and on 84% with the dialogue model. The first
alone is right on 55% and 68%.

### Uncertain speakers

`confidence` on a dialogue line is the chance that its speaker is right. Ask a
language model, or a person, about the lines below 0.85:

```ts
const first = analyzeDocumentNapi(text, opts) // show this at once
const speakers = []
for (const question of speakerQuestions(text, opts)) {
  const reply = await askModel(question.prompt) // such as {"1":"A","2":"C"}
  speakers.push(...speakerAnswers(question, reply, 0.6))
}
const refined = analyzeDocumentNapi(text, opts, { speakers })
```

The last argument of `speakerAnswers` is how often this answerer is right. Too
high a value lets its mistakes replace good answers, so measure it, or start at
0.6. Answer in any order, or only in part. In Rust, use
`DocumentAnalysis::speaker_questions`, `SpeakerQuestion::prompt` and
`SpeakerQuestion::answers`. On the command line,
`narrative-graph document chapter.txt --ask http://127.0.0.1:8080` does all of
this with a local model server, for at most `--ask-seconds`.

### Using a reader that detects its own quotations

When a local reader detects quotation boundaries and speaker identities itself,
pass its evidence to `analyze_reader_dialogue_in(text, evidence, options, context)` in Rust,
`analyzeReaderDialogueNapi(text, evidence, options)` in Node, or
`narrative-graph document chapter.txt --reader-evidence reader.json`.
The evidence contains `identities` with `id` and `aliases`, and `quotes` with
`span`, exact `quote` text, and a speaker ID when available. Rust and the CLI
take UTF-8 byte spans. Node uses UTF-16.

The result uses the reader’s quotation boundaries and keeps Graph’s speaker at
measured confidence of at least 0.85 when a spoken fragment overlaps. Each
attribution identifies its source. The optional reader supplies its evidence from
the exact same prose.

For each line, `reporting_subject` marks the words doing the speaking in the
reporting clause, including an unresolved “she” in “she said”. When Graph supplies
the selected speaker, `speaker_mention` can point to the mention behind its
decision, including a name earlier in the passage. Either range can be absent.
Use the half-open ranges to inspect the text. Keep pronouns out of character
aliases. Node returns `reportingSubject` and `speakerMention` in UTF-16 units.

With a document already in hand, `DocumentAnalysis::reconcile_reader_dialogue_with`
reuses it. This can recover a matching mention within a saved tag. The one-pass
reader API also preserves unresolved subjects and candidate mentions during decoding.

When the external reader leaves the speaker blank, Graph can also keep an
immediate reply by the previous line's likely listener. The listener needs
at least 0.85 confidence. Graph must independently name that person above its
guess threshold. A paragraph break alone is fine. Narration or a scene break ends the exchange.

Where Graph and the reader name different people, asking the reader once more
settles the line better than either first answer. `DocumentAnalysis::reader_questions`,
`readerQuestionsNapi(text, evidence, options)` or `--reader-questions` gives the
prompts: the passage with the agreed speakers written in and the open lines
numbered. Send both prompts of each question with token probabilities on, since
the second has the names in the other order. Put the log probability of Graph's
speaker less that of the reader's own, averaged over the two, in the evidence's
`answers` (`graph_over_reader`, or `graphOverReader` in Node) and reconcile again. Lines without an
answer keep the 0.85 rule.

Suppose Mara addresses Éva and Graph hears Éva reply to Mara. The reader
initially gives both lines to Mara. With an answer to the second question, Graph
checks whether the reader has called the listener the speaker. Both listener
links must reach 0.85 confidence, and the two turns must be neighbours in
the same scene. Graph compares the log odds of the disputed listener link with
the reader’s answer. A stronger vote for Mara leaves the usual decision in place.
The check uses the existing identity matches and adds no reader calls.

Both systems' characters become one list, so a person keeps one ID whichever
system answers a line. An ID starts with `g:` when Graph knows the person and
with `r:` when only the reader does, and `aliases` holds the names from both.
A line whose speaker neither can name gets an ID that starts with `u:` and has no
aliases. Such lines share one ID while each is at most four quotations after the
last. Two identities are linked in one of these ways:

- They share a name that belongs to one Graph character. If several Graph
  characters have that name, one of them must share at least twice as many lines
  with the reader's identity as any other.
- The reader gives at least two of a Graph character's lines, and at least 60% of
  them, to one identity, and has no identity of its own for that character. It
  takes three lines when this would join two Graph characters.
- Both mean the first-person narrator. A reader may answer "I", or give one name to
  at least two of the lines that Graph hears an "I said" on, and to at least 60% of
  them.
- Both speak, and one name fits inside the other: `Alice` and `Alice Carr`, `the
  driver` and `the bus driver`, `the captain` and `Captain Brady`, `Mr. Bennet's
  wife` and `Mrs. Bennet`. Nobody else may fit, and the two may not answer each
  other.
- The reader calls someone only "she", and one woman speaks. If Graph names a
  speaker whose sex fits, Graph's answer stands instead.

Conflicting genders, "Miss" against "Mrs.", and different full names block a
link, including through a third identity. Matching reader IDs
alone never link anyone. `separate` and distinct `cast` members or alias targets
are always kept apart. Node takes them in its `options`. In Rust, pass the options
used for the analysis to `reconcile_reader_dialogue_with`.

`examples/local_reader.py` builds that evidence with Python 3.10+ and a local
llama.cpp server. Verify that the GGUF has SHA-256
`03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8`.
[llama.cpp b12909](https://github.com/ggml-org/llama.cpp/releases/tag/b12909),
[Unsloth Qwen3.5-9B Q4_K_M](https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/blob/main/Qwen3.5-9B-Q4_K_M.gguf)

```sh
llama-server -m qwen35-9b.gguf --host 127.0.0.1 --port 8080 --reasoning off -np 1 -c 12288
python3 examples/local_reader.py chapter.txt --settle > reader.json
narrative-graph document chapter.txt --reader-evidence reader.json
```

Use a GPU-enabled build of llama.cpp and add `-ngl 99` to offload layers when
the model fits. On hardware that can serve two requests concurrently, set
`-np 2 -c 24576` on the server and `--workers 2` on the client. The client
reuses the same Graph CLI and only sends requests to the loopback server.

### Updating a graph after an edit

`NarrativeSeries.refreshChapters(chapters, workers)` reads only the chapters whose
text or evidence changed and returns `{ read, added, changed, removed }`. Apply
`removed` and `changed` by `(subject, relation, object, polarity)`. Spans move when
text before them changes, so an edited chapter can report facts as `changed` for
position alone. In Rust, use `Series::refresh_all`, or `refresh_chapter` for one.

### Storing evidence

Store the source key, its revision, the window's origin and the local spans with every record. If an
importer cuts a paragraph into smaller parts, analyze the complete paragraph, since links can cross
sentences, and translate both endpoints before storing them. When markup is masked before the call,
spans address the masked text, so keep the map back to the source. Install saved evidence only if the
source revision still matches.

For a saved partial read, call `ReadGap::validate_partial(text, &gaps)` first. Its
return value is the end of the assessed prefix in bytes. A budget cut leaves
the suffix unread. Keep boundary gaps with the result even when that prefix
covers the whole text. Validate the document against `&text[..end]` with
`DocumentAnalysis::validate_ranges`. For a complete document, pass the entire
text. Consumers of only names and spoken pieces can use
`DocumentAnalysis::validate_turns` or `NamesDialogueAnalysis::validate_ranges`.
These checks cannot distinguish two revisions with the same byte boundaries.
Compare the exact input, source revision, projection and reader settings before reuse.

To see why a line got its speaker, run `narrative-graph document manuscript.txt --speaker-candidates`.
It prints the document and one trace row per line, matched by `span`: `candidates` holds character ids
with their features, a null id stands for no answer, and `reporting_subject` marks the subject of the
reporting clause.

## Story evidence

`DocumentAnalysis.story` is English-only and empty for other languages. Older saved documents load
with an empty `story`. All spans are ranges in the input: UTF-8 bytes in Rust, UTF-16 code units in
Node. Character ids match `characters`.

| Field | Meaning |
| --- | --- |
| `turns[]` | One dialogue line, matched by `utterance` to `dialogue.lines[].span`. `act` is absent for plain statements and unclear lines. `addressed[].named` says whether the term itself names the person; otherwise `character` is the line's listener. |
| `scenes[]` | A new scene starts at a chapter heading, a line of marks, or a paragraph that opens with a jump in time. `present` lists people who speak, are spoken to, move or act in the scene's narration, with the first words that show it. Absence from the list does not show that somebody is away. |
| `movements[]` | Somebody enters or leaves. |
| `thoughts[]` | Unquoted thought. `cue` is the reporting verb; without one, the narration asks a question in the voice of the scene's viewpoint character. |
| `feelings[]` | A feeling the text names, and toward whom when stated. `spoken` separates what a character says from what the narration says. |
| `knowledge[]` | Somebody learns, knows, is unaware of or hides the fact in `content`. |
| `traits[]` | Age, looks, job, wealth, health or character, from a direct statement. Eye, hair and skin colour stay in `attributes`. |
| `possessions[]` | A listed kind of object that somebody has, gets or loses. Includes every entry of `transfers` as `gives`. |
| `untruths[]` | Only what the text marks as a lie, pretence or joke. |
| `voices[]` | Spoken, read aloud, written or thought content, its reporting span, and the known roles supported by the source. |

Denied, conditional and questioned statements are left out. These readers have no measured
confidence yet, so treat an entry as evidence to check against its span.

### Reading voice, causality and knowledge together

Use `DocumentAnalysis` from the existing document or chapter entry point. Rust and JavaScript
expose the same voice fields and role-resolution variants. On Node, use `text.slice(...span)`.
Older saved documents without voice evidence load with an empty `voices` array.

A `known` resolution lists everyone who fills the role together. `ambiguous` lists alternative
assignments, each of which can itself include several people. `unknown`, `absent`, and
`not_applicable` are explicit outcomes. If the engine leaves out a role, it reached no conclusion
about it. Preserve this distinction in exports and in review interfaces.

- Pair `story.knowledge` and clause spans with `propositions` for attribution and modality. Use `proposition_links` for causal and temporal relations. Resolve `from` and `to`
  against proposition predicate spans before drawing a conclusion.
- Store voice evidence with the same source anchors and the document revision. Chapter-relative spans
  open the right place in an editor.
- An editor can highlight the ranges in `content`, `reporting`, and `roles[].evidence`.
  For a projected speaker or listener, consult the matching dialogue line for any measured confidence.

The dependency-free reader supplies dialogue roles, reported thought, and explicit local writing
and reading frames. Source author and reader can coexist in the schema. The reader currently
leaves out a source author for read-aloud material when the frame only identifies the reader.
Use the existing supplied evidence input for reviewed mention and speaker corrections. Store
consumer interpretations alongside the document revision as annotations.

## Dialogue model

`DialogueModel` (Rust feature `model`, module `narrative_graph::dialogue_model`) is a small network
that reads the scene around each English quotation and names its speaker together with Graph. It
works on top of `analyze_document` instead of beside it: `DialogueModel::read` returns a `Context`
that carries the speakers, and every analysis of that text with that context uses them, so
listeners, pronouns, facts and story follow from the same answers.

### Install

The npm package brings the model along. For the program and for Rust, unpack
[`dialogue-model.tar.gz`](https://github.com/writerslogic/narrative-graph/releases/download/v0.11.0/dialogue-model.tar.gz)
in one of these places. The first that holds a model is used:

1. the folder that the environment variable `NARRATIVE_GRAPH_MODEL` names. The value `off` means no
   model, and a folder without a working one is an error;
2. for Node, `dialogue-model` in the package;
3. `dialogue-model` beside the running program;
4. `dialogue-model` in the user's data folder: `~/.local/share/narrative-graph` (or under
   `$XDG_DATA_HOME`) on Linux, `~/Library/Application Support/narrative-graph` on macOS and
   `%LOCALAPPDATA%\narrative-graph` on Windows.

`DialogueModel::installed` finds it there, loads it once and shares it. `read_document` analyzes a
document with it, or with Graph alone where none is installed or the text is not English.
`analyze_document` and `analyzeDocumentNapi` never use a model.

### Model directory

```
dialogue-model/
  manifest.json
  model.onnx
  tokenizer.json
```

`DialogueModel::load(directory)` reads the three files and checks the model and tokenizer against
the manifest; `DialogueModel::from_bytes(manifest, model, tokenizer)` does the same for bytes the
host already holds. The [trust model](#trust-model) of the speaker model holds here too. The
manifest (`DialogueManifest::from_json`; unknown fields are rejected) has these fields:

| Field | Value |
|---|---|
| `schemaVersion` | `1` |
| `kind` | `"dialogue_model"` |
| `profile` | `"dialogue_model_v1"` |
| `modelSha256` | lowercase hex SHA-256 of `model.onnx` |
| `tokenizerSha256` | lowercase hex SHA-256 of `tokenizer.json` |
| `maxTokens` | the fixed token axis of the graph, 256 to 2048 |
| `stride` | tokens from the start of one window's own text to the next |
| `rosterSlots` | `24`, the most people one window lists |
| `paddingTokenId` | the id of the special token of `tokenizer.json` that fills up a window |
| `inputs` | `ids`, `quote`, `name`, `mention`, `kind`, `linked`, `cue` |
| `weights` | `model`, `graph` and `nobody`: how the network's chances are weighed with Graph's |
| `threshold` | the least joined chance at which a speaker is named |

### What changes in the analysis

- Each quotation the model read has the speaker the two agree on, or none where nobody reaches the
  threshold. `confidence` is the joined chance of a named speaker and is absent without one. A
  speaker below 0.35 is a [guess](#guesses-and-two-possible-speakers).
- Speakers and mentions the host supplies in the `Context` still count: a supplied speaker replaces
  the model's under the same rules as it replaces Graph's own.
- A text in another language than English, and an empty one, get their context back unchanged.
- The returned context belongs to the text and options it was read with. For a `Series`, read each
  chapter and give `update_chapter_in` its own context.

### Cost

The model loads once and is reused; calls take `&self` and may run at the same time. A text is cut
into windows that overlap by half, read in parallel on the threads `Context::with_threads` allows,
by default the available cores up to six. No graphics card is used.

### Rust

```rust
use narrative_graph::{read_document, Context, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string("chapter.txt")?;
    let document = read_document(&text, &Options::default(), Context::default())?;

    for line in &document.dialogue.lines {
        println!("{:?} {:?} {:?}", line.speaker, line.confidence, line.possible_speakers);
    }
    Ok(())
}
```

With a model from a folder of your own, or to give its answers to several functions:

```rust
let model = DialogueModel::load("/path/to/dialogue-model")?;
let context = model.read(&text, &options, Context::default())?;
let document = analyze_document_in(&text, &options, &context)?;
```

### Node and the command line

The npm package holds the model in `dialogue-model/`. `readDocument` uses it on the worker pool
and returns a `Promise`. `DialogueModel.installed()` gives the model itself, or `null` without one,
and `DialogueModel.load` and `DialogueModel.fromBytes` take another. `analyzeDocument` takes the
same arguments as `analyzeDocumentNapi` and blocks the event loop; `analyzeDocumentAsync` runs on
the worker pool.

```js
const { readDocument } = require('narrative-graph');

const document = await readDocument(text);
```

On the command line an installed model is used for English without being asked for. `--graph-only`
leaves it out, and `--dialogue-model` takes one from another folder. It is not used together with
`--ask`, `--reader-evidence`, `--syntax` or `--parse-local`, which work with Graph alone.

```bash
narrative-graph document chapter.txt
narrative-graph document chapter.txt --graph-only
narrative-graph document chapter.txt --dialogue-model /path/to/dialogue-model
```

## Speaker model

`SpeakerModel` (Rust feature `model`, module `narrative_graph::speaker_model`) attributes each
quotation of a text to a character. It sits beside `NarrativeModel` (`narrative_model`): that
model clusters mentions and names a speaker for quotations the caller supplies, while the
speaker model reads the raw text itself with the heuristic reader (`analyze_document`), prepares
its own windows, and returns characters and quotations with byte offsets. The two are separate
exports and load independently.

### Model directory

```
speaker-model/
  manifest.json
  model.onnx
  tokenizer.json
```

`SpeakerModel::load(directory)` reads the three files and checks the model and tokenizer against
the manifest. `SpeakerModel::from_bytes(manifest, model, tokenizer)` does the same for bytes the
host already holds. The manifest (`SpeakerManifest::from_json`; unknown fields are rejected) has
these fields:

| Field | Value |
|---|---|
| `schemaVersion` | `1` |
| `kind` | `"speaker_multihead"` |
| `profile` | `"speaker_multihead_v1"` |
| `modelSha256` | lowercase hex SHA-256 of `model.onnx` |
| `tokenizerSha256` | lowercase hex SHA-256 of `tokenizer.json` |
| `maxTokens` | `2000`, the fixed token axis |
| `rosterSlots` | `24`, the most characters one window carries |
| `paddingTokenId` | `50283` |
| `quantization` | `"none"` or `"weight_only_int8"` |
| `inputs` | the graph's input names, in the profile's order |

`SpeakerManifest` and `SpeakerQuantization` are exported at the crate root. They, like every
speaker result type, are `#[non_exhaustive]`: read their fields, do not construct them.

### Trust model

The manifest digests detect corruption or partial replacement of the model files. They do not
detect a coordinated replacement of all three files by someone who can write the model
directory, because that party can write a matching manifest. Tract parses the ONNX graph, so load
a model only from a directory you control. Loading checks the graph's input and output shapes and
element types against the profile before any run; a graph that does not match is refused as
`incompatible`.

### Output contract

- Offsets: `SpeakerQuote.start` and `end` and `SpeakerCharacter.mentions` are UTF-8 byte offsets
  into the text passed in (Rust: `&text[start..end]`). In Node they are UTF-16 code units, so
  `text.slice(start, end)` is the quotation.
- A quotation spans from its first quoted span to the end of its last; a speech tag between
  two spans is inside it.
- Characters: `analysis.characters` is ordered by `id`, and `SpeakerQuote.speaker` is an index
  into it. Ids start from the character ids of `analyze_document` run with default options on
  the same text, and the model path trims leading function words and trailing punctuation from
  ids that the reader built from a sentence start. Do not rely on id equality with a separate
  `analyze_document` call; join on `mentions` byte ranges or on `name` and `aliases`.
  A character the windows listed but the reader kept no profile for has a name taken from its id
  and no mentions.
- `probability` is the softmax probability of the chosen character, rounded to four places. It
  is `0.0` when the quotation was not scored; that means no decision.
- Quotations not scored: every quotation the reader found is listed in `quotes`. One that no
  window carried (too long for a window body, or past a window's 2,000-token limit), or whose
  window had no roster, has `speaker: None`, `probability: 0.0` and `window: None`. Check
  `speaker` before indexing `characters`.
- Windows: `analysis.windows` counts the windows prepared. A scored quotation's `window` is
  the index of the single window that carried it.

### Window plan API

`analyze` is three steps. `plan(text)` reads the text and prepares owned windows;
`run_window(&plan, index)` scores one window and takes `&self`, so windows can run on several
threads; `plan.decode(&results)` turns the results, given in any order, into the
`SpeakerAnalysis`. Each `SpeakerWindow.key` is a SHA-256 of the window's encoded inputs and the
model identity: windows with equal keys score the same, so cache a `WindowResult` by key and
reuse it for another window or text with `WindowResult::at_window(index)`. A window with nothing
to score has a key of the model identity alone and an empty result, which `decode` still
expects. `decode` rejects a missing, duplicate or foreign result.

### Text limit

`narrative_graph::error::TEXT_LIMIT` is 1 MiB (1,048,576 bytes). The heuristic entry points
(`analyze`, `analyze_document` and their variants) and the model entry points reject longer text
with a text-limit error; `SpeakerModel::plan` and `analyze` fail with `speaker_text_limit`, and
an empty text fails with `speaker_text_empty`. Split a longer text into chapters first.

### Rust

`examples/speaker_model.rs`, built with
`cargo build --example speaker_model --features model`:

```rust
use narrative_graph::SpeakerModel;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let model = SpeakerModel::load(std::env::var("SPEAKER_MODEL_DIR")?)?;
    let text = "\"Come in,\" said Mara. \"The lamp is lit.\"";

    let plan = model.plan(text)?;
    let mut results = Vec::new();
    for index in 0..plan.windows().len() {
        results.push(model.run_window(&plan, index)?);
    }
    let analysis = plan.decode(&results)?; // or model.analyze(text)?

    for quote in &analysis.quotes {
        match quote.speaker {
            Some(index) => println!(
                "{} {:.4} {:?}",
                analysis.characters[index].name,
                quote.probability,
                &text[quote.start..quote.end]
            ),
            None => println!("not scored {:?}", &text[quote.start..quote.end]),
        }
    }
    Ok(())
}
```

### Node

The npm binaries include the model runtime (feature `model`). No speaker model export is
published yet: pass your own export directory to `SpeakerModel.load`, or its three files to
`SpeakerModel.fromBytes`. `npm run build:lean` builds an addon without the runtime, in which both
throw. The Node API runs the whole analysis (`analyzeSpeakers`); the window plan API is Rust only.
`analyzeSpeakers` is synchronous and blocks the event loop for the model run. Failures throw an
`Error` whose message is the stable failure code.

```js
const { SpeakerModel } = require('narrative-graph');

const model = SpeakerModel.load(process.env.SPEAKER_MODEL_DIR);
const text = '"Come in," said Mara. "The lamp is lit."';

const analysis = model.analyzeSpeakers(text);
for (const quote of analysis.quotes) {
  const who = quote.speaker === null ? 'not scored' : analysis.characters[quote.speaker].name;
  console.log(who, quote.probability, text.slice(quote.start, quote.end));
}
```

## Narrative model

`NarrativeModel` (Rust feature `model`) runs [`Writerslogic/narrative-multitask`](https://huggingface.co/Writerslogic/narrative-multitask),
revision `v2`. It finds named and described people, links pronouns and aliases into characters, and
names a speaker for each quotation the caller supplies. `NarrativeModel::load` checks the export
against the SHA-256 digests in its `manifest.json`, and `NarrativeModel::analyze(text, quotes)`
returns the characters with a confidence for every link.

```bash
cargo run --release --features model --example narrative_model -- /path/to/export chapter.txt
```

## CLI

```bash
cargo install narrative-graph --features cli,model
narrative-graph extract chapter.txt --min-confidence 0.6 --format json
narrative-graph extract chapter.txt --selection high-precision
narrative-graph extract chapter.txt --format graphml > graph.graphml
narrative-graph document chapter.txt
narrative-graph document chapter.txt --ask http://127.0.0.1:8080
```

`extract` reads a file, or `-` for stdin, and writes relations as `text` (the default), `json`,
`dot` or `graphml`. In the two graph formats each edge carries its relation, is weighted by the
number of supporting spans, and is marked when the fact is denied.

`document` writes the full analysis as JSON. With `--ask` it writes the first result at once, puts
the uncertain speakers to the model server at that address, and writes the refined result as a second
line. Any server with an OpenAI-style chat endpoint works, such as `llama-server`; without one you
get the first result twice and a warning.

The command line takes no aliases, so in Chinese text it finds only names written with a title
(王夫人); bare given names such as 黛玉 need `aliases` through the library.

`extract --model /path/to/checkpoint` adds a relation model of your own to the English rules.
[Training and evaluation](../tests/corpus/README.md#local-student)

## Storing the facts

A candidate is a plain `(subject, relation, object)` fact, so any store will do. With the SQLite that
comes with Node 22:

```js
const { DatabaseSync } = require('node:sqlite')
const { extractCandidateTriplesNapi } = require('narrative-graph')

const db = new DatabaseSync('facts.db')
db.exec('CREATE TABLE IF NOT EXISTS fact (subject, relation, object, confidence, rule, start, end)')
const insert = db.prepare('INSERT INTO fact VALUES (?, ?, ?, ?, ?, ?, ?)')
for (const c of extractCandidateTriplesNapi(chapterText, { minConfidence: 0.7 })) {
  insert.run(c.subject, c.relation, c.object, c.confidence, c.rule, ...c.span)
}
```

Keep the span and the rule with each fact, so that a reader can check it and a later correction can
find it.
