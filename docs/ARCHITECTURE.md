# Architecture

The default extractor runs its rules in-process, sentence by sentence,
inside `extract_candidate_triples` (`src/heuristic.rs`). The opt-in
`StudentModel` runs a local encoder alongside the rules. It builds pairs
from the names in each window and scores them with an ONNX checkpoint.

## Dependencies

The default build has **no dependencies at all** — `cargo tree` on default
features prints the crate and nothing else, and CI fails if that stops being
true. The extraction core compiles against the standard library alone:
pattern matching against a small closed vocabulary is hand-rolled byte and
token scanning, not a regex engine, so there is no DFA-compile cost and no
backtracking risk in the hot path.

Each dependency belongs to an opt-in feature.

| Feature | Pulls in | For |
|---|---|---|
| *(default)* | — | The heuristic pipeline |
| `serde` | `serde` | `Serialize`/`Deserialize` on the public types |
| `json` | `serde`, `serde_json` | JSON output |
| `bindings` | `serde`, `ts-rs` | TypeScript declarations generated from the Rust types |
| `node-api` | `napi`, `napi-derive`, `napi-build` (+ `bindings`, `json`) | The Node addon |
| `cli` | `clap`, `anyhow` (+ `json`) | The `narrative-graph` binary |
| `model` | Tract, SentencePiece, tokenizers, sha2 (+ `json`) | Local DeBERTa inference, the narrative coreference model (`src/narrative_model/`) and the speaker model (`src/speaker_model/`) |

A Rust caller consuming `Vec<TripleCandidate>` directly never compiles any
of them.

## Pipeline

```
text
  |
  v
split_sentences            (src/heuristic/segment.rs)
  |  honorifics, initials, ellipses, quoted dialogue
  v
character profiles          (src/heuristic/entities/coreference.rs)
  |  named mentions, narrator vote, alias and family evidence
  v
for each sentence:
  resolve mentions
    |  links to character IDs with the original byte spans
    v
  extract relations and events
    |  pattern match using the resolved mentions
    v
  score_confidence          (src/heuristic/relations/cooccurrence.rs)
    |  rule strength scaled by subject-object character distance
    v
  TripleCandidate { subject, relation, object, confidence, span, rule }
  |
  v
one of two collapses      (src/heuristic.rs, src/heuristic/relations/aggregate.rs)
  |  dedup_candidates: highest confidence per (subject, relation, object)
  |  aggregate:        every span per (subject, relation, object, polarity)
  v
Vec<TripleCandidate>  /  Vec<AggregateTriple>  ->  find_conflicts

analyze_document also exposes profiles, linked mentions, specialized facts,
and source-grounded propositions.
```

## Proposition extraction

The English document path shares the sentence boundaries, quote ranges,
mention register and recent coreference context with relation extraction.
The clause reader reuses a bounded token buffer, locates predicates from
finite morphology, auxiliaries and construction, and uses a compact
semantic vocabulary to refine only supported predicate classes. Unseen
predicates can still produce action or state candidates. Exact source
ranges anchor argument phrases and links.

Clause boundaries, predicate heads, inherited arguments, and stance are
resolved together. The reader checks both sides of explicit connectives
before emitting a link, can discard tentative parses, and caps sentence
token count and subordinate depth. An overt causal continuation can consult
one unambiguous prior assertion across a paragraph boundary. Final identity
joining updates resolved arguments, and the dialogue pass grounds first-
and second-person arguments from the finalized speaker and listener.

The optional dependency decoder validates an independently predicted forest
against the source and indexes its grammatical attachments. Joint decoding
shares participants across controlled and coordinated clauses, propagates
assertion scope, and reconciles native evidence by the predicate anchor.
Raw dialogue, the mention register and legacy evidence still come from the
established reader. Predicted dependency attachments can ground an
unattributed quotation in the proposition view.

After attribution, the reader attaches source cues for habitual action, past
perfect, retrospective or prospective timing, and unresolved perspective to
`Proposition.qualifiers`. Each `Dialogue.responses` entry anchors an explicit
answer, rejection, or correction to the earlier predicate and the responding
turn, preserving the physical spans of any supplied argument or replacement
predicate for passage-local evidence.

The optional ONNX student separately scores relationship pairs.

## Language pack (`src/heuristic/pack.rs`)

Every closed vocabulary the pipeline reads — sentence openers, name particles,
honorifics, pronouns, abbreviations, the relational-noun lexicon, copulas,
appositive modifiers, suspending words, negators, the single-filler relations,
and the verb rules — lives in one
`LanguagePack`, and `ENGLISH` is the only value of it today. Each stage takes
the pack as a parameter rather than reaching for a `const` of its own, so what
a second language must supply is exactly that struct and nothing else.

A pack is vocabulary, not strategy. Three assumptions stay in the code that
reads one and cannot be moved into it: capitalization is the entity signal, a
possessive is a clitic on the possessor read left to right, and a sentence-final
`.`/`!`/`?` terminates while a lowercase continuation does not. A second pack is
therefore enough only for a language sharing all three; deciding otherwise is
what the second pack is for. Selecting a pack is not yet caller-facing, since
there is nothing to select.

