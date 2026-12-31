# Evaluation

## Predicate and causal evidence

Build the Graph CLI with `cargo build --release --features cli`. Build the
frozen Narrative Lens revision and its locked dependencies with
`cargo build --locked --release --features node-api --lib` in its checkout.
Copy the resulting shared library to a file with the `.node` suffix and set
`NAPI_RS_NATIVE_LIBRARY_PATH` to its absolute path. These commands take
the pinned Nonlinear Narrative Benchmark `dataset/movies_anon` directory
and a LitBank `events/brat` directory. Select the admitted works before
running either command.

```sh
# Run from the Narrative Lens checkout for stock prose and assisted gold.
node scripts/evaluate_reasoning.mjs "$NONLINEAR_JSON_DIR" "$LITBANK_BRAT_DIR"

# Run from the Narrative Graph checkout for candidate extraction and replay.
node tests/corpus/tools/evaluate_evidence.mjs target/release/narrative-graph \
    "$LENS_CHECKOUT/index.mjs" "$NONLINEAR_JSON_DIR" "$LITBANK_BRAT_DIR"
```

The candidate replay extracts the text in discourse order. It uses the original
Lens session annotation API with source-verified UTF-16 offsets. Threads use
anchor IDs or the normalized source content for communication, knowledge,
belief and intention. The original reasoning and dependency rules apply to
both stock and candidate inputs. The script reports extractor causal
links, links established by Lens, and textual or knowledge explanations from
Lens. Candidate replay excludes the incumbent observations. Only the scoring
step uses the withheld causal edges. Reported, hypothetical and modal clauses
remain in the Graph output and are omitted from actual-cause replay. Exact
cause links within one passage are counted in mapping diagnostics because the
benchmark scores links between passages.

LitBank localization counts gold realis triggers contained in a predicted
predicate range, with one match per gold trigger. The script reports all
candidate triggers, positive predicates asserted as actual, and the subset
with a participant role or resolved participant. These are localization proxies. LitBank
does not label argument accuracy or provide negative and modal factuality labels
for this protocol. The nonlinear task uses prose plot descriptions and supplies
gold states and chronology only to its assisted condition. Previously exposed
works provide development evidence. Release claims need a sealed work-disjoint
cohort with independently adjudicated roles, factuality and evidence usefulness.

An optional fifth argument accepts an incumbent executable that reads prose on
stdin and writes the old document JSON. The harness compares all legacy fields
and reports aggregate dialogue differences separately.

The replay substitutes gold chronology with candidate evidence still in place,
then evaluates gold results, gold prerequisites with those results, and gold
prerequisites and results with gold chronology. Gold causal edges are used for
scoring in each condition.

