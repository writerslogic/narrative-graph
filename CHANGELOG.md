# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.12.4] - 2027-01-02

### Fixed

- A leading pictograph no longer hides the subject of a location claim.
  The reader also recognizes departures phrased with “withdrew”.

### Added

- Rust clients can review pronouns against a supplied cast with `CastReader`
  and group observed names with optional context vectors using `group_mentions`.

## [0.12.3] - 2027-01-02

### Fixed

- Long scenes now apply author corrections in the section containing each
  source range and carry learned names into later sections. A correction
  that crosses a section cut rejects the read and leaves the last successful
  revision in place.
- Equal confidence scores keep their input order even for signed zero.
  A speaker correction that removes a listener also clears that listener's
  confidence.

### Added

- Rust clients can supply local evidence for each section and overlapping
  boundary window with `analyze_long_document_with_feedback`. The `serde`
  feature now reads as well as writes coverage gaps.
- Clients restoring evidence can check document ranges, turn attribution
  and partial coverage against the original UTF-8 input before attaching it.

## [0.12.2] - 2027-01-02

### Added

- Read name and spoken ranges with `analyze_names_and_speech`, including
  interrupted quotations. The same projection is available in Node,
  WebAssembly and the CLI with `document --names-speech-only`.
- Reuse editor word ranges with `WordBoundaries` in Rust. Call
  `pos::tag_without_features` for tags and offsets alone.

### Changed

- The built-in English tagger tokenizes each sentence once and shares
  repeated spellings when counting capitalization.

## [0.12.1] - 2027-01-01

### Added

- Propose one or more dialogue addressees from a complete manuscript with the
  optional local [addressee reader](examples/addressees/README.md). It learns
  from locally prepared examples and can use later replies. Its suggestions
  are separate from the addressees supported by source evidence.

## [0.12.0] - 2026-12-31

### Added

- Project compact evidence and inspect independent turn roles from a retained document.
- Inspect the reporting subject and speaker mention separately in reader dialogue.
  Rust callers constructing `ReaderAttribution` literals must supply the new
  `reporting_subject` and `speaker_mention` fields. Both accept `None`.
- Inspect source identities, grounded claim arguments, reporting scope and calendar cues.
- Recognize nicknames, bynames and suffixes when linking character mentions.
- Read large scenes with explicit coverage gaps, conservative seam links, localized
  corrections and reuse of sections under matching reader context. Added the local
  `scene` command, asynchronous Node scene API and WebAssembly JSON scene reader.
  Exhaustive Rust matches on `NarrativeGraphError` need an arm for `InvalidReadLimits`.

### Changed

- Graph can resolve a disputed speaker when both participants address each other.
  A confident listener can also support an immediate reply the reader leaves unnamed.
- An uncertain speaker no longer hides an independently established audience. Conflicting
  supplied and explicit audience evidence remains ambiguous. Existing compact address fields
  continue to require both endpoints.

### Fixed

- Dash dialogue typed with two hyphens is read as dash dialogue in Spanish, Portuguese, Italian
  and French, so plain text turns name their speakers. A line of only hyphens stays a scene
  break, and a two hyphen pause at the start of a wrapped line opens no turn.

## [0.11.0] - 2026-12-28

### Added