## The mention register (`src/heuristic/entities/register.rs`)

Cross-sentence resolution needs facts a single sentence cannot supply: whether
a capitalized word is a name at all, whether the name is a person, and whether
that person is male or female. A pre-pass over the whole text records what the
document itself says, and nothing else:

- **Established.** Seen capitalized where no sentence boundary forced the
  capital, or seen carrying a title. This is what keeps `Behind`, `Penned` and
  `Imagine` from being referents — the sentence-opener list is closed and
  cannot hold every word that opens an English sentence.
- **Gender and personhood**, from titles: `Mr`/`Sir`/`Lord` against
  `Mrs`/`Miss`/`Ms`/`Lady`/`Dame`. `Dr` and `Captain` are titles and settle
  nothing.
- **Thinghood**, from a determiner in front of the name ("the Archive"), from a
  name of a time, and from a name the document only ever uses after a locative
  preposition and nowhere else.
- **What a subject pronoun says about the one name in front of it.** Most names
  in prose are bare most of the time, and "Elena said she would go" states
  Elena's gender as plainly as "Mrs." would. Only subject pronouns, only where
  exactly one name precedes them, and never where that name sits in a locative
  phrase — an object pronoun after a name usually names someone else, and "In
  London she saw them" opens on an adjunct rather than a subject.

Evidence is **counted, not latched**: a reading wins only by outweighing its
opposite two to one, and a title outweighs three bootstrapped sightings. One
sentence reading "Newland Archer looked at her" therefore cannot record him as
female for the whole document. A tie settles nothing, and an unsettled name is
one no pronoun may take — so ambiguity costs recall and never accuracy.

Cross-sentence pronouns use positive evidence from the register. A plural
pronoun is left unresolved because each mention carries a single character ID.

## Sentence segmentation (`src/heuristic/segment.rs`)

Segmentation runs before anything else, and it is the one part of this
codebase where a naive implementation directly undercuts what the crate is
for: splitting on every `.`/`!`/`?` misparses honorifics, initials, and
quoted dialogue — exactly the constructs narrative prose is made of.

`split_sentences` returns each sentence as a **borrowed slice** of the input
plus its byte offset, so segmentation allocates nothing per sentence and
candidate spans map straight back to the source text.

A terminator ends a sentence only when all of the following hold:

1. It is followed by whitespace or end-of-text. (`3.5`, `config.json`, and
   `narrative-graph.node` are therefore never split.)
2. A run of terminators (`?!`, `...`) is consumed as a single unit, so an
   ellipsis never splits at its first dot.
3. Trailing closing quotes and brackets are absorbed into the sentence, so
   `"Get out!" Elena ran.` breaks *after* the quote, not inside it.
4. The next word does not begin lowercase — this is what keeps dialogue
   attribution attached: `"Who are you?" she asked.` stays one sentence.
5. A lone period is not preceded by a known abbreviation (`Dr.`, `Mrs.`,
   `Lt.`, `etc.`, `Ave.`, …) or by a single capital letter, which covers
   initials: `J. R. R. Tolkien`, `U.S.`, `T. S. Eliot`.

An initial or abbreviation ends a sentence when the next word cannot continue
it: "So do I. He left" and "etc. Elena left", but "I. M. Pei" and "Mr. Vale".

A blank line also ends a sentence, with or without punctuation, unless the
next word is lowercase or the text before it has no terminator and a quotation
follows. A title line alone between blank lines ("CHAPTER ONE", "Part Two")
becomes its own sentence and contributes no names.

Each of those rules has a test in `segment.rs`. Two known limitations, both
inherent to abbreviation handling rather than fixable by another rule:

- **Abbreviation-final sentences don't split.** "…on St. Marks Ave. Elena
  visits them." stays one sentence, because `Ave.` is indistinguishable from
  a mid-sentence abbreviation without parsing further.
- **A missing space after a period doesn't split** ("period.Another"), by
  design — rule 1 protects filenames, decimals, and URLs instead.

## Entity detection (`src/heuristic/entities.rs`)

**Capitalized-token runs.** `extract_capitalized_entities` scans the
   sentence char by char, treats whitespace and `,.!?;:—'’"` as separators
   (both apostrophes, since narrative prose is typeset with the curly one),
   and joins consecutive capitalized words into one entity ("Marco",
   "the Archive" is *not* joined since "the" is lowercase, but "New York"
   would be). A lowercase word on the closed `name_particles` list ("de",
   "van", "von", …) continues a run that is already open, so "Lady Catherine
   de Bourgh" is one mention; it is held until a capitalized word follows, so
   a particle before a lowercase word or a comma is not folded in and never
   extends the mention's end offset. English "of" is deliberately not a
   particle: it would swallow "the Duchess of Devonshire" and it is the link
   text the "of" genitive rule matches. A place or organization noun is the
   exception: "House of Ash" and "Saint Jude's Hospital" are one mention each.
   A blank line ends a run, and so does a capitalized pronoun or function word,
   which only shouted or title-case text puts beside a name.