ProppLearner contains 15 complete English translations of folktales with dual
annotation and adjudication. Download `archive.zip` and run the following
after freezing the candidate. The evaluator checks the archive digest and prints
pooled counts. [ProppLearner corpus](https://hdl.handle.net/1721.1/100054)

```sh
uv run --no-project python tests/corpus/tools/evaluate_propplearner.py \
    target/release/narrative-graph "$PROPPLEARNER_ZIP" "$INCUMBENT_BINARY"
```

This condition scores exact single-token TimeML event heads. It measures
negation and the presence of modal signals among localized heads with
unambiguous labels. Core PropBank arguments measure boundary recovery because
the numbered roles depend on the annotated frame. Contiguous location and time
adjuncts also measure role agreement. Tree heights count from terminal POS
nodes. Exact and overlapping argument counts each use one-to-one matching.
The scorer reports skipped gold heads and
arguments. The annotation layers cover polarity and modal signals. Inferred
beliefs, distinctions between modal forces, and causal reasoning require
separate measurements.

The fourteen public BRAT parts linked by the [CaTeRS corpus page](https://www.cs.rochester.edu/nlp/rocstories/CaTeRS/)
contain 280 five-sentence stories. Supply the corresponding `.txt` and `.ann`
files to the following evaluation.

```sh
uv run --no-project python tests/corpus/tools/evaluate_caters.py \
    target/release/narrative-graph "$CATERS_BRAT_DIR"
```

The scorer matches predicate anchors to gold event spans, taking exact matches
first and then unambiguous overlaps. It compares directed extraction links
with the `CAUSE_BEFORE` and `CAUSE_OVERLAPS` edges. CaTeRS annotates causal
relations recoverable by inference as well as those stated explicitly. Its
recall measures coverage of the broader gold set.

### Frozen 0.4.0 candidate

The candidate binary had SHA-256
`76647733cde536ecaef249bf0bdda8ba398eed7606801b8342b7ba3486fe0bd2`.
The local experiment inventory contained no earlier use of ProppLearner or
CaTeRS. Both were scored after freezing the candidate. LitBank and the
Nonlinear Narrative Benchmark are development evidence.

| Evaluation | Result |
| --- | --- |
| ProppLearner exact event heads | 1,340 of 2,866 found, against zero for `382129b`. Precision 72.71%, recall 46.76%, F1 56.91%. |
| ProppLearner arguments | 2,136 of 7,073 exact spans and 2,826 overlapping spans under the corrected scorer. Of the 3,280 arguments with a localized predicate, 65.12% matched exactly and 86.16% overlapped. |
| ProppLearner typed adjuncts | 0 exact and 36 overlapping matches for 274 location arguments. 9 exact and 13 overlapping matches for 490 time arguments. |
| ProppLearner status | 58 of 127 gold negated heads and 48 of 111 heads with modal signals recovered end to end. Among localized gold negated heads, 58 of 64 carried a denial. The detector predicted a modal signal for 98 localized heads, 48 with a gold signal. |
| CaTeRS explicit links against annotated causality | 5 of 225 aligned edges recovered on 280 stories, with 25 predictions. Precision 20%, recall 2.22%. Both event endpoints were localized for 85 gold edges. CaTeRS includes inferred causal links. |
| LitBank realis triggers | 2,139 of 7,849 found, compared with two stock triggers. Precision 31.35%, recall 27.25%, F1 29.16%. Of the gold heads, 512 had a localized predicate with a resolved participant. |
| Frozen Lens cross-passage causes | 0 of 1,310 for stock extraction and for candidate replay. Gold states and chronology recovered 1,233, with 177 false positives. |
| Legacy fields and attribution | All 182 development documents had identical legacy outputs, including dialogue, with the candidate and `382129b`. A new attribution gain or previously qualified fold result has no supporting measurement. |

The Lens adapter aligned 2,309 of 2,311 propositions to one scene and
omitted 324 propositions without a supported mapping. Graph extracted eight
explicit causes within scenes. Five could be submitted to the frozen
reasoner, which established one. Graph extracted zero cross-scene causes on
this cohort. The gold-assisted result also benefits from chronology unavailable
to the raw-prose runs. The scene-level causal gate, role accuracy, and
end-to-end factuality require further evaluation before release.

For incumbent CLI comparisons, build a detached `382129b` checkout with only
the candidate's `src/bin/main.rs` copied in. That file exposes the document
JSON command and leaves the incumbent extraction code in place.

### Document cost

For a 737,948-byte public snapshot already in `tests/corpus`, optimized
`analyze_document` took a median of 94 ms at `382129b` and 120 ms for this
candidate. Three paired trials each took the median of nine calls after one
warmup. Compile both libraries with
`rustc --edition=2021 -O --crate-name narrative_graph --crate-type rlib src/lib.rs`
and time `analyze_document` with `std::time::Instant`, passing the same
loaded `tests/corpus/1342.txt` string and `Options::default()` to each.
Keep file I/O and compilation outside the timed calls. Revision cache hits
still return the cached chapter without reparsing. Performance on edited
chapter workloads needs a separate budget.

## Dependency-guided event records

The primary outcome is exact recovery from raw narrative prose of a
single-token event head, its complete set of annotated contiguous core
argument boundaries, and its TimeML polarity and modal-signal labels. The
ProppLearner denominator contains 2,623 records with all these fields across
15 works. Unmatched predictions count against precision. Core PropBank role
numbers are frame-specific, so the score compares the annotated argument
boundaries. The corpus independently adjudicated its annotation layers.
Full semantic role, source attribution and temporal applicability for each
record require additional labels.
[ProppLearner annotations](https://academic.oup.com/dsh/article/32/2/284/2957394)

The decoder tests three uses of the same predicted dependency forest.
Independent decoding takes local arguments and direct stance signals. Shared
decoding adds dependency-governed scope and explicit relations. Joint decoding
resolves shared subjects and controllers, checks reporting scope, and
reconciles compatible native evidence at the same predicate anchor. The work
ablation extracts each paragraph independently and qualifies its identities
by passage. Bounded syntax parses paragraph windows while Graph still
resolves evidence over the work.

The 0.7.2 development replay against its exact 0.7.1 parent found no aggregate
change from the identity-input and causal-cue patch: joint exact-record F1 was
38.06%, linked-argument identity-pair F1 was 25.49%, and CaTeRS causal
matches were 6 of 225. The frozen Narrative Lens replay still found no
cross-scene causal links. These are development results; an untouched
work-disjoint cohort was unavailable for release-level extraction claims.

On the 82-work Nonlinear development cohort, the 0.7.2 CLI emitted eight
explicit cause links, all within one passage; none of the 1,414 passages
began with a supported consequence cue. Graph mention IDs appeared in both
passages of 682 of 1,310 annotated cause pairs, and proposition argument IDs
in both passages of 336 pairs. Shared identity alone does not establish a
cause. Of 45 extracted state changes, 19 grounded the affected participant to
an entity ID, and two had an earlier state assertion for that same ID. Only
six state changes named a source state, and none matched a state-assertion
surface form in another passage. The surface match is a proxy, not a test of
semantic state compatibility. The aggregate diagnostic is
`tests/corpus/tools/evaluate_nonlinear_graph.mjs`.

| ProppLearner condition | Exact records F1 | Event-head F1 | Core-boundary F1 | Linked-argument identity-pair F1 |
| --- | ---: | ---: | ---: | ---: |
| Frozen temporal candidate | 21.23% | 58.04% | 40.39% | 3.72% |
| Current native reader | 21.23% | 58.04% | 40.39% | 3.72% |
| Independent syntax | 29.21% | 87.50% | 62.33% | 7.69% |
| Shared syntax and scope | 28.72% | 87.50% | 62.33% | 7.72% |
| Joint decoding | 38.26% | 87.20% | 67.94% | 8.11% |
| Independent paragraph extraction | 38.96% | 87.22% | 68.33% | 1.53% |
| Joint decoding with bounded syntax | 38.98% | 87.20% | 68.37% | 8.11% |

Joint decoding found 1,106 exact records, up from 476. The paired
10,000-resample work bootstrap gives a 95% interval of +13.8 to +20.3
percentage points over the frozen candidate. Independent decoding found 841
exact records. The coreference measurement compares membership pairs among
exactly aligned gold argument mentions. On this measure, using the work for
identity grounding has a larger effect than expanding the parser window.

The larger spaCy English medium model reached 38.51% exact record F1 with
the same joint decoder. The small model reached 38.26% on whole-work syntax
and 38.98% on bounded syntax. The score provides little evidence for a larger
model on this task. On one separately annotated MASC fiction work, the exact
core-boundary record score rose from 8.99% to 15.79%. This transfer check
scores all 61 qualified PropBank predicates and excludes unmatched predictions
outside that annotated predicate set.
[MASC PropBank release](https://anc.org/data/masc/downloads/data-download/)

### Alternatives and coverage

A regularized scorer ranks complete argument alternatives that agree with
the selected predicate and its stance. It trains on 14 tales and scores the
remaining tale, then rotates the held-out work. It uses decoder agreement and
source features. Gold boundaries determine evaluation labels after extraction.
Author identities were unavailable for this folktale experiment.

| Fixed confidence threshold | Coverage | Precision | Recall | Exact record F1 |
| --- | ---: | ---: | ---: | ---: |
| 0 | 100% | 36.47% | 43.92% | 39.85% |
| 0.10 | 97.94% | 37.20% | 43.88% | 40.27% |
| 0.25 | 75.47% | 44.59% | 40.53% | 42.46% |
| 0.50 | 7.44% | 58.30% | 5.22% | 9.59% |

Coverage is relative to all scorable candidates at threshold zero. The
0.25 operating point gives +3.5 to +4.9 record F1 points over joint decoding
under the paired work bootstrap. Its threshold is a research operating
point. Deployment requires calibration on unseen author-disjoint works.
The experiment retains the decoder's stance when ranking boundary
alternatives. The held-out Brier score was 0.206 and ten-bin expected
calibration error was 0.051.

### External comparisons and causal failure analysis

| Protocol | Observed result |
| --- | --- |
| LitBank raw exact realis heads on 100 texts | BookNLP Big reached 83.89% F1. The first joint candidate reached 40.31% and its frozen Graph baseline reached 29.96%. BookNLP's release checkpoint was trained on LitBank annotations. |
| BookNLP transfer to ProppLearner | The released BookNLP detector reached 70.58% exact head F1. The first joint candidate reached 86.97%. BookNLP targets realis while ProppLearner also annotates other event mentions, which limits this transfer comparison. Gating the independent argument decoder on BookNLP triggers reached 23.63% exact record F1. |
| ModernBookNLP LitBank quotation scorer | Replaying the released Joint predictions yielded 77.39 pooled CoNLL F1. Graph yielded 25.03 with its dialogue output and 26.05 with proposition-level attribution for unassigned turns, scored on the same prepared text. |
| Narrative model on the ModernBookNLP quotation scorer, LitBank holdout | One run on the 20 works in both the narrative-lens final holdout and ModernBookNLP's evaluation set (363 gold quotes). `NarrativeModel` v2 scored 53.37 pooled CoNLL F1: 29 quotes had no matching quotation and 102 had no speaker in the window. Joint, run locally, scored 81.18 on the same works and reproduced 77.39 on all 89. Inputs were the prepared tokenized text, with quotations taken between double quotes. Script: `tests/corpus/tools/evaluate_narrative_model_attribution.py`. |
| Narrative model speaker recall, LitBank development works | On the 70 development works in ModernBookNLP's evaluation set (1,208 gold quotes), taking quotations from `narrative_model::quotations` and filling out-of-window speakers raised pooled CoNLL F1 from 61.87 to 73.09. Missed quotations fell from 210 to 134 and quotations without a speaker from 244 to 12. The remaining misses are mostly space-separated straight single quotes and dash-introduced speech. The holdout has not been rescored. |
| LitBank named entities | The standalone NER fine-tune reached 0.864 F1 and the narrative model's entity head 0.822, under different author-disjoint fold assignments. The entity head replaces the fine-tune, which is not hosted. |
| BOOKCOREF full-book gold | Official archived Longdoc predictions scored 67.05 CoNLL F1, Maverick XL 61.02, and BookNLP 42.22. Graph scored 25.03 on text reconstructed from the released word tokens. The Graph condition uses prepared word spacing. |
| CaTeRS raw stories | Joint decoding localized 2,095 of 2,272 event spans with exact-first matching, versus 1,429 for the frozen candidate. It recovered 6 of 225 scoreable causal edges with 26 predictions, versus 5 with 25. It recovered 24 of 1,963 scoreable temporal edges. The gold includes implicit relations. |

[BookNLP](https://github.com/booknlp/booknlp) · [LitBank events](https://aclanthology.org/P19-1353/) · [ModernBookNLP](https://github.com/gasmichel/ModernBookNLP_QA) · [CaTeRS](https://aclanthology.org/W16-1007/)

### Raw fiction quotation attribution, development only (2026-12-23)

The raw English fiction development set has 70 works with predictions from
both systems, 58 authors and 2,867 quotes with a known speaker. It includes
automatic quotation detection and automatic casts. Correct and wrong count
speaker attribution separately from abstention; false detections are predicted
quote spans outside the annotated speech. The 95% intervals resample authors
in pairs and report the difference in correct attribution points from Joint.

| Tier | Correct | Difference from Joint | Wrong | Unnamed | Abstained | Missed | False detections |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ModernBookNLP Joint, evaluation only | 2,477 (86.40%) | Reference | 372 | 1 | 0 | 17 | 350 |
| Frozen Graph r16 | 2,191 (76.42%) | −9.98 [−14.53, −6.02] | 432 | 0 | 180 | 64 | 85 |
| Ettin 17m Arm A plus Graph | 2,176 (75.90%) | −10.50 [−14.63, −6.54] | 503 | 0 | 124 | 64 | 85 |
| Ettin 17m Arm B plus Graph | 2,173 (75.79%) | −10.60 [−14.90, −6.54] | 469 | 0 | 161 | 64 | 85 |
| Frozen Graph r16 plus optional local Qwen3.5-9B reader | 2,578 (89.92%) | +3.52 [+0.08, +7.57] | 227 | 0 | 46 | 16 | 339 |

The five-fold pilot trained on authors excluded from each validation fold.
The reader intervals use 10,000 paired resamples with a fixed Python hash seed.
Its preregistered fusion gate required more correct attributions than Graph,
no more wrong ones, and a positive paired author interval. Both arms gained
correct answers on that pilot but increased wrong answers, so the larger
training run was cancelled. The optional reader uses a fixed rule: keep a
Graph speaker at confidence at least 0.85 and use the local reader for the
remaining detected quotes. Its quote prompts were rerun against the frozen
Graph r16 spans. The optional pipeline passes exact source spans from the
local reader to the same reconciliation API in Rust, Node and the CLI.
These development figures establish the candidate for the untouched
evaluation.
The [Ettin pretraining card](https://huggingface.co/datasets/jhu-clsp/ettin-pretraining-data)
lists DCLM among its sources; the [DCLM-Baseline card](https://huggingface.co/datasets/mlfoundations/dclm-baseline-1.0)
marks that dataset intended for research use only. No Ettin checkpoint is
distributed with Narrative Graph.

### Who speaks a line, development only (2026-12-27)

The whole program without a reader, against 0.9.1, on the labelled lines of 1,714
training passages. The speaker and listener trees were fitted five times, each time
without a fifth of the authors, and every line is answered by the trees that never saw
its author. Most labels are machine-assisted. Intervals resample authors.

| Lines | Number | Right in 0.9.1 | Right now | Difference | Wrong in 0.9.1 | Wrong now | Difference |
|---|---:|---:|---:|---:|---:|---:|---:|
| All | 82,392 | 78.81% | 81.62% | +2.80 [+2.39, +3.18] | 13.73% | 11.65% | −2.09 [−2.39, −1.74] |
| Without a speech tag | 56,079 | 69.88% | 74.00% | +4.12 [+3.59, +4.69] | 19.17% | 16.10% | −3.07 [−3.46, −2.69] |
| Passages of 20 novels | 33,176 | 80.03% | 82.80% | +2.77 [+1.89, +3.39] | 13.40% | 11.21% | −2.19 [−2.64, −1.52] |
| Passages of other books | 49,216 | 77.99% | 80.82% | +2.82 [+2.41, +3.27] | 13.96% | 11.94% | −2.02 [−2.40, −1.68] |

The changes were chosen on these lines, so the table is a development result. On 190
passages used to compare whole systems, 7,577 turns, the trees had not seen the authors
either, except for [eight of them](#graph-with-the-dialogue-model-development-only-2026-12-28).
Characters are matched to the answer key by their names only, which costs Joint
about six points (see the blind test of 2026-12-27):

| System | Right | Wrong |
|---|---:|---:|
| Graph 0.9.1 alone | 74.61% | 16.31% |
| Graph 0.10.0 alone | 76.71% | 14.76% |
| Graph with an earlier network, not distributed | 78.51% | 14.27% |
| ModernBookNLP Joint, evaluation only | 80.24% | 16.63% |

The answers of two passages in the key were corrected afterwards, which gives Joint 80.30%
and 16.58% on the 190.

Graph 0.10.0 alone names 3.54 points fewer speakers than Joint [−5.74, −1.14]. The last
step of this work, the clues about whom the narration follows, gained 0.69 points on the
training lines [+0.51, +0.87] but nothing clear on these passages (+0.13 right
[−0.42, +0.70], +0.44 wrong [−0.21, +1.14]).

That earlier network reads the passage with a 32-million-weight encoder and joins its
chances with the trees'. Over Graph alone it names 1.81 points more speakers rightly
[+1.17, +2.49] and 0.49 points fewer wrongly [−1.24, +0.22]. On 20,273 lines of authors it
never saw it also raises right listeners from 79.68% to 82.14% [+2.00, +3.17]. A chapter
of 2,700 words took 4.9 s on 6 threads and 2.7 s on 8, with 0.5 to 0.7 GB of memory. It is
fitted on an Ettin checkpoint and is not distributed.

### Graph with the dialogue model, development only (2026-12-28)

The dialogue model is a DeBERTa-v3-xsmall encoder with 72 million weights, most of them its word
list, trained on labelled fiction and joined with the speaker trees. The published file stores the
weights in 8 bits: 82 MB instead of 223 MB. How much the network counts and the bar for naming a
speaker were set on training authors.

It is measured on 182 passages by 173 authors, 7,159 turns. These are the 190 development
passages of the other sections without eight whose authors are also in the training data: four
from one book and four others, listed under another name in our records and found on
2026-12-28. Neither the network nor the trees saw any author of the 182. Characters are matched
by their names only.

| System | Right | Wrong |
|---|---:|---:|
| Graph alone, 0.10.0 | 76.85% | 14.78% |
| Graph alone now, without its guesses | 79.82% | 12.92% |
| Graph alone now | 80.86% | 14.68% |
| Graph with the dialogue model, as published | 86.66% | 10.25% |
| Graph with the dialogue model, full weights | 86.69% | 10.24% |
| ModernBookNLP Joint, evaluation only | 80.53% | 16.27% |

Over Graph alone the published network names 5.80 points more speakers rightly [+4.69, +6.92] and
4.43 points fewer wrongly [−5.45, −3.43]. Over Joint the differences are +6.13 [+3.60, +8.89] and
−6.02 [−8.55, −3.73]. Graph alone and Joint cannot be told apart: +0.34 [−2.30, +3.00] right and
−1.59 [−4.20, +0.79] wrong. Matching by names costs Joint more than Graph. With characters matched by
the places where the text mentions them, an earlier network of the same design was right on
88.48% and Joint on 81.69% of 6,735 lines in 120 of these passages. With every character of
either system that still had no match taken for its likeliest person, it was 89.86% and 86.09%
(+3.77 [+1.61, +6.19]).

The passages have been scored many times while Graph was improved, so this is a development
result. On unseen passages the lead over Joint did not hold: see
[the blind test](#blind-test-without-a-reader-2026-12-28).

Time for ten passages of about 1,900 words each, 6 threads on an otherwise idle 22-core
processor: Graph with the published network took 21 s for all of them as one text, with 1.1 GB of
memory. The full weights took 19 to 20 s and 0.9 GB, and 31 s when started anew for every passage.
Joint took 126 s in one process, 109 s of it after loading. Graph alone took 0.2 s, started anew for
every passage.

#### Guesses and two possible speakers

Graph alone used to name nobody whose chance is below 0.35. From 0.28 on it now gives the likeliest
person as a guess. Both bars were set on 82,392 lines, each answered by trees that never saw its
author: 1,612 guesses, 39.7% of them right, and 2,768 lines left open. Just below 0.28 only 29%
would be right. On the 182 passages:

| | Graph alone | With the dialogue model |
|---|---:|---:|
| Speakers with a confidence below 0.35 | 201 | 96 |
| Of them right | 37.3% | 43.8% |
| Turns with two possible speakers | 14.6% | 13.3% |
| Of them, the first right | 55.5% | 68.4% |
| Of them, one of the two right | 74.9% | 83.5% |
| All turns, the right speaker named or among the two | 83.7% | 88.7% |

A second name never counts as right in the comparisons with other systems. Only the last two rows
use it.

### Published benchmarks without a reader (2026-12-28)

Graph alone, and with the dialogue model where that model never saw the author. The speaker trees of the
release were fitted on fiction that includes some of these books, so every book was read here with trees
fitted without its author. Nothing was tuned on either set. The rules, the files and the comparisons were fixed before the first run. Both are
**behind ModernBookNLP**.

**[Project Dialogism Novel Corpus](https://github.com/Priya22/project-dialogism-novel-corpus)**, with
the quotations and the character lists given, as published results are. A quotation without an
answer counts as wrong. The figures are the share right among quotations of the five main
speakers of each novel: mean and standard deviation over the five published test folds.

| System | Main speakers |
|---|---:|
| ModernBookNLP Joint, as published | 94.5 ± 2.4 |
| ModernBookNLP Direct, as published | 92.6 |
| Llama-3-8b, as published | 89.8 |
| Graph alone, 22 novels | 83.8 ± 6.5 |

Graph alone is right on 92.3% of quotations with a speech tag that names the speaker, 81.6% of those
with a pronoun or a description, and 78.6% of those without a tag. Over all speakers it is
80.5% of 35,760 quotations. The 22 novels take it 6 s.

The dialogue model was trained on fiction by some of these authors, so there is no figure with it for the
22 novels. On eight novels by four authors it had not seen:

| Eight novels, all quotations together | Main speakers | All speakers |
|---|---:|---:|
| Graph alone | 83.5% | 79.7% |
| With the dialogue model, first run | 81.9% | 80.2% |
| With the dialogue model, after the repair | 86.3% | 83.2% |

The first run gave most lines of the storyteller of *The Gambler* to one other person, 57.6% right
instead of 91.6%. The cause was found and repaired on training texts, without reading the novel, and
the novel then came to 94.8%. The rules written beforehand allowed only the repair of a crash or of an unused
character list, so this went further than planned. The first run is the result of the test. The last row
is the released code, and its gain comes from that one novel: the other seven read the same.

**[LitBank](https://github.com/dbamman/litbank)**, from raw text, CoNLL F1 of the quotations grouped by
speaker. 95% intervals resample authors.

| System | 77 works | 21 works by authors the dialogue model had not seen |
|---|---:|---:|
| ModernBookNLP Joint | 77.4 | 80.3 |
| Graph with the dialogue model | | 69.4 |
| Graph alone | 64.1 | 63.1 |
| Graph alone − Joint | [−18.7, −6.9] | [−22.0, −13.4] |
| Graph with the dialogue model − Joint | | [−15.1, −7.8] |

### Who a line is spoken to, development only (2026-12-26)

The listener trees were fitted again on the same labelled passages as the speaker
trees, random cuts of them down to 250 bytes, and whole novels. A second set of trees
reads each line again with nine more clues: how likely each person is to say this line
and the two on either side, and to be the one spoken to in those two on either side.
Every line below is scored by trees that never saw its author, on speakers the program
found itself. The labels are machine-assisted. The first row was held back while the
setting of the first set was chosen, but has been scored several times since, so this
is a development result, not a blind test.

| Text | Lines | Authors | Right in 0.9.1 | Right now | Wrong in 0.9.1 | Wrong now | Right at 0.85 or more, 0.9.1 | Now |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Passages of about 10 KB | 41,206 | 746 | 59.25% | 68.96% | 13.74% | 13.59% | 92.66% | 93.42% |
| Cuts of 250 bytes to 5 KB | 18,697 | 734 | 52.30% | 60.31% | 13.25% | 13.82% | 92.52% | 92.86% |
| Whole novels | 31,848 | 14 | 70.23% | 73.95% | 12.74% | 12.44% | 93.37% | 93.62% |

On the passages the gain is 9.71 points, with a 95% interval over authors of 8.68 to
10.80. The second set of trees accounts for 0.29 of it over all 81,001 labelled lines
[0.04, 0.54]. The trees grow from 31 KB to 386 KB. On very short texts a chance
between 0.75 and 0.85 is still only a guess: after a change of scene it can name
someone nobody established as the listener.

### One character list for Graph and the reader, development only (2026-12-24)

Reconciling a reader's dialogue used to keep Graph's and the reader's characters
apart, so a person whose lines were answered by both systems had two IDs. The
change links them and leaves every span, source and confidence as it was. Both
rows score the native CLI output on the same 70 works, with CoNLL F1 over
quotations grouped by speaker. Intervals resample the 58 authors 300 times.

| Tier | Quote-turn CoNLL F1 | Difference from Joint | Correct | Wrong | People split over several IDs |
| --- | ---: | ---: | ---: | ---: | ---: |
| ModernBookNLP Joint, evaluation only | 82.32 | Reference | 2,477 | 372 | 53 of 309 |
| Graph plus reader, separate characters (0.9.1) | 74.69 | −7.64 [−10.35, −5.42] | 2,578 | 227 | 167 of 323 |
| Graph plus reader, one character list | 86.07 | +3.75 [+1.50, +5.67] | 2,602 | 203 | 53 of 323 |

The first rules were chosen on 38 works. On the other 32 they reached 87.37 F1 but
lost 30 correct attributions by joining different people, for example an interpreter
with an officer. The guards that prevent this, and the three-line
minimum for joining two Graph characters, were chosen with all 70 works in view.
The change was then scored once on 120 further passages by 120 other authors, 4,710
turns, that no rule had been chosen on. Correct speakers are matched by names only:

| Tier | Quote-turn CoNLL F1 | Difference from Joint | Correct |
| --- | ---: | ---: | ---: |
| ModernBookNLP Joint, evaluation only | 80.17 | Reference | 79.83% |
| Graph plus reader, separate characters (0.9.1) | 71.16 | −9.01 | 89.53% |
| Graph plus reader, one character list | 85.34 | +5.17 [+2.54, +7.25] | 89.15% |

The 0.38 points of correct speakers that it costs come from merges that join two people
of the answer key. The labels of these passages are machine-assisted. The blind
evaluation of 2026-12-23 predates the change. The one of 2026-12-27 includes it.

Later changes (2026-12-27) join the narrator with the name the reader gives them, a wife
with her married name, and a rank or a description with the one speaker it fits. Lines
nobody names share an ID when they are close together. All rows use the same 190
development passages by 178 authors, 7,577 turns, and trees that never saw the author,
except for [eight of them](#graph-with-the-dialogue-model-development-only-2026-12-28). Without those
eight and with the corrected key the last row below is 89.44%, 9.05% and 88.04, and Joint's
80.53%, 16.27% and 80.95.
Correct and wrong are matched by names only, which costs Joint about six points.
Intervals resample authors:

| Tier | Correct | Wrong | Quote-turn CoNLL F1 |
| --- | ---: | ---: | ---: |
| ModernBookNLP Joint, evaluation only | 80.24% | 16.63% | 80.96 |
| Graph plus reader, before | 88.74% | 9.79% | 86.36 |
| Graph plus reader, now | 88.91% | 9.62% | 86.92 |
| Graph plus reader with the second question | 89.65% | 8.88% | 88.10 |

The rules were chosen on these passages. On 120 others, 4,898 turns, opened once under a
rule written first, correct speakers rose from 88.61% to 88.91%, wrong ones fell from
9.21% to 8.90%, and F1 rose from 85.55 to 86.54. Joint has 79.54%, 16.07% and 80.58
there, so the differences are +9.37 points correct [+6.44, +12.45], −7.17 wrong
[−9.74, −4.38] and +5.97 F1 [+3.83, +8.11].

The second question adds 0.74 points of correct speakers [+0.30, +1.29] and 1.18 points of
F1 [+0.76, +1.63] on the 190 passages, on which its six weights were fitted. An earlier
form that asked about more lines was opened once on the 120 others and gained 0.90 points
of correct speakers there [+0.34, +1.49].

On 77 LitBank passages, scored with LitBank's own quotation groups after their errors had been
looked at, Graph plus reader without the second question reaches 77.99 F1 and Joint 77.39,
a difference of +0.60 [−4.78, +6.12]: level, not ahead. The reader alone has 76.40 and Graph alone 60.17. The
entity and coreference models of Joint were trained on data that includes LitBank. Every
passage here is answered by trees that never saw its author.

### When a listener answers (development only)

On the 182 passages after the author exclusions and key corrections above, we
replayed the same stored reader decisions against the exact Graph analysis used
to ask each question. Using a different speaker model can change who A and B
refer to even if the quotation offsets still match. With the listener evidence
disabled, the replay reproduced all 11,054 original speaker assignments.

| System on 7,159 eligible turns | Correct by name | Wrong | Unnamed | Missed | Quote-turn CoNLL F1 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ModernBookNLP Joint | 5,765 (80.53%) | 1,165 | 117 | 112 | 80.95 |
| Graph plus reader with the second question, before | 6,403 (89.44%) | 648 | 86 | 22 | 88.04 |
| Same with the two listener checks | 6,414 (89.59%) | 644 | 79 | 22 | 88.14 |

The checks corrected seven wrong answers and filled seven unnamed turns, five
correctly. One correct answer became wrong. These passages helped choose the
checks. The earlier blind results stand as measured.

**Which turns account for the lead?** Both systems named the right speaker on
5,476 turns. Only Graph plus reader got 938 right. Only Joint got 289 right.
Both missed the right name on 456. The paired difference
was 649 turns, or 9.07 percentage points. Graph with the reader led on 117
authors, tied on 33 and trailed on 23. Resampling 173 authors with replacement
10,000 times, keeping each author's turns together, gave a 95% percentile
interval of +6.80 to +11.56 points. This interval describes variation across
development authors. It does not account for choosing rules on these passages.

We replayed the stored disputes twice, forcing every answer toward Graph and
then every answer toward the reader. Each replay rebuilt identities. Of the
745 turns Graph with the reader missed by name, 138 overlapped a disputed
quotation and scored correctly in at least one replay. That includes 80 of
the 289 turns Joint alone got right. Among the other 607 failures, the
automatic matcher had no identity for 304, matched a different person for
281, and found no covering prediction for 22. These counts describe the two
replays. Changing individual choices can also change which identities merge.

A chooser fitted with each author group left out in turn gained 12 correct
names and 0.53 CoNLL F1 overall. It lost two correct names in one group and
three in another. We retained the previous chooser.

**How many failures involve an identity match?** Consider only turns with one
reference speaker. Count a predicted group when it covers at least two such
turns, all have the same reference speaker, and the automatic matcher failed to
link the group to that person. Graph had 34 such groups covering 159 turns.
Joint had 64 covering 290. This flags candidates for blinded review. A system
can still have assigned the wrong person consistently. We awarded no extra
credit. CoNLL F1 compares speaker groups directly.

The name-only lead is 649 turns. Review can change only identities without
an automatic match. Even a reviewer with the answer key could recover at most
405 of Joint’s 456 affected turns. For each unresolved group, count how often
each eligible reference person speaks and take the largest count. One identity
gets one match throughout the passage. If Graph recovered nothing and Joint
reached that ceiling, the difference would still be 244 turns (3.41 percentage
points) on this development set. This bound applies to the frozen predictions
and the stated matching rule. It estimates neither a judge’s decisions nor the
result on a new passage.

**Where does a group mix speakers?** Across 7,136 single-speaker turns, 196
Graph groups contained more than one reference person. Within each group,
subtract the largest speaker count from the total. This leaves 339 turns.
Splitting every group by the original system and speaker ID, even with an ideal
choice of the most frequent reference speaker for each part, removes only 45
of those conflicts. The remaining 294 already occur within one source ID.
Those require revisiting individual turns or separating the voices within a
source’s prediction. A trial that blocked merges for confident listeners added
20 correct names but lowered CoNLL F1. We dropped that rule.

### Blind test without a reader (2026-12-28)

**Level with ModernBookNLP Joint, not ahead.** The tested program is 0.11.0 as released, with the
dialogue model installed and nothing else set.

One passage each of 120 English works of fiction from Project Gutenberg, 500 to 3,000 words, drawn at
random by a program. No author shares a surname with an author used for training, tuning or an earlier
test. The endpoints, the rule for a win, the scorer, the answer key and every program were fixed by hash
before any system read a passage, and the test was scored once. One passage has no line whose speaker
the text settles, which leaves 1,834 turns in 119 passages. Every system starts from the raw text.

**The answer key was made by language models and no person has checked it.** Two annotators gave the same
answer on 2,737 of 2,750 marked quotations. Both are the same model, so this shows that the labels are
stable and not that they are right. A third settled the differences and the doubtful lines.

| System | Correct | Wrong | Unnamed | Abstained | Missed | False detections | Quote-turn CoNLL F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ModernBookNLP Joint | 1,574 (85.82%) | 190 | 3 | 0 | 67 | 256 | 84.08 |
| Graph with the dialogue model | 1,559 (85.01%) | 177 | 0 | 79 | 19 | 112 | 82.40 |
| The same, guesses taken as no answer | 1,553 (84.68%) | 166 | 0 | 96 | 19 | 112 | 82.16 |
| Graph alone | 1,438 (78.41%) | 266 | 0 | 111 | 19 | 112 | 76.93 |
| Graph alone, guesses taken as no answer | 1,416 (77.21%) | 236 | 0 | 163 | 19 | 112 | 75.85 |

| Against Joint, in points | Correct | Wrong | CoNLL F1 |
| --- | ---: | ---: | ---: |
| Graph with the dialogue model | −0.82 [−4.17, +2.55] | −0.71 [−3.77, +2.29] | −1.68 [−4.34, +0.92] |
| Graph alone | −7.42 [−11.25, −3.58] | +4.14 [+0.73, +7.51] | −7.15 [−9.92, −4.44] |

A win needed the intervals for correct speakers and for grouping above zero. Neither is. Intervals are 95%
and resample authors. On the 94 passages without a doubtful line in the key the result is the same: 87.53%
against 87.67%, −0.14 [−4.26, +3.99], and −1.13 F1 [−4.28, +1.78].

- By names only, before judges matched the characters that carry no listed name, the scores are 84.24%
  for Graph with the dialogue model, 77.81% for Graph alone and 78.30% for Joint. The judges, who did not
  see which system made a character, give Joint 138 more correct turns, Graph with the model 14 and Graph
  alone 11. The lead on the development passages above is by names only as well.
- One of the two people Graph names for a line is right on 93.35% of turns. This counts
  `possible_speakers` and is no score to compare with Joint, which gives one name.
- The passages took 668 s for Graph with and without the model, started anew for every passage, and 736 s
  for Joint in two processes. The computer was busy with other work, so this is no comparison of speed.
- The scores cannot be compared with those of the blind test below: other passages, and a key that a
  person had checked.
- The language models in both systems may have met these public-domain books when they were trained.

### Blind test of speakers and grouping (2026-12-27)

One passage each of 120 English works of fiction from Project Gutenberg, 500 to 3,000
words, drawn at random by a program among authors not used before for training, tuning or
testing (two exceptions were found later, see the correction below). The two endpoints, the rule for a win, the scorer, the answer key and every
program were fixed by hash before any system read a passage. A check before the freeze
found that one author had been used after all, so that passage is left out: 119 passages,
119 authors, 1,803 turns. Every system starts from the raw text and finds the quotations
and the characters itself.

The tested system is this version of Graph with the pinned local Qwen3.5-9B reader and its
second question, as `examples/local_reader.py --settle` runs them. The test was opened and
scored once.

| System | Correct | Wrong | Unnamed | Abstained | Missed | False detections | Quote-turn CoNLL F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Graph with the reader and its second question | 1,596 (88.52%) | 122 | 37 | 0 | 48 | 205 | 87.03 |
| ModernBookNLP Joint | 1,530 (84.86%) | 193 | 3 | 0 | 77 | 211 | 84.04 |
| Reader alone | 1,565 (86.80%) | 149 | 0 | 41 | 48 | 205 | 84.56 |
| Graph alone | 1,301 (72.16%) | 266 | 0 | 175 | 61 | 98 | 72.78 |

- Correct speakers: +3.66 points over Joint [+1.20, +6.54], with 71 fewer wrong answers
  (−3.94 points [−7.26, −0.81]).
- Grouping: +2.99 points of F1 over Joint [+0.80, +5.49].

Both had to hold for a win, and both do. They also hold with the removed passage (+3.57
[+1.12, +6.37] and +2.81 [+0.51, +5.25]) and without five authors who share part of a
surname with an earlier one (+3.86 [+1.28, +6.73] and +3.14 [+0.88, +5.84]). Intervals are
95% and resample authors.

Correction of 2026-12-28: two of the 119 passages are by authors of development passages, which
were listed under made-up author names, so the check before the freeze missed them. One is from
the same novel as a development passage, and the other overlaps a development passage in its
text, under the American title of the same novel. None of the 119 authors is in the training
data. Without the two, 117 passages and 1,774 turns, both endpoints still hold:

| 117 passages | Correct | Wrong | Quote-turn CoNLL F1 |
| --- | ---: | ---: | ---: |
| Graph with the reader and its second question | 1,569 (88.44%) | 120 | 86.97 |
| ModernBookNLP Joint | 1,506 (84.89%) | 188 | 84.08 |
| Difference | +3.55 [+1.07, +6.43] | −3.83 [−7.13, −0.64] points | +2.89 [+0.47, +5.42] |
| Reader alone | 1,539 (86.75%) | 146 | 84.53 |
| Graph alone | 1,279 (72.10%) | 262 | 72.67 |

Judges matched characters that the automatic rules could not link to the answer
key. They saw the mentions and their context, with the system name and its
quotation assignments hidden. For the 117 passages, this added 104 correct
turns for Joint and 8 for Graph with the reader. Before review the counts were
1,402 and 1,561 out of 1,774 (79.03% and 87.99%). The original 119 passages
gave gains of 105 and 8. Quote-turn CoNLL F1 uses the systems’ own speaker
groups and is independent of this review.

What the test does not show:

- Graph alone names fewer speakers than Joint. The result needs the reader, which took
  about 87 s per 1,000 words on the integrated GPU of an Intel Core Ultra 9 185H, with two
  passages at a time.
- The reader alone is not shown to be better than Joint: +1.94 points correct
  [−0.34, +4.38] and +0.51 F1 [−1.78, +3.14]. Together with Graph it is better than alone:
  +1.72 [+0.49, +3.23] and +2.47 [+1.26, +3.84]. These two comparisons were not planned.
- Two language-model annotators labelled the answer key, a third settled their
  differences, and one person then checked and corrected all of it with the labels in view.
- The published 94.5% of ModernBookNLP is for novels with the quotations and the character
  lists given. Graph with the reader has not been measured that way; for Graph without it see
  [the published benchmarks](#published-benchmarks-without-a-reader-2026-12-28).
- The reader may have met these public-domain books when it was trained.

### Blind raw-fiction speaker attribution (2026-12-23)

Each system read the same 72 unseen passages by 72 authors, beginning
with raw prose and assembling its own cast and quotations. The primary
endpoint was correct speaker attribution on 1,095 turns that established
a speaker. Unmatched identities were reviewed independently on-device,
with the same anonymous worksheets and rules for each system. The
interval uses 10,000 paired author resamples.

| Tier | Correct | Wrong | Unnamed | Abstained | Missed | False detections | Quote-turn CoNLL F1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ModernBookNLP Joint | 893 (81.55%) | 168 | 28 | 0 | 6 | 103 | 86.92 |
| Graph | 790 (72.15%) | 174 | 0 | 106 | 25 | 34 | 74.16 |
| Graph with the optional local reader | 962 (87.85%) | 107 | 0 | 22 | 4 | 100 | 76.58 |

The optional tier gained 6.30 percentage points over Joint
(95% interval 1.89 to 11.23) and reduced wrong attributions by 61.
With automatic identity alignment alone the optional tier scored
953 correct, versus 875 for Joint. Joint led on quote-turn clustering,
which uses predicted speaker identities prior to name adjudication.
The optional tier used the shipped reconciliation path with a pinned
local model. [Run the local reader](INTEGRATION.md#using-a-reader-that-detects-its-own-quotations)

The archived raw PDNC comparison covers all 27,758 grouped utterances
across five novel-held-out folds. Graph identified 7,137 speakers with
its automatic cast and assigned a speaker to 9,108 aligned gold turns.
A supplied cast increased these counts to 8,913 and 10,994. Archived
BookNLP Big recovered 9,395 speakers. Both Graph binaries had identical
counts on all five folds in each cast condition. Proposition-level
attribution was measured separately on the LitBank quotation scorer.

The frozen Lens replay covers 82 works and 1,310 gold cross-passage causal
pairs. On the original frozen input, 892 gold pairs had at least one
predicate in both passages, 466 had a resolved actor role in both, and
four had time arguments in both. In the bounded joint run the counts were
1,307, 543 and 20. These are passage coverage checks because the gold edges
are annotated at passage granularity. Both runs produced
zero explicit cross-passage causes and recovered zero causal pairs in the
frozen reasoner. The joint run produced eight within-passage causes, five
of which could be submitted and none of which Lens established. All 182
documents retained the legacy fields and dialogue.

The gold-premise-and-result condition recovered 1,011 edges in frozen Lens
and the added gold-chronology condition recovered 1,233. Supplying chronology
alone recovered zero. This separates an extraction and representation
bottleneck from the ability to consume supplied premises. Attaching scene
owners to cross-passage links retains the endpoints and the original cue.

The CaTeRS causal ranking experiment held out entire BRAT parts across five
folds. The broad pair search found 89 additional gold pairs among 9,814
actual-predicate pair candidates. A single ranked candidate per story
yielded 12 correct edges including the six existing explicit edges, with
294 false positives. Grammar and semantics features missed those gains at
the same budget. The source-support gate admitted 213 additional candidate
pairs and none matched a gold edge. The existing explicit extractor is
the better operating point on this evaluation. Causal hypothesis scores
remain experimental.

**Supported thesis.** A local dependency forest with joint participant
inheritance, scope checking and conservative reconciliation improves exact
event records over independent decoding on the annotated folktales. The
work-held-out ranker improves the precision and coverage tradeoff. Overall
state of the art remains unestablished. A full record claim needs
independently adjudicated attribution, identity, state, time and relation
labels on sealed, author-disjoint narrative works.

### CPU and memory

Five paired trials on one CPU core used the same 737,948-byte public
document and optimized CLI binaries. They include extraction and output
serialization and run after one warmup.

| Condition | Median wall time | Peak RSS |
| --- | ---: | ---: |
| Frozen temporal candidate | 295 ms | 11,348 KiB |
| Current native reader | 282 ms | 11,552 KiB |
| Joint decoder with prepared dependencies | 453 ms | 34,920 KiB |

Preparing dependencies for that full document in a fresh Python process
took 33.6 seconds and peaked at 416,536 KiB. This includes model loading
and writing the syntax payload. On the 100 LitBank excerpts in the
separate single-thread BookNLP comparison, warmed BookNLP event tagging
took 361.8 seconds in total and Graph with parser preparation took 13.1
seconds. These are task-specific CPU measurements. The reported
BOOKCOREF and ModernBookNLP comparisons replay archived predictions.

### Reproduce

Use Python 3.12 with spaCy 3.8.11, `en_core_web_sm` 3.8.0 and NumPy 2.4.4.
The primary experiments ran locally on CPU. Keep the pinned public
archives, model weights and work-level outputs outside the checkout.
Set `FROZEN_GRAPH` to the saved temporal CLI identified by SHA-256
`6ecf5476e024a91f5becf92d9c82bc2bc655c1f824f534a64e209e53026dc2e2`.

```sh
cargo build --release --features cli
uv run --no-project --python 3.12 --with spacy==3.8.11 --with click==8.2.1 \
  --with numpy==2.4.4 \
  --with 'https://github.com/explosion/spacy-models/releases/download/en_core_web_sm-3.8.0/en_core_web_sm-3.8.0-py3-none-any.whl' \
  python tests/corpus/tools/evaluate_event_records.py target/release/narrative-graph \
  "$FROZEN_GRAPH" "$PROPPLEARNER_ZIP" --caters "$CATERS_BRAT_DIR" \
  --calibrate --passage-ablation --raw "$PRIVATE_WORK_COUNTS"
```

Use the same environment to run `evaluate_masc_roles.py`, `evaluate_causal_ranker.py`,
`prepare_evidence_syntax.py`, `evaluate_litbank_attribution.py`, and
`benchmark_event_decoder.py` under `tests/corpus/tools`. The MASC scorer
also needs NLTK 3.9.1. The optional seventh argument to
`evaluate_evidence.mjs` is the prepared syntax directory. This changes the
Graph candidate input while keeping both Lens addons and the assisted
conditions fixed.

The BookNLP replay uses `evaluate_booknlp_events.py`, official BookNLP at
`3d900fc2224e55960c3363826ae28539b77b4204`, its released Big event
checkpoint, the matching local BERT configuration, Torch 2.6.0 CPU and
Transformers 4.57.6. The published token offsets are verified against the
source. The BOOKCOREF replay uses the official metrics with the archived
model outputs and Hugging Face gold revision
`7ce33cd6e3527306e00c17ba8c84e9fb6f1b6694`.
Use `evaluate_bookcoref.py` to verify the archived token sequences and map
Longdoc and Dual-cache predictions to gold word coordinates using the
published subword maps.
[BOOKCOREF evaluation](https://github.com/SapienzaNLP/bookcoref)

## Original relation-pattern checks

The original relation-pattern evaluation began with behavioral test coverage
over the pattern set documented in
[ARCHITECTURE.md](./ARCHITECTURE.md):

| Suite | Count | What it checks |
|---|---|---|
| `src/heuristic/segment.rs` (`cargo test`) | 14 | Sentence segmentation: honorifics, initials, ellipses, decimals, em-dashes, quoted dialogue with attribution, terminator runs, multibyte offsets, empty input, and a 20k-case property test asserting no panic and valid char-boundary offsets |
| `tests/heuristic.rs` (`cargo test`) | 84 | Each relation pattern fires on a canonical example, confidence ordering, span correctness, `min_confidence` filtering, rule attribution, and multi-relation sentences; plus nested mentions (`Jane` inside `Mary Jane`), a surface form recurring inside an earlier word (`Dev` inside `Devon`), an entity whose lowercase form changes byte length (`İ`), a possessive bounded to its noun phrase, passive-voice role orientation, spans covering the token that licensed the relation, a referent mentioned twice yielding both relations, no self-relations, whole-word lexicon matching (`grandmother` is not `mother`), stance nouns scoring below stated kinship, one label shared between a noun rule and a verb rule, and a 20k-case property test over the whole pipeline asserting no panic and valid char-boundary spans. Ten of them came out of the near-miss probing below. Seven assert that nothing is emitted: a possessive without a copula, a reported possessive, a non-head relational noun, a denied or suspended relation, a question, a plural copula, and a capitalized pronoun inside dialogue. Three guard the other direction, so the gates cannot be tightened into silence: a sentence opener dropped without losing the mention after it, a given name that reads as a function word, and each copula the possessive still accepts. Entity boundaries have their own group: a name particle inside a run, a trailing particle that must not be folded in, a leading title dropped from the identity, a title in front of one name word kept because it is doing the distinguishing work, and a style qualifier that is only a title in front of another title. Ten more cover the alias lexicon: a lowercase key becoming a mention, case-insensitive matching alongside an exact uppercase key, an overlapping key that must not replace the run it spans, longest key first, no match inside a longer word, offsets that address the source text past a multi-byte character, a lexicon mention resolving a pronoun, a nearer capitalized run keeping that pronoun instead, a key covering a pronoun replacing it, and a lexicon mention taken outright where no capitalized word precedes the pronoun. Document-level behaviour has its own group: one fact stated three ways yielding one aggregate with three spans, repetition not raising an aggregate's confidence, aggregates ordered by where the story states them while the per-sentence output keeps its own order, a rejection suppressing only the triple it names and keying on the relation the caller saw, a denial recorded as the opposite claim in three phrasings, a conditional denial settling nothing, an assertion and its denial flagged with both spans, two compatible facts about one pair flagged as nothing, the cardinality constraint binding the object rather than the subject, a pronoun taking the previous sentence's referent once the document has said who she is, a chain stopping at a paragraph break, two pronouns in one sentence never sharing a referent, a cross-sentence link agreeing in gender, a personal pronoun refusing a thing and `it` refusing a person, an unestablished capital refused as a referent, a plural pronoun never linking at all, a capitalized pronoun never becoming a graph node, and the typographic apostrophe separating a mention as the straight one does |
| `types.rs` binding-export tests (`cargo test --features bindings`) | 7 | `ts-rs` regenerates `bindings/*.ts` from `Options`, `TripleCandidate`, `Rejection`, `AggregateTriple`, `Polarity`, `Conflict` and `ConflictKind` without drift |
| `tests/node/api.test.cjs` (`npm test`) | 13 | The N-API surface: extraction, empty input, `minConfidence` filtering, `aliases` (including a titled surface form as the key), `ontology`, the title rule reaching the binding, the out-of-range-confidence error, a suppressed rejection, aggregation with its order and spans, a denial flagged against its assertion, and cross-sentence pronoun linking with its agreement check |
| `tests/node/types.test.mts` (`npm run test:types`) | — | `index.d.ts` accepts valid `NapiOptions`/results and rejects invalid ones (`tsc --strict`) |

All pass as of this writing (98 under default features; the 8 binding-export
tests require `--features bindings`, which CI covers via `--all-features`).
Reproduce with:

```bash
cargo test                      # 98: segmentation + pipeline
cargo test --all-features       # 106: adds the binding-export tests
npm install && npm test
npm run test:types
```

CI additionally enforces `cargo fmt --check`, `cargo clippy --all-targets
--all-features -D warnings`, and a gate asserting the default build has zero
dependencies.

## Measured example output

Confidence and span values quoted in the README and `docs/INTEGRATION.md`
are captured directly from a run, not invented:

```bash
$ echo "Elena is Marco's sister. Marco mentors Dev, who works at the Archive." \
  | cargo run --features cli -- extract - --format json
```

```json
[
  { "subject": "dev", "relation": "works_at", "object": "archive",
    "confidence": 0.7488, "span": [39, 68], "rule": "verb-works-at-pattern" },
  { "subject": "elena", "relation": "sister_of", "object": "marco",
    "confidence": 0.85, "span": [0, 23], "rule": "possessive-sister-pattern" },
  { "subject": "marco", "relation": "mentors", "object": "dev",
    "confidence": 0.78, "span": [25, 42], "rule": "verb-mentor-pattern" }
]
```

Confidence is `score_confidence(base, gap)` (`src/heuristic/relations/cooccurrence.rs`):
a base score carried by the pattern that matched — stated kinship and role
highest, then direct verb patterns, then social stance and relative-clause
patterns — reduced by up to 15% as the character gap between subject and
object approaches the 30-character cutoff enforced in
`find_relation_pattern`. It is not derived from a trained model or a
corpus-wide statistic — it is a fixed formula over a per-pattern constant and
a distance measurement, so identical inputs always produce identical scores.

## Precision on near-miss phrasing

The open question this replaces was per-noun precision for the possessive
lexicon: whether "sister" is a safer trigger than "friend". Probing it found
the variance is not per-noun at all. Three batches of sentences built around
the documented shapes — the same nouns and verbs, varied only in what joined
the two mentions or opened the sentence — produced 13 false positives out of
15 possessive probes, 8 out of 13 verb probes, and 6 out of 9 sentence-opener
probes. Every one fired at the pattern's full confidence, and the noun was
never the reason:

| Probe | Emitted before | Why it was wrong |
|---|---|---|
| "Elena visited Marco's sister." | `sister_of(elena, marco)` @ 0.85 | Names a third person |
| "Elena is not Marco's sister." | `sister_of(elena, marco)` @ 0.85 | Denies the relation |
| "Elena could be Marco's sister." | `sister_of(elena, marco)` @ 0.85 | Hedges it |
| "Dev believed Elena was Marco's sister." | `sister_of(dev, marco)` @ 0.81 | Claims it of the reporter |
| "Elena is Marco's friend's sister." | `sister_of(elena, marco)` @ 0.85 | Sister of the friend |
| "Elena is Marco's master key." | `master_of(elena, marco)` @ 0.85 | Names a thing |
| "Elena did not mentor Marco." | `mentors(elena, marco)` @ 0.77 | Denies the relation |
| "Elena refused to mentor Marco." | `mentors(elena, marco)` @ 0.75 | Suspends the event |
| "But Elena mentors Marco." | `mentors(but_elena, marco)` @ 0.78 | Splits the character |

One root cause covered most of it: each rule matched a substring of the text
between the mentions and never checked the rest of it. Every probe in the
table is now an assertion in `tests/heuristic.rs`, as are the true positives
of each batch, which pin the gates open; the gating is documented in
[ARCHITECTURE.md](./ARCHITECTURE.md).

This is adversarial probing by the pattern author, which is weaker evidence
than an independent judgment on real prose. It bounds nothing about behavior
on phrasing nobody thought to probe.

## Recall on real prose

Measured, and the result is bad enough to state plainly: **on 1.96 MB of
public-domain narrative prose the pipeline emitted one candidate, and that
candidate is wrong.**

Method. Three novels from Project Gutenberg — *The Age of Innocence* (541),
*Pride and Prejudice* (1342), *Howards End* (2891) — with the licence header
and footer stripped, split on blank lines and rewrapped, keeping every block of
at least 80 bytes. The only filter is the length floor, so the sample is not
shaped by a guess about which prose the extractor handles well.
`examples/precision_sample.rs` does this and is the reproduction:

```
cargo run --release --features json --example precision_sample -- \
    --out DIR --sample 100000 --seed 1 541.txt 1342.txt 2891.txt
```

That corpus is 5,014 paragraphs, which is what the command reports back.

At the commit where this was first measured, the pipeline emitted **one**
candidate over all of it, and that candidate was wrong. The same harness
against `ad9aa4e`, the commit before the precision work described above,
emits 24, of which **17 name a subject that is not an entity at all** — a
sentence-opening function word (`but`, `if`, `this`), a pronoun (`it`, `they`,
`his`, `he`), or a place standing in for a person (`new_york`). So the
precision work removed a large body of nonsense, and what the measurement then
showed is that almost nothing correct was there to keep.

### Cross-sentence pronoun linking, measured against the same corpus

Resolving a pronoun past its own sentence was first built ungated, and this
corpus rejected it: it added exactly one triple over the 5,014 paragraphs, and
that triple was wrong — "He had wanted work keenly at Oniton" resolved "He" to
the woman named in the sentence before, where the man it refers to was named
three sentences earlier.

What fixed it was not a wider window. No one-sentence lookback could have
reached the right antecedent, and a wider one would only have had more wrong
candidates to choose between. What fixed it was requiring evidence: the
register described in [ARCHITECTURE.md](./ARCHITECTURE.md) reads gender,
personhood and thinghood off the document itself, and a link is made only where
that evidence positively agrees with the pronoun.

Measured after that change, on the same corpus and with linking on
unconditionally: **the output is byte-identical to the run before the feature
existed** — the same six triples, no additions and no losses. The false
positive is gone and nothing correct was traded for it. `precision_sample`
reproduces this; the four files it writes diff clean.

That is the bar the feature had to clear to be on by default, and it is a
modest one: it says the mechanism does no harm here, not that it does good
here. It cannot do visible good on this corpus, because the relation rules fire
six times in 5,014 paragraphs and a resolved pronoun only matters in a sentence
where a rule also fires. Its accuracy is now bounded by entity precision rather
than by pronoun agreement — the links it still gets wrong are links to things
that were never names, which is the limitation the next section is about.

### Why: the rules matched a form prose does not use

Counting surface forms across the same three novels, against the same
relational-noun lexicon:

| Form | Occurrences |
| --- | ---: |
| `X is Y's <noun>` — the only form the possessive rule matched | **0** |
| `X's <noun> was Y` | 0 |
| `X, Y's <noun>` | 1 |
| `the <noun> of Y` | 13 |
| `X, the <noun> of Y` | 6 |

The rule set was built entirely around the Saxon possessive and a copula. That
exact construction does not occur once in 1.96 MB of narrative prose. English
prefers the "of" genitive, which was not recognized at all.

Three rules now cover the forms that do occur: the appositive
(`X, Y's <noun>`), the reversed possessive (`Y's <noun> was X`), and the "of"
genitive (`X, the <noun> of Y`, with or without a copula in place of the
comma). Each admits only a closed class of pre-nominal modifiers between the
mentions, so a relative clause or a conjunction is not read as an apposition.

### Precision, independently adjudicated

With those rules the same 5,014 paragraphs yield 6 candidates. Each was put to
two judges who had not seen the patterns, the rule names, or the confidence
scores — only the paragraph and the claim in plain English. Both returned the
same verdict on all six:

| | |
| --- | ---: |
| Candidates | 6 |
| Judged correct | 5 |
| Judged wrong | 1 |
| Inter-judge agreement | 6/6 |

**Precision 5/6.** The sample is far too small for that ratio to mean much —
the 95% interval on 6 trials runs from roughly 44% to 97% — and it is reported
as a count for that reason. The single wrong candidate is
`mentors(shapely, mentor)`, which reads a role noun as a person; it is the one
surviving candidate from before this work and neither new rule produced it.

One judge flagged a defect the rule changes did not address, in
`widow_of(bourgh, sir_lewis)` extracted from "Lady Catherine de Bourgh, widow
of Sir Lewis de Bourgh": the lowercase "de" broke the capitalized run, so both
slots normalized to a fragment of the surname the two people share, and the
claim was only distinguishable by taking the reading that makes them different
people. A closed list of name particles now continues a run already open, and
that candidate reads
`widow_of(catherine_de_bourgh, lewis_de_bourgh)`. The other five candidates
carry the same relation, direction and referents, so the counts above still
stand. The changed candidate was not re-adjudicated: both judges ruled on the
relation and its direction, which the fix does not touch, and the entity
boundary they objected to is what it repairs.

The honorific the subject then carried — the same class of boundary error one
level out, a capitalized run taking in every title before the name — was
tracked as issue #8 and is fixed too. Re-running the sample is how both were
found and how both were confirmed; the run is unchanged at 6 candidates and
three of them changed a mention:

| Before | After |
| --- | --- |
| `widow_of(right_honourable_lady_catherine_de_bourgh, sir_lewis_de_bourgh)` | `widow_of(catherine_de_bourgh, lewis_de_bourgh)` |
| `uncle_of(mr_percy_cahill, mrs_charles)` | `uncle_of(percy_cahill, mrs_charles)` |
| `father_of(bob_spicer, mrs_manson_mingott)` | `father_of(bob_spicer, manson_mingott)` |

`mrs_charles` keeps its title on purpose: a title in front of a single name
word is the only thing distinguishing the people who share that word. The same
rule is why `daughter_of(miss_darcy, mr_darcy)` is untouched — stripping
unconditionally would make both slots `darcy`, which `extract_relations` then
drops as a self-relation, costing a candidate the judges ruled correct.

### What the number is worth

Recall went from 1 candidate to 6. That is a real improvement and it is still
6 facts from three novels. The ceiling table above is the honest bound: with
this lexicon, roughly forty relational statements exist to be found in 1.96 MB
of prose, and the pipeline currently reaches a sixth of them. Nothing here
contradicts the test suite — every test still passes, because every test uses
the phrasing its rule was written for. That is exactly the limit of what a
suite written by the pattern author can tell you, and it is why this section
exists.

## Synthetic fiction set

`tests/synthetic_eval.rs` scores extraction against paragraphs written for the
file, none quoted from a manuscript. A case lists the claims its paragraph
states; a claim counts only if (subject, relation, object, polarity) matches, so
a wrong label is both a miss and a false positive. Negatives (no gold) are
dialogue fragments crossing an attribution, a third party's possessive, common
nouns, pronouns alone, modal and conditional phrasing, desire, questions, and
verbs with other content between the mentions.

Three sets run: *development* (written beside the rules and used to tune them),
*held-out* (longer, dialogue-heavy paragraphs written afterwards; the first run
exposed misses that were then fixed, so it is no longer untouched), and
*narrator-context* (a shared `Context` with a named first-person narrator).
`cargo test --test synthetic_eval -- --nocapture` prints every miss and false
positive.

| Set | Paragraphs | Gold | Before (precision / recall) | After (precision / recall) |
|---|---|---|---|---|
| development | 84 | 58 | 0.750 / 0.103 | 1.000 / 1.000 |
| held-out | 30 | 21 | 1.000 / 0.048 | 1.000 / 0.905 |
| narrator-context | 13 | 10 | n/a / 0.000 | 1.000 / 1.000 |
| all | 127 | 89 | 0.778 / 0.079 | 1.000 / 0.978 |

"Before" is the engine at `73a1969` over the same cases. The remaining misses
are a subject elided across a coordinated verb ("divorced Bram ... and moved
back to Tulsa") and a subject separated from its verb by a relative clause
("Elena, who works for Marco, has never met Dev"). A set this size, written by
the author of the rules, bounds nothing about real prose; its use is to catch
regressions and to document which phrasings are read and which are not. The
precision floor asserted in CI is 0.95 and the recall floor 0.85.

## What is not measured

- **Precision at a sample size worth quoting.** Six adjudicated candidates is
  a count, not a rate. Getting to a number with a usable interval needs the
  recall work to continue until the corpus yields candidates in the hundreds,
  which is a lexicon and pattern problem rather than a measurement one.
  No labeled corpus is checked in. The measurement above is reproduced from
  the seed and the command, not from a fixture, so the repository carries no
  copy of the prose and nothing here goes stale against one.

  No such corpus appears to be published. A survey of the citation cluster in
  [Artificial Relationships in Fiction](https://aclanthology.org/2025.latechclfl-1.13.pdf)
  (LaTeCH-CLfL 2025), the most recent work to need one, turns up only speaker
  identification, character detection, spatial annotation, and unsupervised
  work with no gold release. [LitBank](https://github.com/dbamman/litbank) is
  the right domain under a usable license but annotates entities, events,
  coreference and quotations, with no relation layer.
  [Massey et al. 2015](https://arxiv.org/abs/1512.00728) has the right
  relation inventory but annotates third-party plot summaries rather than the
  prose, and ships no license. ARF itself is GPT-4o output that its authors
  state is unvalidated. Precision is the cheaper half to establish and needs
  no corpus: sample real prose, extract, and have someone who did not write
  the patterns judge each emitted triple against its sentence. The probe
  above is not that — it is the author testing his own guesses about where
  the patterns break.
- **Coverage of relation phrasing outside the documented patterns.**
  Every current test exercises the exact phrasing each pattern was built
  for; none establish a recall floor on the broader space of ways the same
  relations get expressed in real writing.
- **Cross-sentence behavior.** Every test operates within a single sentence
  or a small fixed passage; there is no evaluation of pronoun or entity
  resolution across a full chapter or document.

A precision/recall benchmark against a genuinely independent labeled corpus
remains future work; see "What is not measured" above for why no
redistributable corpus has been adopted.

## Hand-labelled real text

`tests/real_text_eval.rs` scores whole-book extraction against hand labels on
sentences sampled by fixed seed (`tests/corpus/tools/sample_public.py`): 150
from the six public-domain novels in `tests/corpus/`, and a private set
(`NG_PRIVATE_EVAL`, never committed) of 173. Private-set numbers below are
aggregates from data readers cannot obtain and are not reproducible by them. Labels are tiered: stated, `implied`, and
described (a bracketed side such as `[her mother = Mrs. Bennet]`).
`tests/corpus.rs` snapshots every whole-book aggregate, so a rule change shows
as the claims it adds and loses.

Baseline (2026-11-22): public, 44 stated labels, none found; private, 31
stated labels, one found and one false positive. 438 of 548 labels need a
person the sentence only describes, mostly narrators and unnamed speakers,
and `speaks_to` is the most frequent relation.

### Plan and settled decisions

- Inference stays local and the default build dependency-free. No remote
  model at run time or in tests.
- Odd-numbered items are the held-out half: tune on even items, read the odd
  half only at milestones.
- Order: the apostrophe fix (`O’Leary` is cut to `leary`); dialogue speaker
  attribution emitting `speaks_to`; narrator identity; nodes for described
  people; then a learned pair classifier.
- The classifier: a teacher (a local model through ollama) is first scored on
  the even half with the same matcher; only if it does well is it used to
  label training text, with every evaluated window excluded. The student is a
  small fine-tuned encoder run locally through Tract behind the opt-in `model`
  feature. It scores candidate pairs and resolves described mentions.
  A linear model cannot reach
  the target: most labels need coreference or a speaker carried across turns.
  The rule pipeline stays the dependency-free default and supplies features. Training text for shipped weights is limited to sources whose licences allow it.
- Target: recall of at least 0.7 over all tiers on the held-out half, with
  precision of at least 0.8 once extractions are numerous enough to measure.
  1.0 is not a meaningful goal: annotators disagree on fiction relations, and
  half the items changed under the gpt-6.2-astra review.
- Labels were reviewed by gpt-6.2-astra (public: 78 of 150 items changed;
  private: 115 of 173). Removals mostly enforce the rule that only the target
  sentence is labelled. After the review and the apostrophe fix: public 0/58
  stated, private 2/32 stated with no false positives.

### Ceiling and teacher (2026-11-22)

`NG_HALF=even|odd` scores one half. `NG_PREDICTIONS` (public) and
`NG_PRIVATE_PREDICTIONS` (private) score a file of `item | A | relation | B`
lines with the same matcher instead of the library;
`tests/corpus/tools/teacher.py` writes one from a local ollama model. 

The report gives each tier a ceiling: the share of labels that are
matchable, with both sides named and a relation from the guide (its lists,
the relations its rules name in backticks such as `speaks_to`, and every
relation the library has a rule for). The matcher needs the relation string
exactly, and the labels invent relations freely (`limits_criticism_of`,
`wants_to_visit`), most of them used once.

| set, half | labels | ceiling all tiers | stated | implied | described | invented names, used once |
|---|---|---|---|---|---|---|
| public even | 150 | 0.593 | 0.421 | 0.700 | 0.612 | 38, 29 |
| public odd | 170 | 0.576 | 0.538 | 0.682 | 0.569 | 52, 45 |
| private even | 121 | 0.331 | 0.438 | 0.692 | 0.261 | 45, 38 |
| private odd | 126 | 0.341 | 0.500 | 0.875 | 0.275 | 49, 41 |

So recall of 0.7 over all tiers is out of reach for any extractor, not only a
vocabulary-bound one, while the labels stand: a model cannot learn names used
once. Private described labels are mostly nameless (`[the man]`).

- Library, recall over all tiers: public even 0.020, odd 0.000; private even
  0.000, odd 0.016 (stated 2/16, no false positives).
- Teacher, qwen3:14b without thinking, 3000 characters of preceding text, a
  cast of frequent names and the label guide as the prompt, public even:
  recall 0.093 over all tiers and 0.135 over the matchable labels, precision
  0.136 over 103 extractions. Most false positives are invented relations or
  common nouns as sides. Superseded: this run sliced the book at the wrong
  offset; see the v3 table under "Labels revised onto the vocabulary".

### Labels revised onto the vocabulary (2026-11-22)

Chosen over scoring only matchable labels, a synonym table in the matcher, or
a lower target. `tests/corpus/tools/revise_relations.py` rewrites an invented
relation to the guide relation that says the same (`scolds` and `warns` to
`speaks_to`, `has_home_in` to `lives_in`, `distrusts` to a denied `trusts`,
`visits` a person to `meets`) and comments out the rest as `# outside the
vocabulary:`, since an invented name used once can neither be learned nor
ruled for. A denied label is never rewritten: denying a specific act is not
denying the broader relation. Public: 9 rewritten, 98 outside the
vocabulary (9 of them `visits` to a place), 5 duplicates of an existing
label; private: 12, 94 and 1. Eight private nameless sides got the name the
book gives them, checked against the text; the other 51 are never named.
The guide now says to leave a relation out when none fits.

`visits` joined the guide's verbs afterwards, so the 7 public and 3 private
`visits` labels to a place are scored again.

| set, half | labels | ceiling | library recall |
|---|---|---|---|
| public even | 106 | 0.925 | 0.028 |
| public odd | 118 | 0.915 | 0.000 |
| private even | 78 | 0.667 | 0.000 |
| private odd | 77 | 0.675 | 0.026 |

The private ceiling stays under 0.7 because of the never-named sides, so the
target (recall 0.7, precision 0.8) applies to the public odd half only; the
private set is reported, never gated.

Teacher, qwen3:14b without thinking, public even, on these labels before
`visits` was restored (102 labels). Runs
before v3 sliced the book by characters at a byte offset, so their context
came from later in the book; v3 decodes from the byte offset and adds the `~`
line.

| prompt | recall all tiers | over matchable | precision |
|---|---|---|---|
| v1, guide only, wrong context | 0.137 | 0.149 | 0.136 |
| v2, vocabulary and named sides required, wrong context | 0.108 | 0.117 | 0.147 |
| v3, as v2 with the right context | 0.206 | 0.223 | 0.163 |

v3 finds 6/9 stated, 1/8 implied and 14/85 described labels with 108 false
positives: speaker and listener reversed, and background kinship the
sentence does not state ("Mrs. Bennet | mother_of" every daughter). With
thinking on it takes about eight minutes an item. Too weak to label training
text, so the next work is the rule path for `speaks_to`, about 45% of public
labels: conversation turns, pronoun speakers, and the narrator's identity.

### Conversation turns (2026-11-23)

`src/heuristic/dialogue.rs` solves each conversation whole once two
paragraphs pass without speech. A turn is anchored by its own tag or by the
turn before addressing someone; the conversation is cut wherever an anchor
breaks alternation (a third name, one person on both sides, two tags on one
turn); a stretch whose two sides each have a tag gives every turn to its
side, said to the other person unless it addresses someone, and a pronoun
tag that fits only the other side cancels the stretch. Speech left open at a
paragraph's end joins the next paragraph when that one reopens the
quotation, and a turn addressing three people or more is a recounted
conversation whose addresses are ignored. Each `speaks_to` carries a span on
every sentence of the turn. A first-person book gets a narrator: the name the
turns beside "I said" turns address, at least three times and twice the
runner-up (Jane Eyre: `jane`; no other public book qualifies), and the
document is read again with it. Hard-wrapped speech no longer closes at every
line break, only at a paragraph break.

| run | public even recall, all tiers | precision on labelled sentences |
|---|---|---|
| before | 0.028 | 1.000 (3 of 3) |
| forward tracker | 0.057 | 0.750 (6 of 8) |
| conversation resolver | 0.075 | 0.727 (8 of 11) |

Public odd, scored once at this milestone: recall 0.034 over all tiers,
precision 0.571 (4 of 7).

Private: even 0.000, odd 0.039 at precision 0.750. That is far below the
target, so the rule path alone will not reach it: most remaining `speaks_to`
misses are turns no tag in their stretch reaches, narrators the vote does not
find (Wuthering Heights has two, Moby-Dick's Ishmael is rarely addressed),
and aliases (Nelly and Ellen, Cathy and Catherine, Lizzy and Elizabeth).

### Document character profiles and confidence

The first fit on the existing public evaluation used 11 predictions from
three rules. On seven held-out predictions its Brier loss was 0.2438,
compared with 0.2271 for the heuristic. The small sample motivated a
separate book-level calibration review.

`tests/litbank.rs` aligns the LitBank tokens to the original prose and
scores all 100 annotated excerpts. A linked pronoun or description matches
when its span is exact and the predicted ID has an unambiguous named anchor
in the reference chain. Explicit apposition and copula links can also
supply the named anchor for a description. This measures links to named
people. For events it checks whether the extractor's trigger overlaps an
annotated realis trigger. [LitBank dataset](https://github.com/dbamman/litbank), [Coreference annotation paper](https://aclanthology.org/2020.lrec-1.6/)

| LitBank check | Correct | Predictions | Gold with a named anchor |
|---|---:|---:|---:|
| Pronoun links | 1,748 | 5,505 | 9,924 |
| Description links | 20 | 189 | 1,549 |

The event trigger labels overlap both detected deaths and one of two
detected journeys. The existing six-book public relation evaluation finds
10 of 224 labels with 3 extra predictions on labeled sentences. That gives
0.045 recall over all tiers and 0.769 precision. The version before the
2026-12-15 name and turn changes found 13 with 5 extra.

The relation review is stored in `tests/corpus/litbank-calibration.tsv`.
The fixture holds 153 predictions reviewed against their surrounding
prose in complete LitBank books. Four verdicts were unclear. It records the
book, byte span, candidate, polarity and rule so the test can verify the
same predictions are being scored. The six existing evaluation novels
and their alternate editions were excluded.

In the first review, source IDs divisible by three were excluded from
sampling. In both reviews, books with source IDs congruent to 0 or 1 modulo
5 went into the check split. The first review took at most one candidate per
book and rule family. Candidates were ranked by a SHA-256 hash prefixed by
the sample seed `20261123`. Exact phrases and inferred turns received
additional fit examples from the same ranking. Predictions removed by
subsequent rule fixes were discarded from the fixture. On 2026-12-15 that
removed 23 judged wrong and 5 judged right, and 12 rows took the new ID of
the same person or the canonical order of a symmetric relation. Merging
those changes with 0.5.0 the same day removed two more judged right and
renamed five. Books over the text limit are now read in parts. The rows that
remained were predictions that successive versions agreed on, which
overstated how often a new prediction is right. The next review therefore
added 89 phrase and nominal facts drawn at random from novels no rule had
been checked on, several from one book and with no source ID left out, and a
row now stays in the counts, marked `withdrawn`, when a later rule stops
predicting it.

That random sample is the third of three, each 100 relations (turns left out)
from novels that share no text with any other set used here, 52 novels in all.
They were read strictly against the prose: 257 of 300 were right, 40 wrong and
3 unclear. Rules were corrected after each sample, so no figure describes the
current rules exactly. Of the 27 that the text states as a possession or an "of"
phrase ("X, Y's sister"), 25 were right. The usual mistakes are "my" or "I"
given to the wrong speaker, a name shared by two characters, and a verb used in
another sense.

Each estimate is `(correct + 4 × heuristic) / (observations + 4)`.
Families need at least five fit verdicts.

| Family | Correct | Fit verdicts |
|---|---|---|
| Inferred dialogue turn | 5 | 8 |
| Explicit address | 10 | 10 |
| Nominal relation | 28 | 32 |
| Exact phrase | 60 | 70 |

On the 24 supported predictions in the check split, Brier loss fell from
0.1643 with heuristic scores to 0.1318 with the estimates. Before the merge
with 0.5.0, on the four supported predictions from the original public odd
split, it moved from 0.2100 to 0.1737. These checks provide limited evidence for choosing a
probability threshold.

LitBank is by David Bamman and collaborators, licensed CC BY 4.0. These
checks use commit `3e50db0ffc033d7ccbb94f4d88f6b99210328ed8`.
[Source and attribution](https://github.com/dbamman/litbank/tree/3e50db0ffc033d7ccbb94f4d88f6b99210328ed8)

```sh
NG_LITBANK_ROOT=/path/to/litbank cargo test --release --test litbank -- --ignored --nocapture
NG_HALF=even cargo test --release --test real_text_eval -- --include-ignored --nocapture
NG_HALF=odd cargo test --release --test real_text_eval -- --include-ignored --nocapture
```

### Paid teacher (2026-11-23)

Score a frontier model as teacher on public even items first; if it reaches
about 0.6 recall at 0.7 precision, it labels public-domain training windows
only. Private text is never sent (`teacher.py --provider openai` refuses any
other corpus). Requests go through the OpenAI Batch API (`--batch submit`,
then `--batch collect`) at half price, with the guide first so its prefix is
cached. The same model also reviewed the labels, so its agreement with them
may read high.

Result, public even (106 labels): recall 0.585 over all tiers (0.633 over the
matchable), precision 0.705 over 88 extractions; stated 9/10, implied 1/9,
described 52/87. Several of the 26 false positives are spellings the matcher
does not join (`Adela` for Adèle, `Lizzy` for Elizabeth). That is at the bar
set for a usable teacher (about 0.6 and 0.7), against 0.206 and 0.163 for
qwen3:14b.

### Local student (2026-11-23)

The teacher labeled 2,004 public-domain training windows and returned 2,361
claims. The DeBERTa-v3-small run used 1,405 training
windows and 396 validation windows. It selected epoch one and a threshold of
0.16 on teacher validation, where precision was 0.260 and recall was 0.198.
A trial that scored name tokens at their locations in the passage reached
0.187 validation F1. The selected checkpoint reached 0.225.

| Extractor | Even recall | Even precision | Odd recall | Odd precision |
|---|---:|---:|---:|---:|
| Conversation resolver | 0.075 | 0.727 | 0.034 | 0.571 |
| Conversation resolver and student | 0.113 | 0.353 | 0.102 | 0.375 |
| Paid teacher | 0.585 | 0.705 | — | — |

Recall covers all tiers. The student scored the sampled sentence spans with
book context. The rules and the matcher used the same revision as the
conversation resolver comparison (`081c2ad`). On public even, the student had
both candidate names for 77 of 98 usable claims. The combined run found 12
of 106 claims with 22 false positives. It found 12 of 118 on the held-out
half with 20 false positives.

The `model` feature serves the ONNX export with Tract and SentencePiece.
The trained checkpoint is not distributed.
See the [training and evaluation commands](../tests/corpus/README.md#local-student).

## Ignored tests and their environment

`cargo test` skips every `#[ignore]` test. Run one with `-- --ignored` (or
`--include-ignored`), in release mode where noted. Variable names only; the
tests that read none are slow in debug builds.

| Test | Environment variables |
| --- | --- |
| `tests/corpus.rs` `whole_book_output_matches_the_snapshots` | `NG_BLESS` (optional) |
| `tests/real_text_eval.rs` `real_text_precision_and_recall` | `NG_HALF` (optional), `NG_PREDICTIONS` (optional) |
| `tests/real_text_eval.rs` `public_confidence_calibration` | none |
| `tests/real_text_eval.rs` `private_text_precision_and_recall` | `NG_PRIVATE_EVAL`, `NG_HALF` (optional), `NG_PRIVATE_PREDICTIONS` (optional) |
| `tests/litbank.rs` `named_character_links_and_event_triggers` | `NG_LITBANK_ROOT` |
| `tests/litbank.rs` `relation_calibration_matches_adjudications` | `NG_LITBANK_ROOT` |
| `tests/perf_worst_case.rs` (four tests) | none |
| `src/narrative_model.rs` `quotations_with_many_spoken_spans` | none |
| `src/heuristic/dialogue/script.rs` `apply_on_a_long_script_with_one_speaker_runs` | none |
| `src/heuristic/chinese.rs` `vocatives_in_one_comma_only_sentence` | none |
| `src/heuristic/relations.rs` `extract_relations_on_an_unpunctuated_name_list` | none |
| `src/dialogue_model/tests.rs` `write_chances` | `DIALOGUE_MODEL_DIR`, `DIALOGUE_IN`, `DIALOGUE_OUT` |
| `src/speaker_model/runtime/tests.rs` `a_real_export_names_the_speakers_of_a_scene` | `SPEAKER_MODEL_DIR` |
| `src/speaker_model/runtime/tests.rs` `analyze_writes_the_scored_prediction_format` | `SPEAKER_MODEL_DIR`, `SPEAKER_PARITY_IN`, `SPEAKER_PARITY_OUT` |
| `src/speaker_model/runtime/tests.rs` `a_real_export_gives_one_result_serial_reordered_and_threaded` | `SPEAKER_MODEL_DIR` |
| `src/speaker_model/manifest.rs` `exported_manifest_matches_its_artifacts` | `SPEAKER_MANIFEST_DIR`, `SPEAKER_MANIFEST_MODEL` |
| `src/joint.rs` `roster_preparation_matches_the_training_build` | `JOINT_ROSTER_IN`, `JOINT_ROSTER_OUT`, `JOINT_WINDOWS_OUT` (optional), `JOINT_TOKENIZER` (with `JOINT_WINDOWS_OUT`), `JOINT_NOMINAL` (optional) |
| `src/joint.rs` `speakers_match_the_scored_predictions` | `JOINT_MODEL`, `JOINT_TOKENIZER`, `JOINT_ROSTER_IN`, `JOINT_PREDICTIONS`, `JOINT_FROM_TEXT` (optional) |
| `src/joint.rs` `reader_stages` | `JOINT_TOKENIZER`, `JOINT_ROSTER_IN`, `JOINT_STAGES_OUT`, `JOINT_FROM_TEXT` (optional) |
| `src/joint.rs` `scorer_inputs` | `JOINT_TOKENIZER`, `JOINT_ROSTER_IN`, `JOINT_SCORER_OUT`, `JOINT_FROM_TEXT` (optional) |