- A dialogue model: an 82 MB network on the CPU that names speakers together with Graph. The npm
  package holds it, and the release page has it as `dialogue-model.tar.gz` for the program and for
  Rust. In a blind test of 120 passages it names the right speaker on 85.0% of turns and a wrong one
  on 9.7%. That is level with ModernBookNLP (85.8% and 10.4%): −0.8 points right [−4.2, +2.6], and
  −1.7 F1 [−4.3, +0.9] in grouping lines by speaker. Graph alone has 78.4% and 14.5%. The answer key
  was made by language models and not checked by a person. It reads 19,400 words in 21 s.
  See [the test](docs/EVALUATION.md#blind-test-without-a-reader-2026-12-28).
- `read_document` in Rust and `readDocument` in Node read with the installed dialogue model, and with
  Graph alone where there is none. `DialogueModel::installed` finds it. See
  [where to install it](docs/INTEGRATION.md#install).
- Graph guesses at a speaker for lines it left open, where somebody has a chance of at least 0.28.
  Such a speaker has a `confidence` below 0.35, and `DialogueLine::is_guess` tells it. About four in
  ten are right. Nothing else is drawn from them.
- `DialogueLine::possible_speakers` names two people where the line may be either's.

### Changed

- **Breaking in Rust:** `DialogueLine` has a new field, `possible_speakers`. Code that builds it field
  by field needs `possible_speakers: Vec::new()`. JSON without the field still loads.
- A line that had no speaker may now have a guessed one, also in `analyze_document` and
  `analyzeDocumentNapi`. On 182 development passages this raises the right speakers from 79.8% to
  80.9% of turns and the wrong ones from 12.9% to 14.7%. Take a speaker with a `confidence` below
  0.35 as none to keep the earlier behaviour.
- `narrative-graph document` uses the dialogue model for English when one is installed. `--graph-only`
  or `NARRATIVE_GRAPH_MODEL=off` reads with Graph alone.
- A dialogue model may use any vocabulary: `paddingTokenId` in its manifest names the special
  token of its own `tokenizer.json` that fills up a window. Only ModernBERT's worked before.
  A manifest whose id is not a special token is refused with `dialogue_manifest_padding`.
- People the text only describes (`the druggist`, `an old camel-driver`) are recognised as
  possible speakers from a list of 6,176 nouns for persons, most of them from WordNet, and
  up to three sentences away from speech. The model that names speakers was fitted again
  with them. On authors it never saw it is right on 84.4% of lines instead of 83.0% and
  wrong on 10.3% instead of 10.7%; on lines spoken by people who are only described it is
  right on 56.5% instead of 47.8%.
- 98 more English speech verbs are read as naming the speaker (`responded`, `protested`,
  `grumbled`, `sighed`). On the same unseen authors the right speaker rises from 84.4% to
  84.8% of lines and the wrong one falls from 10.3% to 10.0%.
- A last step weighs the wording around each untagged line: short runs of words with the
  possible speaker marked in them, who speaks beside it, whom it calls, and rare words it
  shares with a person's other lines. What each is worth was learned from labelled fiction
  and takes 64 KB. On the same unseen authors the right speaker rises from 84.8% to 85.4%
  of lines and the wrong one falls from 10.0% to 9.8%. The whole analysis takes about a
  fifth longer: half a second for a novel of 107,000 words.

### Fixed

- With a dialogue model, the person who tells a long story in the first person is no longer taken
  for somebody who is only spoken to near them a few times. In one novel this gave 319 of the
  storyteller's 358 lines to another person.
- A word that only opens speeches (`Ay, sir`) no longer becomes the name of a first-person
  storyteller.
- With a dialogue model, speech quoted inside a line keeps the speaker found for it. It took
  the speaker of the line around it.
- Documentation: two of the 119 passages of the blind test in 0.10.0 are by authors who had been
  used during development. Without them Graph with the reader names 88.4% of speakers and
  ModernBookNLP 84.9%, and both endpoints still hold. See [the correction](docs/EVALUATION.md#blind-test-of-speakers-and-grouping-2026-12-27).
- Two people who share part of a name are no longer made one: Molly and Polly (both short
  for Mary), `Atherley` beside `Lady Atherley`, `Carter` beside `Mrs. Carter`, and `Kano` beside
  his daughter `Miss Kano Ume-ko`.
- `Castle`, `Hotel`, `Villa` and `Loch` before a name make it a place, not a person.
- A storyteller introduced by an unquoted frame (`I am an old sailor, said Brisbane, and as
  I have ...`) speaks under that name.
- A given cast (`Options::cast`) that lists the narrator under the id `narrator` no longer
  leaves the lines of an “I” who tells the story without a speaker.
- “Merivale” beside “Mrs. Merivale” is her husband and no longer joined to her.
- “O” before a remark, “Will you ...?” and “May I ...?” name nobody.
- An “I” who tells the story is no longer taken for somebody called several times in one
  speech or named mostly by the narration, and goes by the name given in “My name is
  Cameron,” I said.

## [0.10.0] - 2026-12-27

Graph with the local reader and its new second question was tested once on 119 unseen
passages of English fiction. It names the right speaker on 88.5% of turns, ModernBookNLP
on 84.9%, and it groups lines by speaker better (87.0 against 84.0 CoNLL F1). Graph
without a reader names 72.2%. See [the test](docs/EVALUATION.md#blind-test-of-speakers-and-grouping-2026-12-27).

### Changed

- **Breaking in Rust:** `ReaderEvidence` has a new field, `answers`. Code that builds it
  field by field needs `answers: Vec::new()` or `..Default::default()`. JSON without the
  field still loads.

- The model that names who a line is spoken to was fitted again on more labelled
  fiction and now reads each line a second time, knowing who probably says and
  hears the lines around it. On authors it never saw it is right on 69% of lines
  instead of 59%, and slightly more precise on the answers it gives at 0.85 or more.
- The model that names speakers was fitted again, also on whole novels and on
  passages with their speech tags taken out, and has a third look at each line. It now
  weighs whom the narration around a line follows, whom the lines nearby talk about,
  whether a tag such as `said the old squire` fits a person's names, who the
  neighbouring lines are probably spoken to, and how each person has talked so far. On
  untagged lines by authors it never saw it is right on 74.0% instead of 69.9% and
  wrong on 16.1% instead of 19.2%.
- Whether a character is a woman or a man is weighed from titles, given names and
  every pronoun the text gives them. Pronouns no longer overrule a title.

### Added

- `DialogueModel` (feature `model`): a small network that reads the scene around each
  English quotation and names its speaker together with Graph. `DialogueModel::read`
  returns a `Context` that carries its answers into any analysis of the text. In Node,
  `DialogueModel.load` and `fromBytes` with `analyzeDocument` and `analyzeDocumentAsync`;
  on the command line, `document --dialogue-model`. No model is published yet.
- `DocumentAnalysis::reconcile_reader_dialogue_with` takes the analysis options, so
  that `separate`, `cast` and `aliases` also govern the reader's identities.
- A second question for the reader. `DocumentAnalysis::reader_questions`
  (`readerQuestionsNapi`, `document --reader-questions`) shows the passage once more
  with the agreed speakers written in and asks about the lines where Graph and the
  reader differ. `ReaderEvidence::answers` carries the choices back, and
  `examples/local_reader.py --settle` does both steps. On 190 development passages the
  right speaker is named on 89.7% of turns instead of 88.9%.

### Fixed

- A first-person narrator is no longer taken for a character the narration speaks of
  by name. Lines said by `I` went to that character.
- Speakers a tag only describes are recognised when the tag goes on
  (`said the girl, her lips tense`) and when the narration has already mentioned them.
- `Leaning` in `Leaning back, she sighed` and openers such as `Hereupon` are no longer
  taken for characters.
- A reader's short name for a person joins the full name when only one person fits. So
  do `the captain` and `Captain Brady`, `the driver` and `the bus driver`, and the
  narrator and the name the reader gives them.
- Lines whose speaker neither Graph nor the reader can name have an ID that starts with
  `u:`, shared by such lines close together. They had no speaker.
- Spoken lines that were left out of the dialogue: English that opens speech with a
  dash alone (`—Come up, Kinch!`, `--Come up` or `Dante said: —Pull out his eyes`),
  quotations that follow a chapter heading, a semicolon or a bracket, and quotations a
  comma or a word such as `voice` or `chorus` leads into without a reporting clause.
- Reconciling a reader's dialogue gives each person one ID. Graph and the reader
  previously kept separate characters, which split a speaker whenever both
  systems answered some of that person's lines. A person known to both now has a
  `g:` ID on lines the reader answers.

## [0.9.1] - 2026-12-23

### Fixed

- Build and test Linux GNU npm addons on Ubuntu 22.04 to support systems
  running glibc 2.35 or newer on x64 and arm64.

## [0.9.0] - 2026-12-23

### Added

- Document evidence includes source-anchored turns, scenes, and voice roles for
  speech, thought and writing. Voice roles can represent joint recipients,
  alternatives, unknown identities, or an inapplicable role.
- Rust, Node and the CLI reconcile source-checked quotation evidence from a local
  reader. An example connects a llama.cpp server to that API.
- The Node worker pool can analyze documents and reconcile reader attribution
  asynchronously.

## [0.8.1] - 2026-12-18

### Fixed

- English part-of-speech tags: an `-ly` word that opens a clause is an adverb when a comma, a determiner, a
  pronoun, a modifier, `to` or a preposition follows (`Gravely the men turned`, `Frankly, no`), and a name
  before a verb (`Emily ran`); names in `-lly` stay names. `truly`, `fully` and `wholly` find their
  adjectives, a capital after a dash opens a clause, and an adverb between `be` and a participle is an
  adverb (`was kindly meant`). Accuracy on the English dev and held-out sets is unchanged.

## [0.8.0] - 2026-12-18

### Added

- The `pos` feature (off by default): `narrative_graph::pos::tag(text, language)` returns
  `PosTagging::Tagged { quality, spans }`, one `PosSpan { start, end, upos, feats }` per token with
  UTF-8 byte offsets, a Universal Dependencies UPOS tag (`Upos`, all 17 tags) and UD features
  (`Number`, `Degree`, `VerbForm`, `Tense`, `Mood`, `Person`) where the form shows them.
  `pos::support(language)` reports the quality without tagging. English is rule-based
  (`PosQuality::Approximate`): a lexicon written for this crate with suffix and context rules,
  98.7% on a held-out set of original sentences (see `docs/ARCHITECTURE.md`). Every other
  language, including the ones the extractor reads, is `PosTagging::Unsupported`. Text over
  `TEXT_LIMIT` is `TextTooLong`. Serde and TypeScript types (`Upos`, `PosSpan`, `PosQuality`,
  `PosTagging`), Node `tagPartsOfSpeech(text, language)` with UTF-16 ranges, and wasm
  `tag_parts_of_speech` returning JSON. The npm build scripts enable the feature.
- With `pos` and `ud`, `pos::tag_with_model(text, &UdModel)` tags German, Spanish, French, Italian
  and Portuguese from a separately downloaded model; a multiword token (`du`, `dele`) is one span
  tagged with its head word. Held-out UPOS F1 with the model's own tokenization: de 93.0, es
  95.3-97.7, fr 96.3-96.9, it 92.8-93.7, pt 94.8-96.4. Rust only; `pos::tag` still returns
  `Unsupported` for these languages.

### Changed

- Licensed under the GNU Affero General Public License 3.0 only (`AGPL-3.0-only`), or under a commercial license from WritersLogic, Inc. for software not released under the AGPL (see `COMMERCIAL-LICENSE.md`). Versions 0.7.0 and earlier stay under Apache-2.0. Contributions are accepted under Apache-2.0 to WritersLogic, Inc. so both licenses can be offered.

## [0.7.4] - 2026-12-17

### Added

- Portuguese, Italian, German and French readers (`Language::Portuguese`,
  `Italian`, `German`, `French`). `Language::from_tag` and `Language::tag` map
  BCP 47 tags, and Node accepts a tag such as `"pt-BR"` as `language`.
- Dash dialogue in Spanish, Portuguese, Italian and French, including turns
  that open after a colon or at a line start; French inverted tags and elided
  articles; German noun guards for capitalized words. `speech_spans` returns
  the speech ranges these rules find.
- The `ud` feature: `narrative_graph::ud::UdModel` tokenizes, lemmatizes, tags
  and dependency-parses German, Spanish, French, Italian and Portuguese with
  models downloaded separately from the `Writerslogic/narrative-graph-ud`
  Hugging Face repository (revision `b0dc2dc`, CC BY-SA 4.0).
  `ud::syntax_tokens` turns a parse into syntax for the extractor. With `cli`,
  `narrative-graph-ud` trains, scores and runs models.
  `NarrativeGraphError::InvalidParserModel` reports a file that is not a model.

### Changed

- Spanish reads raya dialogue, which it previously left unsegmented.

## [0.7.3] - 2026-12-16

### Added

- `analyze_names_and_dialogue` in Rust, `analyzeNamesAndDialogueNapi` in Node,
  and `document --names-dialogue-only` in the CLI read character mentions and
  attributed dialogue without event or relation extraction. Dialogue response
  links are empty in this mode because they require propositions.

## [0.7.2] - 2026-12-16

### Added

- Syntax-guided Rust and Node extraction accepts supplied identity evidence.
- The CLI can prepare bounded syntax with a local spaCy parser using
  `--parse-local`.

### Fixed

- Joint decoding retains a grounded participant when syntax marks the same
  span as time. Explicit causal cues across paragraphs are recognized more
  broadly.

The public development replay found no aggregate gain against the exact
0.7.1 parent. A work-disjoint evaluation cohort was unavailable.

## [0.7.1] - 2026-12-16

### Added

- `WORTH_QUOTING` publishes the attribution bar for dialogue evidence, and
  `DialogueLine::is_surely_attributed()` applies it to both measured chances.
  An unmeasured speaker or listener chance counts as sure.

## [0.7.0] - 2026-12-16

### Breaking

- Public structs gained fields, so Rust code that builds them in full must add
  the field: `confidence` on `CharacterMention`, and `confidence` and
  `listener_confidence` on `DialogueLine`. Those types, and the types that hold
  them, no longer implement `Eq`.
- Character IDs, speakers and facts can differ from 0.6.0, as listed under
  Changed. Match stored IDs again before mixing them with new output.

### Added

- Each English dialogue line says how likely its `speaker` and its `listener`
  are right, and each "he" and "she" how likely it means the person it is linked
  to: `confidence` and `listener_confidence` in Rust, `confidence` and
  `listenerConfidence` in Node. Use 0.85 as the bar for an answer to rely on.
- Speakers, listeners and pronouns are now weighed by small decision-tree models
  built into the library. They need no download, dependency or graphics card,
  and give the same result on every machine.
- `DocumentAnalysis::speaker_questions` asks about the lines whose speaker is
  uncertain, so that a language model, a service or a person can answer, and
  `SpeakerQuestion::answers` reads the reply. In Node: `speakerQuestions` and
  `speakerAnswers`.
- `narrative-graph document --ask URL` puts those questions to a model server on
  your machine that has an OpenAI-style chat endpoint. It writes the first result
  at once and the refined one after it, one JSON document a line. Without a
  server, the second line repeats the first and the exit code is still 0.
- A text of 64 KiB or more is read on several cores where there are several, up
  to six. The result is the same for any number of threads.
  `Context::with_threads` and the CLI's `--threads` set the most to use.
  `Series::refresh_all` never uses more than its `workers`, and gives spare
  ones to the chapters being read.

### Changed

- Speakers supplied from elsewhere are weighed against the reader's own choice:
  an agreeing one makes the line surer, and a surer one replaces a guess. Speech
  tags always stand. They used to fill only empty lines.
- Facts rest on "he", "she", "I" and "you" only when their referent is likely
  enough, so some facts that 0.6.0 reported from a guess are gone.
- "X thanked Y" is the relation `thanks`, and "X embraced Y" is `embraces`. They
  were `greets` and `comforts`.
- "Our" is no longer reported as a mention of the narrator alone.
- Relations are checked more strictly: places and ordinary words are not people,
  a title must suit the person's gender, and employment that is only sought or
  a claim that is not believed is not a fact. Neither is one that follows
  "Suppose that", and a date such as "the 18th of June" is no person.
- A line tagged "said the old lady" or "said her father" no longer goes to a
  person known to be of the other sex.
- The `confidence` of a linked "you" allows for its meaning a group or people in
  general, so it is a little lower than the line's `listener_confidence`.
- `calibrated_confidence` for exact phrases and nominal relations rests on 102
  reviewed facts instead of 26, and counts predictions that were later withdrawn.
  In 300 relations from 52 novels that no rule had been checked on, 257 were
  right.
- A "Miss Vane" beside a "Miss Adela" is no longer taken for Adela Vane because
  "Adela" is common in the book. Only uses of her full name count.
- Reading does more work than in 0.6.0. A 390 KB novel still takes 120 ms on six
  threads, but 233 ms instead of 121 ms on one, and a 3 KB text 3 ms instead of
  1.6 ms.

### Credits

- The built-in models were fitted in part on the Project Dialogism Novel Corpus
  and LitBank, both published under CC BY 4.0.

## [0.6.0] - 2026-12-15

### Breaking

- Public structs gained fields, so Rust code that builds them in full must add
  the field: `Options.selection`, `AggregateTriple.reported`,
  `DialogueLine.supplied`, and `factuality`, `modality`, `speaker` and
  `evidence` on `FactOccurrence`. `..Options::default()` keeps compiling.
- Character IDs can differ from 0.5.0, as listed under Changed. Match stored
  IDs again before mixing them with new output.

### Added

- `FactOccurrence` carries `factuality`, `modality`, the `speaker` who makes
  the claim, and `evidence`: the sentence, the cue words and each
  participant's words. `AggregateTriple.reported` marks facts that only
  characters state.
- `Options.selection` chooses which statements reach candidates, aggregates
  and conflicts: `high_precision`, `standard` (the default) or `discovery`.
- `Context` accepts mentions and speakers resolved elsewhere, which fill only
  what the text leaves unresolved, and a cancellation flag. Node takes the
  same evidence in `analyzeDocumentNapi`, and the CLI in `--resolved`.
- `Series::refresh_chapter` and `refresh_all` (`refreshChapters` in Node) read
  only chapters whose text or context changed, optionally on several threads,
  and return the facts added, changed and removed.

### Changed

- Relations the text only thinks, dreams, wishes, doubts or calls possible no
  longer reach candidates, aggregates or conflicts. Set `selection` to
  `discovery` for the earlier behaviour.
- Symmetric relations such as `friend_of` and `spouse_of` list their IDs
  alphabetically, so both phrasings are one aggregate and a denial conflicts
  in either direction. A rejection matches in either direction too.
- Headings, ordinary words that open a clause or are shouted, and blank lines
  no longer start or extend a name. "Saint Jude's Hospital" and "House of
  Ash" are one mention each, typed by their head noun.
- A surname or first name that two people share is no longer given to the
  better attested one.
- A character's ID uses the name the text uses most, without a word that only
  came before it: `emma` rather than `to_emma`, `elizabeth` rather than
  `lizzie`. Stored IDs from earlier versions can differ.
- Every character has a mention. A character always written with an article,
  such as "the Whistling Man", lists that form as an alias.
- One person's names join in more cases: a surname used alone beside its only
  full name, a "Miss Vane" whose sister is not a "Miss Adela", a given name
  beside its one full name, and a first-person narrator whom only others name.
  "Mrs. Charles Vane" is the same person as "Mrs. Charles" and not Mr. Charles
  Vane, unless Charles is somebody's surname. "Mr. John Vane" stays apart from
  a brother called "Mr. Vane", and "Yusuf Begum" from Yusuf.
- Two people who answer each other for four lines or more are recorded as
  `speaks_to`, at low confidence, where no narration says that they talk.
- `calibrated_confidence` uses the reviewed predictions that are still made:
  turns 5 of 8, nominal relations 6 of 7 and exact phrases 15 of 19.
- Reading takes about a third less time. A 375 KB novel takes 115 ms instead of
  190 ms with `document`, and 39 ms instead of 49 ms with `extract`.

### Fixed

- A turn no longer relates a person to themselves under a shorter name, as in
  "Darnay speaks to Charles Darnay". A person addressed by title can still be
  related to themselves, as in "Defarge speaks to Monsieur Defarge".
- Relations in a document's timeline and analysis use the final character IDs.
  Before, a relation could name an ID that an identity merge had removed.
- The npm archive includes every type file its declarations import.
- Italic marks, ellipses, slashes, guillemets, shouted contractions and
  shouted sentences no longer become part of a name, and "d'Arcy" stays whole.
- "So do I. He left", "etc. Elena left" and "No. Elena left" are two sentences
  each.
- "The man" and other descriptions that fit almost anyone name a character only
  near where the text ties them together, not for the whole book, and are no
  longer aliases.
- "Young Jerry" and "Jerry" are two people.
- A claim cited with "according to" belongs to its source, and what the
  narration calls a lie does not hold.
- A title begins a new name: "On Monday Miss Vane" names Miss Vane.
- Narration between two lines no longer carries the order of speakers across
  it, and "said he" never gives a line to a woman.
- "With a smile replied" and "after a moment added" no longer make the smile or
  the moment the speaker.

## [0.5.0] - 2026-12-12

The npm binaries include the model runtime (feature `model`), so
`SpeakerModel.load` and `fromBytes` run an export you supply; no speaker model
export is published yet. `npm run build:lean` builds an addon without the
runtime, in which both throw.

### Added

- `SpeakerModel` (feature `model`) attributes each quotation in raw text to a
  character, using the multi-head speaker model run locally with tract. It
  lives beside `narrative_model`, reads the text with the crate's reader and
  builds the character roster itself. Offsets are UTF-8 bytes, and each
  quotation records the window and probability its decision came from.
  `SpeakerModel::load` and `from_bytes` check the model files against the
  manifest digests and validate the graph's inputs and outputs before use.
- `SpeakerModel::plan`, `run_window` and `decode` split analysis into window
  planning, one scored window and decoding, so callers can cache window
  results or run windows in parallel. `SpeakerPlan`, `SpeakerWindow` and
  `WindowResult` are the plan types.
- `SpeakerManifest` and `SpeakerQuantization` describe the speaker model files,
  and are re-exported at the crate root.
- Roster slots map to canonical document characters, so a speaker can be
  matched to a character in the document analysis.
- Node: `SpeakerModel` (`load`, `fromBytes`, `analyzeSpeakers`) and the
  `SpeakerAnalysis`, `SpeakerCharacter` and `SpeakerQuote` types, with UTF-16
  offsets. The model runs only in an addon built with `npm run build:model`;
  `npm run build:debug:model` is the debug variant.
- `narrative_graph::error::TEXT_LIMIT` (1 MiB) is the largest text one call
  accepts. `narrative_model::TEXT_LIMIT` is the same constant.
- `narrative_model::quotations` collects quotation spans for the narrative
  model from Graph's dialogue spans, which include single-quoted speech, plus
  any double-quoted spans the dialogue output omits.
- Documentation of the speaker model, its trust model and the window plan API.
- `Language::Spanish` (`"spanish"` in Node, `--language spanish` on the CLI)
  reads Spanish names, pronouns, kinship and work relations, and dialogue in
  « » or curly quotes. Events, propositions and knowledge stay English-only.
- `--format dot` and `--format graphml` on `extract` render the aggregated
  facts as a directed graph.
- The opt-in `wasm` feature exports analysis as JSON in and out for
  `wasm32-unknown-unknown`.
- `as_str` on the output enums returns the same name as their JSON and Node
  output.
- `PartialEq` on `TripleCandidate`, `AggregateTriple`, `Conflict`, `Analysis`,
  `Options`, `DocumentAnalysis`, `FactOccurrence` and `SeriesAggregate`;
  `PartialEq` and `Eq` on `PropositionEvidence`; `Clone` and `PartialEq` on
  `NarrativeGraphError`.

### Changed

- Breaking: `ConflictKind`, `EventKind`, `KnowledgeKind`, `MentionKind` and
  `RelationshipState` are `#[non_exhaustive]`, like the other extensible
  output enums, so a `match` on them needs a wildcard arm.
- The narrative model fills speakers its attribution head leaves outside the
  window from the previous quotation across a short unpunctuated tag, from the
  quotation two back in a two-speaker exchange, or from the nearest preceding
  mention within 120 bytes. `NarrativeQuote::speaker_source` (new field,
  breaking) records which rule chose the speaker. On the LitBank development
  works in ModernBookNLP's scorer this raised pooled CoNLL F1 from 61.87 to
  73.09.
- Breaking: `NarrativeGraphError`, `NarrativeFailureKind`, `SpeakerSource` and
  the speaker output types are `#[non_exhaustive]`. Matches on the enums need
  a wildcard arm, and the structs cannot be built with a struct literal
  outside the crate.
- Breaking: every document-level heuristic entry point returns
  `NarrativeGraphError::TextTooLong` for text longer than `TEXT_LIMIT` bytes
  instead of working on it. The Node functions and the CLI fail with the same
  message, and the CLI reads no more than the limit into memory.
  `extract_entities`, which reads one sentence, is unchanged.
- Breaking: `narrative_model::SPAN_LIMIT` rises from 10,000 to `TEXT_LIMIT / 8`
  (131,072), so a maximal text can carry a span for every eight bytes.
- Breaking: `SpannedTriple` is removed. It was unused.
- Breaking: `heuristic::pack::LanguagePack` gains `ambiguous_abbreviations`,
  which takes the conditional abbreviations listed below out of
  `abbreviations`.
- Breaking: `narrative_model` quotations that no window carried have
  confidence 0.0 instead of 1.0, and `SpeakerSource::Unscored` unless a
  fallback rule supplies the speaker.
- `content_key` and `canonical_key` values change for verbs. The same verb now
  gets one key across base, past, third-person and `-ing` forms (`added`,
  `decided`, `agreed`, `going`, `goes`, `died` and `dies` previously
  diverged). A base ending in `c` is read as taking a silent `e`, so `synced`
  keys as `synce` while `sync` keys as `sync`. Stored keys for these verbs
  will not match new output.
- `al.`, `est.`, `min.`, `max.`, `ave.`, `no.`, `ed.` and `fig.` end a
  sentence unless a lowercase word or digit follows. `Mr.`, `Co.`, `Ft.`,
  `Vol.`, `pp.` and the other titles never do, as before. A single capital
  letter and a period are read as an initial when another initial follows;
  otherwise they end a sentence when the letter is `I` or the next word is a
  pronoun or a common sentence opener.
- Capitalized name runs end at a blank line, and blank lines are detected the
  same way for LF and CRLF text.
- Quotes pair by opener kind, so German and guillemet quotations close, also
  when the quotation runs across sentences.
- A `when` or `while` overlap link runs from the governing event to the
  subordinate event when events are read from dependency syntax, as it
  already did elsewhere.
- Common `-ed` words that are not verbs, such as `hundred`, `sacred`, `aged`
  and `indeed`, are no longer read as participles.
- A lock or transfer verb after `then` or `and` is reported once, not twice.
- `pursued` and `persisted` count as speech verbs, so resume cues resolve.
- Transfer evidence is emitted in document order.
- A lock stated after any number of `of` phrases is found.
- A character's identity evidence outranks name lists and place or
  organization head classes, so a person is no longer filed as a place or
  organization. Against a head class such as `Park` or `Hall` it takes a
  title or two pronouns.
- Section headings, including hyphenated numbers such as `CHAPTER
  TWENTY-ONE`, are no longer read as play-script speakers, and a script
  needs a speaker who speaks more than once.
- Kin nouns after a hyphen are rejected unless listed. In the Chinese copula
  rule a kin term must end the clause or be followed by punctuation or a
  sentence particle, so 女婿 no longer reads as 女. The last character of a
  common word such as 对方 or 东方 is not read as a surname before a title.
- `fiancé` and `fiancée` match with accents. Relation phrases without a
  copula match, and `been` is treated as filler.
- `one year old` reads as an age.
- Character ids are renamed and purged consistently in the analysis, timeline
  and every evidence field, including event locations and knowledge topics.
  A dialogue line whose speaker is dropped loses its
  `speaker` and `tag_span` instead of naming a character that is not listed.
- `document --speaker-candidates` output ends in a newline, like the other
  JSON output, and a closed pipe ends a run quietly.

### Fixed

- Node: series chapters with non-ASCII text no longer panic when an analysis
  span is absent from the timeline.
- Node: `analyzeAsyncNapi` rejects over-limit text before queuing work.
- Proposition keys trim whitespace around entity ids.
- A period before a blank line ends its sentence after any abbreviation, so a
  paragraph ending in `Co.` no longer runs into the next one.
- Role matches that fold to a non-role word no longer panic.
- The speaker model runs only the speaker head, so windows with one quotation
  work on current tract 0.23 releases.
- Quotations merge across an interruption using the speech verbs the model
  was trained with.
- The speaker model's raw-text windows name characters the way the training
  reader did, so leading function words, salutations and clause-break
  punctuation no longer end up in character ids. A leading `will` or `may` is
  kept where the text shows it is a given name. The speaker model's reader
  uses the speech verbs it was trained with, without `pursued` and
  `persisted`.
- Speed: quote lookups, vocative and attribution lookups in Chinese, script
  turn lookups, clause and question lookups for relation candidates, and
  anaphoric object resolution no longer rescan the text for each query.

## [0.4.1] - 2026-12-07

### Added

- `narrative_model::NarrativeModel` (feature `model`) runs the narrative
  multi-task export locally with tract: person mentions, pronoun and alias
  coreference clusters, and quotation speakers. The model and tokenizer are
  checked against the manifest digests before loading. This moves the model
  from Narrative Lens into Graph, which owns extraction.

## [0.4.0] - 2026-12-06

This release contains no learned speaker model. Speaker attribution uses the
built-in rule-based engine; the joint-attribution model remains unpublished.

### Added

- English document analysis returns source-anchored predicates, role
  phrases, factuality, modality and explicit proposition links. Use
  `narrative-graph document FILE` for JSON or the existing Rust and Node
  document and series APIs.
- The npm archive validates CJS and ESM declarations and bundled addons
  through offline installation before publishing.

- `Options.cast` lists known characters with their aliases. Aliases resolve
  to the member's id, names matching a member by title or diminutive join
  it, and dialogue speakers and listeners outside the cast are left unknown.
- `Options.separate` keeps two names apart that the reader would join, so an
  author can correct identity resolution with names the output shows.
- `DialogueLine.tag_span` (`tagSpan` in Node) is the speech tag that names
  the speaker.
- `DocumentAnalysis.locks`, `transfers` and `attributes` report things
  locked or unlocked, objects passing between characters, and eye, hair and
  beard colour, complexion, skin and age, each with source spans.

### Changed

- Quotations that narration interrupts to report them are one dialogue line.
- Explicit single-person addresses ground second-person event arguments
  within the spoken turn. Embedded reports retain their own scope and
  overt narrative subjects can carry across wrapped lines.
- Profiles that name one person, such as Voss and Mr. Voss or Ned and
  Edward, are joined into one character. A female title, or a given-name
  title such as Sir, keeps names apart.
- With a cast, only a member is addressed, so a place read as a name no
  longer cuts a two-person exchange.
- An object pronoun never refers to the subject of its own verb ("Nora
  handed her the plate"), an object "it" is no evidence that the name before
  it is a thing, and "I" ends no name.

### Single-package distribution prepared in 0.3.2

- The npm package now bundles the prebuilt binaries for every supported
  platform. The separate `narrative-graph-<platform>` packages are no longer
  published or installed.
- Prebuilt Node binaries now also cover Linux arm64, Linux musl (x64, arm64)
  and Windows arm64.

## [0.3.1] - 2026-11-24

### Fixed

- Common sentence-initial words such as “about” and “books” no longer become
  character profiles. Established names and role descriptions remain available
  for mention linking.

## [0.3.0] - 2026-11-23

### Added

- `analyze_document` in Rust and `analyzeDocumentNapi` in Node return
  character profiles, linked mentions, relationship history, events, and
  knowledge statements. The English reader resolves aliases, pronouns,
  and descriptions using names and family evidence across the document.
- `dialogue.lines` reports each recognized quoted utterance with its
  speaker and listener IDs when known, plus the original text ranges.
  `dialogue.unattributed` counts lines missing either ID.
- Relationship histories track observations in story order. Supported
  observations carry calibrated confidence estimates fitted on reviewed
  LitBank predictions. [Evaluation](./docs/EVALUATION.md)
- `Series` in Rust and `NarrativeSeries` in Node reuse chapter analyses
  by revision, merge evidence across books, and report chapter-relative spans.
  Caller aliases provide stable character IDs across chapters and books.
- The opt-in Rust `model` feature runs a local DeBERTa student checkpoint
  through `StudentModel` or the CLI's `--model` option.
- Chinese, traditional or simplified, through `Options::language`
  (`language: 'chinese'` in Node, `--language chinese` in the CLI). It has a
  reader of its own: names come from the caller's `aliases`, matched as
  literal character runs, and from a surname followed by a title (王夫人,
  邢氏). It reads kinship and service from a genitive (賈赦之妻邢氏) or a
  copula (李氏即賈珠之妻), marriage from 娶 and 嫁, and `speaks_to` from
  speech aimed at someone (寶玉便問襲人) or a quotation that opens on a name.
  Denials (並非) are kept as denials and conditionals (若是) assert nothing.

### Changed

- `Options` has a new public field, `language`, so a struct literal that
  names every field must add it (or use `..Default::default()`).

## [0.2.0] - 2026-11-23

### Added
- `speaks_to` from dialogue. A tagged speaker speaks to the name a turn
  addresses ("Cathy, are you busy?" asked Heathcliff), and each conversation
  is solved whole: once both sides of a two-person exchange are tagged,
  untagged turns alternate between them, each said to the other. A third
  voice, two tags on one turn, or a pronoun tag that fits only the other side
  stops the inference. Each claim spans every sentence of the turn.
- A first-person document without a caller-supplied narrator gets one when
  the turns beside "I said" turns address one name at least three times and
  twice as often as any other; the document is then read with "I" as that
  name.
- `tests/real_text_eval.rs` scores one half (`NG_HALF`), reports each tier's
  ceiling, and scores another extractor's output (`NG_PREDICTIONS`).
- `analyze` / `analyze_in` and `analyzeNapi`: candidates, aggregates and conflicts
  from one pipeline run. `analyzeAsyncNapi` runs it on the libuv worker pool.
- Exact-phrase relation rules for marriage, romance, friendship, acquaintance,
  work, study, residence, ownership, membership and contact; possessor-first
  kinship ("Bram's daughter Odile", "his sister Elena", "Cass, my sister");
  "x and y are <plural>"; a possessed noun with a prepositional tail
  ("Marco's student for two terms"); and more relational nouns. See
  `docs/ARCHITECTURE.md`.
- `heuristic::Context`, with `extract_aggregates_in`, `extract_candidate_triples_in`
  and `find_conflicts_in`: document-wide name evidence shared across calls, and an
  optional named first-person narrator. The original entry points are unchanged.
- `tests/synthetic_eval.rs`: a precision/recall score over hand-written fiction
  paragraphs. See `docs/EVALUATION.md`.

- A wholly lowercase `aliases` key is now a lexicon entry: the phrase is
  searched for in the text as a literal, word-bounded, case-insensitive match
  and becomes a mention of the mapped canonical name. This is what the option
  was documented for and could not do — an alias key was matched against the
  capitalized run, and a lowercase phrase such as "the detective" is never a
  run, so the key could never fire. The caller asserts the phrase names a
  person by putting it in the map, so nothing is inferred. Keys carrying an
  uppercase character keep matching the surface form exactly, longer keys are
  tried first, and a lexicon match overlapping a mention already detected is
  dropped, so a key can add a mention but never replace one. A lexicon mention
  is a referent a pronoun can take, winning where it sits nearer the pronoun
  than the capitalized word the backward walk finds and where that walk finds
  no capitalized word at all, so pronoun
  resolution is unchanged for a caller supplying no lowercase key; a pronoun
  covered by a lexicon mention is replaced by it.

### Changed
- Node spans are UTF-16 code unit offsets, which `String.prototype.slice`
  takes. They were UTF-8 byte offsets and selected the wrong text after any
  non-ASCII character. The Rust API still reports byte offsets.
- A suspender opening the subject's clause ("If Elena is Marco's sister, ...")
  now suspends every rule, so the positive conditional is no longer asserted.
  The scan stops at a semicolon, colon, dash or quotation mark.
- The one-subject check behind cardinality conflicts reads the rule's relation
  before the ontology renames it: renaming `mother_of` keeps the constraint,
  and mapping another relation onto that label does not acquire it.
- An invalid `min_confidence` is rejected even for empty text, by the CLI
  instead of being treated as no threshold, and in Node before narrowing to
  `f32`, with `InvalidArg`.
- The CLI rejects an unknown `--format`, buffers output, and exits cleanly on
  a closed pipe.
- Conflict detection groups aggregates by fact instead of comparing every
  pair, and extraction allocates less. Whole-book extraction is about a third
  faster with identical output.
- A relation is no longer read across a quotation mark, a pronoun inside speech
  is not resolved, and a pronoun outside speech does not take an antecedent from
  inside it. A sentence opener ("Then", "The") is no longer a pronoun antecedent.
- A comma now ends a capitalized run, so "Nora, Dev and Marco" is three names, not
  `nora_dev` and `marco`. The typographic apostrophe is read as the possessive
  clitic by the possessive rules.
- `extract_entities` results carry two additional fields, `pronoun` and `quoted`.

### Fixed
- Hard-wrapped speech no longer closes at every line break, only at a
  paragraph break, so a name inside a long speech is no longer read as a
  speaker or as narration.
- An apostrophe before a capital stays inside the name ("O’Leary", not
  `leary`).
- Words the document writes in lowercase as often as capitalized
  ("presently", "besides") and sentence openers ("Yes", "But") are no longer
  speakers or listeners.
- A title leading a name is no longer part of the entity's identity. A
  capitalized run swallowed every honorific in front of the name, so
  "the Right Honourable Lady Catherine de Bourgh" normalized to
  `right_honourable_lady_catherine_de_bourgh` and could never unify with
  "Lady Catherine" or "Catherine de Bourgh" elsewhere in the same novel. Titles
  are now dropped from the normalized form while `EntityCandidate.text` keeps
  the styled surface form, which is the form `aliases` is keyed on. The last
  title is kept when only one name word would remain, because that is the title
  doing the distinguishing work: stripping it collapses "Miss Darcy" and
  "Mr. Darcy" onto `darcy` and the relation between them is then dropped as a
  self-relation.

## [0.1.2] - 2026-09-16

### Added
- Three relation forms that real prose actually uses: the appositive
  (`X, Y's <noun>`), the reversed possessive (`Y's <noun> was X`), and the
  "of" genitive (`X, the <noun> of Y`). Measured over three public-domain
  novels, the form the possessive rule previously required (`X is Y's <noun>`)
  occurs zero times in 1.96 MB of narrative prose, and the "of" genitive
  nineteen; recall over that corpus goes from 1 candidate to 6, of which two
  independent judges who had not seen the patterns rated 5 correct.
- `examples/precision_sample.rs`, a seeded sampler that draws a reproducible
  corpus sample, extracts from it, and writes a separate adjudication sheet
  carrying only the passage and the claim, so precision can be judged by
  someone who did not write the rules. See `docs/EVALUATION.md`.

### Fixed
- A lowercase particle inside a name no longer truncates the mention. "Lady
  Catherine de Bourgh" normalized to `bourgh`, a fragment of the surname she
  shares with "Sir Lewis de Bourgh", so a relation between two members of one
  family could collapse into a claim about a single node. A closed list of
  particles now continues a capitalized run already open, and only when a
  capitalized word follows, so a trailing particle is not glued to the next
  clause (#7).

## [0.1.1] - 2026-09-15

First published release. 0.1.0 was tagged, reached neither crates.io nor npm,
and its tag name cannot be reused, so this is the initial release in practice.
The release workflow was what failed: it passed `--dir` to `napi artifacts`, an
option napi 3 removed, and generated no `npm/<platform>/package.json`, leaving
the four `optionalDependencies` the loader resolves at runtime with no packages
behind them.

### Added
- Initial heuristic extraction pipeline: entity detection, relation labeling,
  confidence scoring, and span provenance, for Rust and Node.
- Hand-rolled sentence segmenter handling honorifics, initials, ellipses,
  terminator runs, and quoted dialogue with attribution. Sentences are returned
  as borrowed slices, so segmentation allocates nothing per sentence.
- Opt-in Cargo features (`serde`, `json`, `bindings`, `node-api`, `cli`). The
  default build has no dependencies; CI fails if that regresses.
- Node runtime and TypeScript type tests, and `docs/ARCHITECTURE.md`,
  `docs/INTEGRATION.md`, `docs/EVALUATION.md`.

### Changed
- Confidence is now scored from rule strength and subject/object proximity
  instead of returning one of four hardcoded constants.

### Fixed
- Relation matching re-located each entity by searching a lowercased copy of
  the sentence instead of using the offsets the entity candidate already
  carried. Three consequences, all fixed: nested mentions (`Jane` inside
  `Mary Jane`) underflowed the subject/object gap and panicked; a surface form
  that also occurred inside an earlier word (`Dev` inside `Devon`) matched the
  wrong position and silently dropped the relation; and a character whose
  lowercase form has a different byte length (`İ`) shifted every offset, which
  dropped relations and could panic on a non-char-boundary slice.
- `EntityCandidate.end` pointed at the separator following the next lowercase
  word rather than at the end of the mention, so `TripleCandidate.span` ran
  past its object. Spans now bound the subject and object mentions, which
  changes the reported end offset of every candidate.
- Pronoun mentions were collected grouped by pronoun word, leaving the entity
  list out of text order even though relation extraction treats the earlier
  index as the subject. Entities are now ordered by position.
- Every relation rule matched a substring of the text between the two mentions
  and never checked the rest of it, so text that denied, hedged, attributed or
  suspended the relation produced the same triple at the same confidence as a
  plain statement: "Elena did not mentor Marco", "Elena refused to mentor
  Marco" and "Did Elena mentor Marco?" all asserted `mentors`. A negator, an
  open condition, a hedging modal, a suspended `to`-infinitive, or a sentence
  ending in `?` now blocks the relation outright.
- The possessive rule never inspected that text at all, firing on nothing but
  an `'s` after the object. "Elena visited Marco's sister" claimed
  `sister_of(elena, marco)` at the system's highest confidence, naming the
  subject as a third person's sister. The rule now requires a bare singular
  copula between the mentions, and requires the relational noun to head the
  possessed phrase, so "Marco's master key" and "Marco's friend's sister" no
  longer match either.
- A sentence-initial function word was folded into the mention that followed
  it, so "But Elena" normalized to `but_elena` and never unified with `elena`
  elsewhere in the text, splitting one character into two nodes. A closed list
  of openers is now dropped; it holds no word that can also be a given name,
  so "May Vance" and "Grace Vance" survive. The list also covers the pronouns
  the pronoun pass owns, which were otherwise emitted a second time as a
  capitalized mention normalized to `she`, a graph node naming nobody.