Capitals alone cannot settle some mentions, so `names.rs` revisits them with the
whole document's word counts. "Poor" leaves "Poor Harriet" when the text writes
"Harriet" alone and "poor" mostly in lowercase, and shouted words stay only if
the text also writes them as a name. "Will Ladislaw" keeps "Will" because the
text uses it as a name elsewhere.

Every mention is normalized (`normalize_entity`: lowercased, spaces replaced
with underscores) and, if the caller supplied an `aliases` map, remapped to
its canonical form. Normalization also drops the titles leading the run
(`honorifics`, plus `right`/`most`/`very` in front of another title), because
a title is capitalized and correctly part of the surface form but not part of
the identity: without this, "the Right Honourable Lady Catherine de Bourgh"
cannot unify with any shorter mention of her. The last title is kept when only
one name word would remain, since that title is what separates "Miss Darcy"
from "Mr. Darcy". `EntityCandidate.text` keeps the full styled surface form,
and that is the form an uppercase-bearing `aliases` key is matched against. A
wholly lowercase key is a lexicon entry instead (`lexicon_mentions`): the phrase
is searched for in the sentence as a literal, word-bounded, case-insensitive
match and becomes a mention of the mapped canonical name at those offsets.
Longer keys are tried first, and a match overlapping a mention
already produced is dropped, so a key can add a mention but never replace one.

## Character profiles and mention resolution

`coreference.rs` first inventories named mentions and scores compatible short
forms. An inferred alias needs a unique full or titled name. Distinct forms
appearing together are kept apart. A titled surname needs agreeing gender
evidence and a unique full form. Caller aliases supply canonical IDs directly.
The narrator can come from a caller-supplied ID, an explicit self-introduction,
or the dialogue vote.

Once the whole document is read, `variants.rs` joins characters that are one
person under several names. A family name goes to its only plausible bearer. A
relative disputes it with every use of their given name, so "Margaret" on every
page disputes "Miss Selby" even if "Margaret Selby" is written once. Names
that stand side by side in a sentence stay apart. A narrator whom the narration
never names takes the name others use when they address them.

The profile learns descriptions from appositions and direct identifications.
It uses asserted named family statements and direct inverse
links for possessive and genitive descriptions such as "her sister" and
"the sister of Nora's sister". Every step needs one referent. Identity learned
later in the document can resolve an earlier mention.

Outside speech, pronouns prefer agreeing names in the current sentence and
then in the previous three sentences. At a paragraph boundary, only the
immediately preceding sentence stays in scope. The resolver checks the
document's gender cues and declines equally plausible referents. A resolved
mention carries the canonical ID and its own offsets through all relation
rules and event extraction. The standalone sentence helper `extract_entities`
uses the nearest in-sentence mention.

## Relation extraction (`src/heuristic/relations.rs`)

`extract_relations` only considers forward pairs — entity `i` before entity
`j` in text order — to avoid emitting both directions of the same pair.
For each pair, `find_relation_pattern` looks at the substring between the
end of the subject mention and the start of the object mention (capped at 30
characters; pairs farther apart than that are skipped) and checks for a
fixed set of surface patterns:

| Pattern | Example | Relation | Rule name |
|---|---|---|---|
| `<Subj> is <Obj>'s <noun>` | "Elena is Marco's sister." | `<noun>_of` | `possessive-<noun>-pattern` |
| `<Subj>, <Obj>'s <noun>` | "Elena, Marco's sister, arrived." | `<noun>_of` | `possessive-<noun>-pattern` |
| `<Subj>'s <noun> is <Obj>` | "Mingott's father was Bob Spicer." | `<noun>_of` | `possessive-<noun>-pattern` |
| `<Subj>, the <noun> of <Obj>` | "Charlotte, the wife of Mr. Collins." | `<noun>_of` | `of-genitive-<noun>-pattern` |
| `<Subj> ... mentor...` | "Marco mentors Dev." | `mentors` | `verb-mentor-pattern` |
| `<Subj> ... work... at...` | "Dev works at the Archive." | `works_at` | `verb-works-at-pattern` |
| `<Subj> ... , who ... work... at...` | "Marco mentors Dev, who works at the Archive." | `works_at` | `relative-works-at-pattern` |
| `<Subj> ... , who ... mentor...` | | `mentors` | `relative-mentor-pattern` |

The possessive row is driven by `possessive_nouns` in
`src/heuristic/pack.rs`, a lexicon of relational nouns each yielding
`<noun>_of` under its own rule name. It carries two confidence tiers: kinship
and role nouns ("sister", "employer", "apprentice") state the relation
outright, while social-stance nouns ("friend", "enemy", "rival") use the same
grammar for a weaker claim — stance is routinely negated, hypothetical, or
narrated from a character's mistaken view — and score lower. Nouns are matched
whole-word, so "grandmother" is never read as "mother".

