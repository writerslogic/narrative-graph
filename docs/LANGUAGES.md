# Languages

Narrative Graph, BluePencil and Narrative Lens take the prose's language as a BCP 47 tag
(`Language::from_tag` here, `AnalysisConfig::language` and `[project] language` in BluePencil,
`configuration.language` in Lens). A rule that cannot read a language abstains instead of
reporting English-calibrated findings.

## Support

| Language | Narrative Graph reader | BluePencil rules | Lens rules |
| --- | --- | --- | --- |
| English | full | all | all |
| Spanish | pack, raya dialogue | rhythm, starters, echoes, repetition | whitespace, lexicon, pacing |
| Portuguese | pack, travessão dialogue | rhythm, starters, echoes, repetition | whitespace, lexicon, pacing |
| Italian | pack, dash dialogue | rhythm, starters, echoes, repetition | whitespace, lexicon, pacing |
| German | pack, capitalized-noun guard | rhythm, starters, echoes, repetition | whitespace, lexicon, pacing |
| French | pack, elisions, inverted tags, dash dialogue | rhythm, starters, echoes, repetition | whitespace, lexicon, pacing |
| Dutch, Swedish, Russian, Indonesian | English reader as fallback | rhythm, starters, echoes, repetition | whitespace, lexicon, pacing |
| Chinese | `chinese.rs` | none (no spaces between words) | whitespace, lexicon |
| Other languages | English reader as fallback | rhythm, starters; none in zh, ja, th, lo, km, my | whitespace, lexicon, pacing (not in zh, ja, th, lo, km, my) |

The packs live in `src/heuristic/pack/`. Echoes and repetition use the language's Snowball stop
words. BluePencil reads names and dialogue with the reader for the language, so a German noun is
not taken for a name and still counts as an echo. Its `check` and `report` commands list the
metrics a language leaves unmeasured, and commands built on English word lists, grammar or
calibration (such as `adverbs`, `readability` and `profile`) stop with an error.

Script handling shared by every language:

- BluePencil splits sentences at 。！？．︒︕︖ ؟ । ॥ without a following space or capital, keeps
  French spaced guillemets with their sentence, reads „“ „” ‚‘ «» ‹› 「」『』 as quotes, keeps
  ZWNJ/ZWJ and the Hebrew maqaf inside words, and drops bidi controls and tatweel from word keys.
- Narrative Graph closes « only with », ‹ with ›, 「 with 」, 『 with 』, and ‚ with ‘ or ’.
- Offsets stay in logical order; Node and LSP surfaces report UTF-16 units.

## Part-of-speech tags

The `pos` feature tags English only (rule-based, `Approximate`; conventions and accuracy in
`docs/ARCHITECTURE.md`). Spanish, Portuguese, Italian, German, French, Chinese and every other
language return `Unsupported`, never English tags: a built-in tagger needs a lexicon the crate can
embed, and the treebanks above are CC BY-SA or LGPL-LR, or ship as separate `ud` models by the
2026-12-17 decision. With the `ud` feature, `pos::tag_with_model(text, &model)` tags German,
Spanish, French, Italian and Portuguese from a downloaded model (UPOS F1 92.8 to 97.7 on held-out
test sets with the model's own tokenization; table in `docs/ARCHITECTURE.md`). Chinese has no model.

## Dialogue rules

- A dash turn's tag may follow a comma ("— Non voglio, disse Elena."). It is a tag when the verb is
  followed by a capitalized word, a subject pronoun, a determiner ("disse la madre"), an enclitic
  ("respondeu-lhe Helena") or the end of the clause; "— Lo so, disse che veniva" stays speech.
- After a turn's tag, Spanish, Portuguese and Italian need a new dash to resume speech, so "Poi
  uscì." after "disse Elena." is narration. French resumes speech after an incise without one
  ("— Bon, dit Marc. On y va ?"), so its turn runs to the end of the paragraph.
- Outside English a pronoun in a tag ("disse ela", "dit-elle", "sagte sie") names the speaker once
  coreference resolves it; an unresolved pronoun names no one. English pronoun tags go to the resolver.
- BluePencil orients « » ‹ › by what stands on each side: »Hallo« (German, Danish) and »Hej» (Swedish)
  open on the left, and a mark spaced on both sides keeps the French reading.
- BluePencil's echoes drop a leading stop word elided before an apostrophe (French l', d', qu';
  Italian dell', nell', un') when the language has a bundled Snowball list. Italian quest' and
  quell' are not in that list, so they stay part of the word. English never strips (I'd is one word).
- Fountain: a single period before a letter or digit forces a scene heading in any language, as
  fountain.io/syntax specifies; ". " and "..." no longer do. Unforced headings are recognized only by
  the English prefixes INT, EXT, EST, INT./EXT, INT/EXT and I/E, the only ones the spec lists.