Every one of those four rows requires the text between the two mentions to be
the whole link and nothing else: a bare singular copula (`is`, `was`), or an
appositive comma followed only by pre-nominal modifiers from the closed
`APPOSITIVE_MODIFIERS` list. Without that, "Elena visited Marco's sister" reads
as `sister_of(elena, marco)` — a third person's relation claimed for the
subject, at the highest confidence in the system. Admitting a verb or a
relative pronoun after the comma would do the same to "Elena, who visited
Marco's sister"; admitting a conjunction would read "Dev, and Marco's sister"
as one person rather than two. The relational noun must also head the possessed
phrase, which is what rejects "Marco's master key" and "Marco's friend's
sister", and the object must not open a possessive of its own, which is what
rejects "Elena's mother was Marco's sister".

The plural copulas are absent for a separate reason: "Dev and Elena are
Marco's cousins" has two subjects where the pair loop sees one, so the relation
would be claimed for whichever mention the loop reached.

The three non-copula rows exist because the copula row alone reads almost
nothing. `docs/EVALUATION.md` measures this: across three novels the
`<Subj> is <Obj>'s <noun>` form occurs zero times, while the "of" genitive
occurs nineteen. Adding these forms took recall over that corpus from one
candidate to six.

Across every row, text between the mentions that denies or suspends the
relation is read as a stance on it rather than ignored. An open condition
(`if`, `unless`, `whether`), a hedging modal (`could`, `would`, `might`, `may`,
`should`), a `to`-infinitive suspended by a governing verb ("refused to
mentor"), or a sentence ending in `?` **suspends** the relation: the text
settles nothing and no candidate is emitted. A negator (`not`, `never`, `no`,
or an `n't` clitic) **denies** it, which is the opposite claim rather than a
weaker one, and is emitted as such by `extract_aggregates` and dropped by
`extract_candidate_triples`, whose type has nowhere to say so. `will` is absent
from both sets: a future tense asserts.

A suspender outranks a negator, and a denial is read from a wider window than
an assertion — the suspender in "If Elena is not Marco's sister" sits before
the subject, outside the text between the mentions. An assertion keeps the
narrow window deliberately: widening it would drop claims the extractor has
always made.

This is a fixed pattern list, not a parser — relations outside this table are
not extracted, regardless of how clearly a human reader would infer them.
`normalize_relation` then checks the caller-supplied `ontology` map and
remaps the relation if a canonical name was requested; otherwise the
pattern's default relation name passes through unchanged.

## Phrase rules, kin prefixes and the document context

Beyond the possessive, genitive and verb rules above, `relations.rs` reads four
more shapes. All four run after the older rules, so an existing claim keeps its
label and rule name.

- **Phrase rules** (`pack/phrases.rs`). The text between two mentions, once
  fillers ("had", "never", "finally") and trailing determiners are peeled
  off, must *equal* one listed phrase: `married`, `lives in`, `works for`,
  `joined`, `owns`. Equal, not contains, so "met her friend Marco" is not
  `meets`. Each rule constrains both mentions with a `Slot` (a person, a
  place, a venue). `kinds.rs` classifies a mention from its own words (a title,
  a gazetteer name, a head word such as "Diner" or "Club", a determiner in
  front of it) and from the document register, and only ever rules a mention
  out: an unclassified name is accepted where a person is wanted and refused
  where a venue is.
- **Kin prefix.** "Bram's daughter Odile" and "his sister Elena": the possessor
  comes first and the relation reads `daughter_of(odile, bram)`. A possessive
  pronoun is trusted only when it has one possible antecedent in the sentence
  and agrees in gender with what the register knows.
- **Pronoun possessor.** "Cass, my sister": the possessor is a pronoun after
  the subject.
- **Plural pair.** "Nora and Marco are siblings" and its negation.

New rules also decline a clause opened by "if", "whether" or a modal, read no
pair across a quotation mark (`quotes.rs`), and decline a pronoun that has a
rival referent in its sentence. Inside speech a pronoun is never resolved, and
outside it a pronoun never takes an antecedent from inside speech, so
`"Thanks, Cass," she says` does not make Cass the speaker.

`Context` (`context.rs`) is the optional, additive way to give extraction more
than one paragraph. `Context::learn` feeds the register every paragraph before
any is extracted, so a name's gender and type are settled by the whole book;
`Context::with_narrator` names the first person so "I" and "my" outside speech
resolve to a referent. `extract_aggregates_in`, `extract_candidate_triples_in`
and `find_conflicts_in` take it; the original entry points are unchanged and
use an empty context.

## Confidence scoring (`src/heuristic/relations/cooccurrence.rs`)

`score_confidence(rule, gap)` starts from a base score keyed on which pattern
matched (possessive patterns score highest, then direct verb patterns, then
relative-clause patterns, with a `0.6` floor for anything else), then applies
a proximity penalty scaled by `gap` — the character distance between the
subject and object — up to a 15% reduction as the gap approaches the 30-char
cap enforced in `find_relation_pattern`. A closer pair is weaker evidence of
coincidence than a distant one, so it keeps more of the base score.

The document timeline also reports estimates fitted on adjudicated predictions
from public LitBank books. Rule families pool observations and use four
prior observations centered on the heuristic score. Families with fewer
than five reviewed fit predictions have no estimate. [Evaluation](./EVALUATION.md)

## Positions, events and chapters

Occurrences are ordered by their original spans. The timeline retains the
rule's relationship state before ontology mapping and carries explicit
state endings through the conflict check. Events use the same resolved
mentions and quote boundaries and keep a separate record for each occurrence.

Dialogue lines start from quote ranges. The English reader joins a quote
across sentence breaks or an interleaved tag and uses the conversation
solver for missing attribution. The Chinese reader uses its own quote map
and named tags. Both keep partially attributed lines in source order.

Knowledge statements keep actor, recipient, named topic when available, and
the byte span of the proposition or topic phrase. A reported topic produces a
knowledge relation using the same alias, ontology, rejection and confidence
machinery as other triples.

`Series` indexes cached chapter analyses by book and chapter. `refresh_chapter`
and `refresh_all` hash each chapter's text and context, read only the chapters
whose hash changed, on as many threads as the caller allows, and return the facts
added, changed and removed. The unit is a chapter or scene because pronouns and
speakers depend on neighbouring paragraphs. A new revision
replaces the affected chapter's entries in the fact index. Use caller aliases
for stable series identities across surface names. The index stores the
extracted evidence and keeps spans relative to each chapter.

## Span and provenance

Each `RelationCandidate` (`src/heuristic/relations.rs`) carries the byte span
`[subj.start, obj.end]` taken directly from the entity candidates that
produced it, and the `rule` name of the pattern that matched. `mod.rs`
offsets that span by the sentence's start position in the original text to
produce the final `TripleCandidate.span`. No candidate is emitted without a
`rule`; there is no generic co-occurrence fallback path in this pipeline —
every candidate came from one of the named patterns above.

`FactOccurrence.evidence` adds the sentence, the cue words and each participant's
words with their kind (name, pronoun or description).

## Claims and selection (`src/heuristic/claims.rs`)

A relation's clause decides how the text puts it forward. The proposition reader
runs again over each sentence that states a relation, and the governing clause
sets `factuality`, `modality` and `speaker`: "Nora said Elena loved Victor" is
Nora's report, and "Nora dreamed Elena loved Victor" is embedded and does not
hold. A fact inside a quotation belongs to the line's speaker.

`Options.selection` decides which of these reach candidates, aggregates and
conflicts. `Standard` takes claims that hold, whoever makes them.
`HighPrecision` takes only what the narration states outright, and drops
relations inferred from turn-taking. `Discovery` takes everything. The document
timeline keeps every claim except under `HighPrecision`. None of them changes a
score: calibration has too few reviewed verdicts to support a numeric preset.

Participants of a symmetric relation (`pack::is_symmetric`) are listed
alphabetically, so "Nora is Elena's friend" and its converse are one edge, and a
denial in either direction conflicts with it. Identity merges rename the
participants of every fact before aggregation.

## Caller evidence and cancellation (`src/heuristic/context.rs`)

`Context` can carry mentions and speakers resolved elsewhere. A supplied mention
is used only where no mention of the reader's overlaps it. A supplied speaker is
weighed against the reader's own choice for the line: agreement makes the line
surer, a surer one replaces a guess, and a speech tag always stands. The name must
match one person the reader or the options already know. The supplied confidence
is reported beside the fact and never enters its score, and such a fact has no
calibrated estimate.

A cancellation flag in `Context` is checked before every sentence and between
document passes.

## The two collapses

Everything above produces one candidate per sentence window. Two entry points
collapse that list, and they differ only in what they do with a repeat.

`extract_candidate_triples` calls `dedup_candidates`, which groups by
`(subject, relation, object)` and keeps the highest-confidence candidate per
key, so a fact restated with different phrasing surfaces once — and the spans
of every other statement of it are discarded.

`extract_aggregates` keeps them: one `AggregateTriple` per
`(subject, relation, object, polarity)` carrying every span and every rule that
produced one. Its confidence is the best of them and repetition does not raise
it, because in fiction a restatement is not independent evidence; `spans.len()`
is what reports corroboration. Aggregates are ordered by first span rather than
by triple, which is what lets two facts about one pair be read in the order the
story states them.

`find_conflicts` reads those aggregates for claims that cannot both be true: a
fact asserted and denied, or a relation whose object takes one subject
(`mother_of`, `father_of`) asserted of two. A relation that simply changes over
a story is not a conflict — `enemy_of` early and `ally_of` late is a character
arc, and reporting it would bury real continuity errors under every arc in the
book.

## Speaker model (`src/speaker_model/`, `src/joint/`)

Behind the `model` feature. `speaker_model` is the public module; `joint` is private to the crate.

**`joint`** prepares the inputs the multi-head model was trained on from the reader's own output:

- Reader layout (`layout.rs`, `scene.rs`): the reader's dialogue lines, mentions and cast are
  arranged into passage lines, with quotations the reader left out recovered, quoted spans
  hulled into one quotation, and ids cleaned of leading function words (`names.rs`).
- Windows: the passage is cut into 2,000-token windows, each with a roster of at most 24
  characters. Window bodies follow each other without overlap, so each quotation is scored in
  one window.
- Canonical roster (`canonical.rs`, `prior.rs`, `merge.rs`): mentions are merged into one
  identity per character and given one canonical name, the same in every window.
- Runtime (`runtime.rs`): Tract loads the ONNX graph, checks input and output ranks and
  element types, and keeps only the `speaker` output, so the other heads are pruned and never
  computed. It returns logits over the roster slots; a pick keeps the highest-probability
  decision when more than one window carries a quotation.

**`speaker_model`** is the public surface: `SpeakerManifest` (digest and profile checks),
`SpeakerModel` (`load`, `from_bytes`, `analyze`, `plan`, `run_window`), `SpeakerPlan`
(`decode`), `SpeakerWindow` (the cache key) and the result types. Nothing it returns refers to
the reader's internal analysis, whose ids and spans window preparation rewrites; results carry
byte offsets into the input text.

`SpeakerModel::plan` feeds the speaker path from `analyze_document` with default options:
`characters` become roster candidates and the `SpeakerCharacter` list, `dialogue` supplies the
quotations, and `mentions` supply both the roster evidence and the byte ranges returned in
`SpeakerCharacter.mentions`. The Node binding wraps `analyze` only and converts byte offsets to
UTF-16 code units.

## NAPI bindings (`src/napi_bindings.rs`)

Each exported function converts `NapiOptions` into the Rust `Options` type, calls
its Rust counterpart, and maps the result to plain objects. `confidence` widens
from `f32` to `f64`, and every span is converted from UTF-8 bytes to UTF-16 code
units. Supplied evidence is converted the other way, and a span that splits a
character throws. Cached series chapters keep only the offsets their evidence
uses.

## Names and spoken ranges

The `NamesAndSpeech` scope keeps name revision and quotation reconstruction.
It skips the second speaker model, listener inference and speech pronoun
linking. The resolver still appends embedded quotes. Script cues and the
sentence-opener filter run before the reader projects name mentions and
the spoken parts of each line. Consumers that need attributed dialogue
must request `NamesAndDialogue` or the full document.

`WordBoundaries` validates source offsets once. The name reader, pronoun
scanner, description scanner, word counts and built-in English tagger can
skip the interiors of supplied ASCII letter runs. The reader checks joins
and punctuation itself, including when a caller supplies only part of a word.

## Part-of-speech tagging (`src/pos.rs`, `pos` feature)

`pos::tag(text, language) -> Result<PosTagging>` returns `PosTagging::Tagged { quality, spans }`
with one `PosSpan { start, end, upos, feats }` per token (UTF-8 byte offsets on character boundaries,
spans in order, together covering every non-whitespace character), or `PosTagging::Unsupported`.
`pos::support(language)` answers without tagging. Text over `TEXT_LIMIT` bytes is
`TextTooLong` in every language. The tagger is not used by the extractor.

The English tagger tokenizes into a single buffer, counts capitalization
across the document and tags each sentence separately. Lowercase ASCII
spellings borrow the input. `pos::tag_without_features` keeps the same
token spans and UPOS labels while skipping feature calculation.

Languages: English only, `PosQuality::Approximate`. `language` is a BCP 47 tag or a name
`Language::from_tag` reads; anything else, and Spanish, Portuguese, Italian, German, French and
Chinese, is `Unsupported` rather than read with English rules. No reviewed, license-compatible
data source exists in the repository for a built-in tagger in those languages: the UD treebanks
they have are CC BY-SA or LGPL-LR (not embeddable under the commercial license) or, for the CC BY
ones, ship as separate model files (`ud` feature, `UdModel`), not in
the crate.

Model-backed tags (`pos` and `ud` features): `pos::tag_with_model(text, &UdModel) -> Result<PosTagging>`
tags in the model's language with the model's tokenizer, tagger and parser, `PosQuality::Approximate`.
A multiword token (`du` = `de` + `le`, `dele` = `de` + `ele`, `dámelo`) is one span carrying the tag
and features of its syntactic head: the first of its words whose governor lies outside the token
(`du` ADP, `dele` PRON, `dámelo` VERB). Measured 2026-12-18 (`tests/pos.rs`, ignored test
`model_tags_on_held_out_treebanks`) with the published v2 models (`hf/SHA256SUMS` verified) on UD
r2.19 test sets the models were not trained on, each sentence's raw text tagged, a token right only
when its span and tag both match the gold token (head word for multiword tokens); UPOS F1:

| Model | Test set | UPOS F1 | Gold tokens |
| --- | --- | --- | --- |
| de | GSD | 93.0 | 16,225 |
| es | AnCora | 97.7 | 52,454 |
| es | GSD | 95.3 | 11,735 |
| fr | GSD | 96.3 | 9,738 |
| fr | Sequoia | 96.9 | 9,734 |
| it | MarkIT | 93.7 | 9,654 |
| it | Valico (no training data) | 92.8 | 6,508 |
| pt | Bosque | 94.8 | 25,589 |
| pt | Porttinari | 96.4 | 31,451 |

Sentence boundaries are the treebank's; tokenization errors count against the score, chiefly why
these sit 0.2 to 1.8 points under the gold-tokenization UPOS in `docs/LANGUAGES.md`. Chinese has no
model: `UD_Chinese-GSDSimp` (CC BY-SA 4.0) is available but no model is trained, and unspaced text
through the learned tokenizer is untested.

English pipeline (`src/pos/english.rs`): sentences from `segment::split_sentences` with the English
pack; tokens split as UD English splits them (`do|n't`, `ca|n't`, `wo|n't`, `can|not`, `gon|na`,
`it|'s`, `Anna|'s`, `I|'m`, `let|'s`); abbreviations from the English pack, initials and
initialisms (`U.S.`) keep their period; hyphenated words, `6:45`, `3.5` and `1,000` are one
token; combining marks, joiners, variation selectors and emoji sequences stay with the character
before them. Each word gets candidate tags from the lexicon (`src/pos/english.lex`, about 2,200
words written for this crate), from the stem of a regular inflection (`-s`, `-ed`, `-ing`, `-er`,
`-est`, `-ly`), or from its ending; capitalized words away from a sentence start are names unless
the lexicon marks them (nationalities), and a capitalized opener the lexicon lacks is a name
unless the document writes it in lowercase elsewhere or its ending is a common-noun ending. Two
left-to-right passes of context rules then choose among the candidates; no rule reads past the
sentence.

Tag conventions (the fixtures follow them): possessive determiners (`my`, `her`) are PRON;
demonstratives are DET before a noun and PRON alone; relative `that` is PRON and complementizer
`that` SCONJ; infinitive `to` is PART; `be` is AUX except existential `there is` (VERB); `have` and
`do` are AUX only as auxiliaries; modals AUX; `not`, `n't` and possessive `'s` PART; gerunds and
participles VERB, but ADJ directly before a noun or as a lexical adjective (`tired`); phrasal-verb
particles such as `up`, `down`, `off` ADP; `when`, `where`, `why`, `how` ADV; quantifiers `all`,
`each`, `both`, `some`, `no` DET and `many`, `much`, `few`, `more` ADJ (ADV before an adjective or
adverb); ordinals ADJ; titles (`Mr.`, `Dr.`), days and months PROPN; nationality words ADJ before a
noun, PROPN elsewhere; a preposition opening a clause or a gerund (`before it gets dark`, `without
looking`) SCONJ; fillers (`um`, `uh`), `please`, `yes` and `okay` INTJ; `today`, `tomorrow`
NOUN; symbols (`$`, `%`, emoji) SYM, except `&` (CCONJ); `etc.` X.

Features (`feats`, UD `FEATS` syntax, `_` for none) follow from the tag and the word's form and are
not separately scored: `Number` on nouns and names; `Degree=Pos|Cmp|Sup` on adjectives and
`Cmp|Sup` on adverbs; on verbs and auxiliaries `VerbForm` (`Fin`, `Inf`, `Part`, `Ger`) with
`Tense`, `Mood`, `Number` and `Person` where the form shows them. A bare verb that could be an
imperative or a present tense (`Run!`, `you run`) has no features unless a subject, `to`, a modal
or `do` decides it.

Accuracy (`tests/pos.rs`), measured 2026-12-18 on original sentences written for the repository:
development set (tuned on) 1,266 of 1,273 tokens, 99.5%; held-out set (75 items, frozen before any
rule was written, SHA-256 `a4d5b2da...f39d`, never tuned on; its one `$` was relabeled X to SYM when SYM was added)
783 of 793 tokens, 98.7%. The test
floors are 97% and 95%. Both sets were written by the author of the lexicon and rules, so they
share its vocabulary and register; expect lower accuracy on unfamiliar prose, chiefly from words
the lexicon lacks, capitalized sentence openers (`Ivy crept`), noun-verb ambiguity and noun
compounds (`fishing boats`). No independent treebank has scored it.

## Known limitations

These are heuristic-coverage limits, not bugs — the pipeline behaves as
designed, but the design is narrow:

- **Entity precision**: any capitalized word not on the sentence-opener list
  is a candidate entity, including a title-cased common noun. No
  part-of-speech or named-entity model backs this (the `pos` tagger is separate and unused here). `sentence_openers` in
  `src/heuristic/pack.rs` drops a closed class of function words when they
  open a sentence, because a capitalized run becomes one mention and "But
  Elena" normalizes to `but_elena`, splitting a character into two graph
  nodes. It holds no word that can also be a given name — "May", "Will",
  "Grace", "June", "Faith", "Summer" — so a sentence opening "May Vance"
  keeps `may_vance`, while one opening "Suddenly Vance" yields `vance`. The
  pronouns the pronoun pass owns are on the list too, so a capitalized "She"
  does not also become a mention normalized to `she`.
- **Relation recall**: only the patterns listed above are recognized, and the
  possessive lexicon covers a fraction of the relational nouns English uses.
  Any other phrasing of the same relationship is invisible to the pipeline.
- **Coreference coverage** depends on nearby discourse for pronouns and on
  named evidence for descriptions. Nicknames with different spellings require
  a caller alias, and pronouns within dialogue remain unresolved.
- **Segmentation edge cases**: see the two documented limitations in the
  segmentation section above.
- **Assertion gating is lexical**: the negation, condition and modal checks
  read only the text between the two mentions, so a denial expressed outside
  that window ("It was a lie. Elena is Marco's sister.") is not caught.

## Bounded scene evidence

Graph 0.12.0 introduces an additive scene contract. Input and stored Rust anchors are
half-open UTF-8 byte ranges on the exact original string. The caller owns revision
identity and must provide the matching bytes for every projection.

- Use the names and dialogue reader for mentions and attributed lines. Its output
  omits events and responses. Compact extraction retains the selected aggregates,
  explicit state endings, knowledge, supported pairs and spans crossing a speech
  boundary. A full read can supply those fields without a second extraction.
- Use the full reader for propositions, turns and claim context. Inspect
  `line` for the measured chance, alternatives, author evidence, spoken ranges and
  reporting tag. A missing role, a disputed role and a low-confidence candidate
  each require abstention. A listener alone supports no directed pair.
- `analyze_with_identities_in` adds observations to the same read for discovery.
  Review the exact source spelling using the span. Candidates can tie. The caller
  chooses whether to approve any identity. `claim_context` binds a unique holder
  under explicit surface assignments and rejections. It retains the predicate,
  denial, modality, enclosing frame, reporting links and explicit time bounds.
  A calendar bound identifies an expression in the text. Chronological interpretation
  and author decisions remain with the consumer.

The direct limit is 1,048,576 bytes. Section sizes run from 4 bytes to that limit.
The default section count is 32 and the maximum is 256. `section_ranges` preserves
every included byte, preferring the caller's ordered source map, paragraphs and
sentences. Provide corrections in scene coordinates. A correction crossing a cut
fails the read. Cancellation also returns an error before installing the revision.
An English read learns from previous sections. Joint windows around a cut supply
links only when both predicates and their attributes still agree with their owners.
Identity, relationships and aggregates are reconciled in scene coordinates.

When feedback is available only for individual sections, use
`analyze_long_document_with_feedback`. The callback receives a UTF-8 byte
offset, the exact source slice and its incoming context. Clone that context
to add local corrections, or return `Ok(None)` to keep it. Boundary windows
overlap the adjacent sections. A callback error rejects the whole read.
If a boundary window would cut a valid correction, Graph omits that window's
links and reports the section gap.

A gap identifies omitted bytes, a split token or uncertain context. Independent
observations can still be shown under partial coverage. Exclude gaps from negative
evidence and completeness decisions. Each section owns its own occurrences.
A persistent reader compares exact text, options and incoming context before
local reuse. `changed` records recomputed source sections. A gap remains visible
even when that section was served from memory. Discard a reader on project close.

### Scene projection schema 1

`narrative-graph scene FILE` and WASM `analyzeScene(text, optionsJson)` return
`schema`, `read`, `evidence` and `turns` using byte offsets. The CLI uses local
heuristics and accepts resolved evidence. The Node `analyzeSceneNapi` promise
uses UTF-16 code units. It returns the document, coverage, ending candidates,
cross-voice spans and supported roles keyed by line index. Read spoken pieces,
confidence, supplied corrections, competing speakers and cues from that line.
Read grouped relations and knowledge from the shared document. All three entry
points limit input to 32 MiB and surface section exhaustion explicitly.


### Reviewing inferred identity

`analyze_with_identities_in` keeps the original document alongside observations.
`pronouns` gives anchors, alternatives through the corresponding observation, a
resolution basis, a score when measured, and an optional antecedent. The supplemental
English path uses a 300-byte window and at most 16 hops within a paragraph and
quotation scope. A comma-led forward reference needs one compatible subject within
100 bytes in the same sentence. Ties, competing alternatives and missing evidence
can leave the link unresolved. The additional scores are heuristic estimates.
`consistent_pronouns()` applies the grammatical-form majority filter, keeping
tied classes out of character totals. Spanish review weighs él and ella. Chinese
uses the native mention reader. The review list stops at 10,000 observations and
sets `truncated` when that budget excludes candidates. The host keeps explicit
author bindings and rejection history separate from these proposals.