- A dash turn also opens inside a sentence, after a colon or at a line start ("decía:\n—No
  volveré"), and a dash that ends its line closes the turn before it (Italian "— Vieni! —").
  `speech_spans(text, opts)` returns the speech ranges these rules find.

## Grammatical analysis

Decided 2026-12-17:

- **Licenses.** Parser weights and their training data must allow commercial use: no NC or ND terms.
  CC BY-SA data may carry share-alike terms onto a model trained on it; that matters only for a
  closed-source distribution of the model file, not for the parses it produces.
- **Who parses.** Narrative Graph owns the parser: a pure-Rust Universal Dependencies tagger,
  lemmatizer and dependency parser behind a cargo feature, trained by its own tool on the
  treebanks below. Model files ship separately from the crate and are passed in by the caller
  (StoryLogic bundles or downloads them; Lens and BluePencil pass them through). Callers can still
  supply their own parses. Reasons: Lens consumes upstream extraction rather than running models,
  CLI users need parses without StoryLogic, a pure-Rust model has no Python or ONNX dependency and
  builds for wasm, and no published parser was found whose weights and training data both pass the
  license rule (UDPipe 1 and 2 models are CC BY-NC-SA; Italian models trained on ISDT, VIT,
  PoSTWITA or ParTUT inherit NC terms).
- **Adapter.** UD hangs adpositions and copulas off the noun or predicate (`obl` + `case`, `cop`);
  the adapter restructures them for the extractor, and each pack supplies the cue words the
  extractor reads (causal and temporal markers, locative prepositions, negators, relative words).
  `UnsupportedSyntaxLanguage` lifts per language once its cue words exist and gold-tree tests pass.

Implementation (`ud` feature, `src/ud/`): learned tokenizer with multiword tokens, lexicon and
suffix-rule lemmatizer, averaged-perceptron tagger for UPOS and eight feature categories,
arc-hybrid parser trained with a dynamic oracle, and a post-hoc arc labeler. Weights are stored as
one signed byte per class with a per-row scale, rows in strictly increasing order of feature key
(the reader refuses any other order). `narrative-graph-ud train|evaluate|parse` trains and
scores models.

Scores of the v2 models (format `VERSION` 2, trained on train+dev) on UD r2.19 test sets with gold
tokenization (feats = the eight predicted categories; LAS ignores subtypes, as in CoNLL 2018), and
token F1 from the sentence text. The v1 models (format 1) scored 0.5 to 1.4 LAS lower on each set:

| Model | Test set | UPOS | Feats | Lemma | UAS | LAS | Tokens F1 | Size |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| fr (GSD, Sequoia, Rhapsodie, ParisStories) | GSD | 97.5 | 97.2 | 98.0 | 87.9 | 84.8 | 99.4 | 44.5 MB |
| | Sequoia | 98.2 | 95.7 | 98.1 | 89.5 | 86.4 | 99.3 | |
| de (GSD) | GSD | 94.8 | 83.1 | 96.3 | 79.3 | 74.1 | 97.9 | 42.1 MB |
| es (AnCora, GSD) | AnCora | 97.9 | 97.4 | 98.7 | 86.6 | 82.5 | 99.9 | 71.7 MB |
| | GSD | 95.6 | 95.9 | 96.5 | 85.1 | 80.1 | 99.8 | |
| pt (Bosque, GSD, PetroGold, Porttinari, DANTEStocks) | Bosque | 95.5 | 84.5 | 97.7 | 85.5 | 80.5 | 99.7 | 77.6 MB |
| | Porttinari | 97.0 | 86.0 | 98.6 | 88.0 | 83.4 | 99.7 | |
| it (MarkIT, TWITTIRO, ParlaMint, Old) | MarkIT | 94.2 | 87.8 | 85.9 | 77.3 | 70.8 | 99.9 | 30.6 MB |
| | Valico (not trained on) | 93.8 | 85.4 | 86.4 | 81.4 | 74.0 | 99.7 | |

German HDT (CC BY-SA 4.0, 153k training sentences) was tried and rejected 2026-12-17: GSD + HDT scored GSD LAS 73.7 (+0.4), UPOS 95.2 (+0.7), feats
68.4 (-14.1; HDT annotates noun features differently), HDT LAS 88.9, model 157 MB (93 MB zstd).
On the novels it left the narrator results unchanged and found 106/242 planted German doublings
against 161/251 with GSD alone. Italian lemmas and parses are weakest, as its data predicted.

Size (measured 2026-12-17): the `ud` code adds 155 KB to the stripped Lens CLI (10.70 -> 10.86 MB)
and 89 KB of source to the crate. Models are not bundled; zstd -10 download / on disk (v2): it
15/31 MB, fr 23/44, de 23/42, es 42/72, pt 46/78 (v1: it 11/25, fr 18/37, de 20/37, es 33/59, pt 37/65). English needs no model.

Hosting (decided 2026-12-17): public Hugging Face repo `Writerslogic/narrative-graph-ud`, revision
`b0dc2dc9cb0b67d789c6b96b24b43642c0914ed8` (v2, format `VERSION` 2; `46596d8` holds the v1 files,
which current builds reject), files `{de,es,fr,it,pt}.ngud` (sizes and SHA-256 in its
model card; license CC BY-SA 4.0, French also
trained on LGPL-LR Sequoia). Pin downloads to
`https://huggingface.co/Writerslogic/narrative-graph-ud/resolve/<revision>/<language>.ngud`; an
anonymous download of v2 `it.ngud` matched its SHA-256 and scored Valico LAS 74.03 as trained.


Training treebanks (UD `README.md` metadata, read 2026-12-17; sentences in brackets):

| Language | Usable | Excluded (NC/ND) |
| --- | --- | --- |
| French | GSD CC BY-SA 4.0 [16,342]; Sequoia LGPL-LR [3,099]; Rhapsodie CC BY-SA 4.0 [3,209]; ParisStories CC BY-SA 4.0 [2,776]; FQB LGPL-LR [2,289] | ParTUT |
| German | GSD CC BY-SA 4.0 [15,589]; HDT CC BY-SA 4.0 [189,928] | LIT |
| Spanish | AnCora CC BY 4.0 [17,662]; GSD CC BY-SA 4.0 [16,013] | |
| Portuguese | Bosque CC BY-SA 4.0 [9,357]; GSD CC BY-SA 4.0 [12,020]; PetroGold CC BY-SA 4.0 [8,946]; Porttinari CC BY 4.0 [8,418]; DANTEStocks CC BY 4.0 [4,042] | CINTIL (NC-ND) |
| Italian | MarkIT CC BY 4.0 [1,292]; TWITTIRO CC BY-SA 4.0 [1,424]; ParlaMint CC BY-SA 4.0 [701]; Valico CC BY-SA 4.0 [398]; Old CC BY-SA 4.0 [3,419] | ISDT, VIT, ParTUT, PoSTWITA |
| Chinese | GSD, GSDSimp CC BY-SA 4.0 [4,997] | |

Italian has about 3,800 modern sentences, none literary (tweets, parliament, learner essays, web),
plus Old Italian: expect it to be the weakest model.

## Open

- Narrative Graph reads only real dashes for dash dialogue; text typed with `--` gets no speech.
- Italian tagging: a commercially usable morphological lexicon (Morph-it! is CC BY-SA 2.0 and
  LGPL; verify) as tagger features would fix the out-of-vocabulary errors above.

- Bare given names carry no gender in any language (English included: "Zorvane came in. 'No,' she
  said." names no one), so a pronoun tag after an untitled name stays unattributed. A per-language
  given-name list needs a cited, commercially usable source (national statistics name files).
- A tag whose pronoun precedes the verb after a comma ("— No, gli disse Elena.") is not split: the
  packs list no clitic pronouns. A role noun as subject ("disse la madre") ends the turn but names
  no speaker.
- A French turn that resumes after an incise reports one spoken span that covers the tag.
- Lens rules that need Narrative Graph extraction stay English-only until the packs are measured
  on real prose against a written acceptance bar.
- DOCX/HTML `lang` attributes are not read on import; the document carries one language.

## Section labels

From polyglossia's gloss files, commit `07647fa747ab7002c73209cedbc174239308690b`
(<https://github.com/reutenauer/polyglossia/tree/07647fa747ab7002c73209cedbc174239308690b/tex>).
Use these for each pack's `section_words`; add words only from a cited source.

| Language | Chapter | Part | Preface | Appendix |
| --- | --- | --- | --- | --- |
| Spanish | Capítulo | Parte | Prefacio | Apéndice |
| French | Chapitre | Partie | Préface | Annexe |
| German | Kapitel | Teil | Vorwort | Anhang |
| Portuguese | Capítulo | Parte | Prefácio | Apêndice |
| Italian | Capitolo | Parte | Prefazione | Appendice |
| Dutch | Hoofdstuk | Deel | Voorwoord | Bijlage |
| Swedish | Kapitel | Del | Förord | Bilaga |
| Polish | Rozdział | Część | Przedmowa | Dodatek |
| Russian | Глава | Часть | Предисловие | Приложение |
| Turkish | Bölüm | Kısım | Önsöz | Ek |
| Indonesian (malay gloss) | Bab | Bagian | Pendahuluan | Lampiran |
| Hindi | अध्याय | खण्ड | प्रस्तावना | परिशिष्ट |
| Hebrew | פרק | חלק | מבוא | נספח |
| Arabic | باب | القسم | مدخل | الملاحق |
| Persian | فصل | بخش | پیشگفتار | پیوست |
| Chinese | 第 N 章 | 第 N 部分 | 前言 | 附录 / 附錄 |
| Japanese | 第 N 章 | 第 N 部 | 端書き | 付録 |
| Korean | 제 N 장 | 제 N 편 | | 부록 |

## Not owned by these engines

IME composition, caret and selection rendering, vertical layout, running headers, compiled
chapter labels and numbering, and EPUB/DOCX `lang` output belong to StoryLogic's editor and
export (and scrivener-mcp's EPUB export). The engines supply UTF-16 offsets and language tags.
