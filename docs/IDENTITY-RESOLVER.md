# Document resolver and quotation merging

The ordinary English document APIs run the learned resolver in Rust, Node and the CLI. The resolver considers competing identity assignments, reconciles source-backed aliases and recurring descriptions, and passes the revised identities to event and proposition extraction. The bounded Tracker is the production decoder.

The English document reader reconstructs interrupted speech from source fragments. A reporting clause can connect two fragments, while a second reporting subject can support separate turns. Each line retains the UTF-8 byte spans of the spoken fragments. A reporting clause can establish speech even when its speaker remains unresolved. The document retains the passage and can extract its events, arguments and explicitly stated causal links with their source spans. Those propositions retain reported factuality. A downstream reader can use the claim and its evidence while the speaker is unknown.

To inspect a decision, run `narrative-graph document manuscript.txt --speaker-candidates`. The command emits the document and a trace. Match a trace row to a dialogue line by `span`. Its `reporting_subject` locates the subject of a recognized reporting clause even if the subject is anonymous. Each entry in `candidates` contains a character ID and its local feature vector. The corresponding entry in `source_mentions` gives the half-open UTF-8 byte range of the supporting mention when available. A null character ID represents abstention. A pronoun span identifies the reporting pronoun, and the candidate ID gives its proposed referent.

When combining Graph with another local extractor, join source spans against the same manuscript revision. Look up a mention’s proposed ID in `characters` before using it as a speaker. The document can retain a possible name in `mentions` without enough evidence to build a character profile. In that case a reader can retain the passage, mention and reported claim with an unresolved identity.

## Earlier release resolver

An attached pronoun report can establish a quotation boundary even when speaker identity is unresolved. Distinct named reports preserve separate turns inside a sentence. Within an exchange, source-anchored voices can stay in consideration beyond the nearest turns. A nearby grammatical subject contributes evidence for an untagged turn, and explicit recipient phrases and vocatives carry more weight than inferred listeners. A name that forms the subject of interrupted speech contributes mention evidence.

Unambiguous asserted aliases can resolve through later revelations. Cycles and multiple targets leave competing names separate, and caller-provided distinctions constrain the resulting identities. An attached first-person report can anchor an unnamed narrator when surrounding prose establishes a first-person narrative. Multiple explicit narrator introductions and a supplied cast constrain this recovery. The resolver updates speaker and participant assignments while preserving the original quotation and report spans. The release uses Tracker with continuation grouping, automatic identities and the retained 28-feature weights.

## Bounded continuation follow-up

The current continuation guard uses a 180-byte trimmed reporting gap and the existing sentence segmenter. It keeps a completed report and a later independent report from joining their quotations. An outside comma can mark a pause if the quoted fragment has no sentence-ending punctuation. An ellipsis or dash can support an attached report with a short adverb. The API returns the original fragment spans.

| Cohort | Executable in Tracker/continuation mode | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Development, 8,387 | `merge-selected-cli` | 4,750 | 2,711 | 399 | 527 | 988 |
| Development, 8,387 | `dialogue-cli` | 4,753 | 2,712 | 400 | 522 | 996 |
| Inspected, 1,894 | Both executables | 1,345 | 241 | 172 | 136 | 62 |
| Prior confirmation replay, 3,074 | `merge-selected-cli` | 1,433 | 1,141 | 372 | 128 | 389 |
| Prior confirmation replay, 3,074 | `dialogue-cli` | 1,429 | 1,157 | 377 | 111 | 391 |

The development change is +3 correct with a paired 95% interval of −0.05 to +0.16 accuracy points. The prior-confirmation replay has 17 fewer misses and four fewer correct assignments. Across the five historical folds, the follow-up retained a gain over the unpublished incumbent in every fold. The bounded guard was selected to address the source errors demonstrated by the regression cases.

## Archived fixed-mode comparison

The archived controlled merge rows use one executable, `merge-selected-cli`, with `--resolution tracker --language english` and the indicated `--quote-merge` value. The three modes share the original model weights, candidate generator, identity mapping and scorer. Frozen mode reproduces `candidate-cli` output byte for byte on all nine development and inspected works. The v4e mode replays the older merge rule on this same base. The earlier package used Tracker/continuation as its ordinary default.

Inputs were the complete pinned UTF-8 documents. Every system used automatic identities. The scorer matched grouped quotation content one-to-one at 0.5 IoU or above, then aligned predicted character aliases to the reference. Every eligible quotation stays in the denominator, including misses and abstentions. Work intervals use 10,000 paired resamples with the frozen seed. [Project Dialogism Novel Corpus](https://github.com/Priya22/project-dialogism-novel-corpus)

### Development (8,387 eligible quotations)

| Executable | Resolution and merge mode | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `incumbent-cli` | Workspace snapshot, fixed original reader | 2,509 | 996 | 4,301 | 581 | 537 |
| `wip-cli` | Unpublished reader, clean six-work refit | 3,711 | 4,274 | 88 | 314 | 2,148 |
| `merge-selected-cli` | Tracker, frozen | 4,828 | 2,568 | 410 | 581 | 537 |
| `merge-selected-cli` | Tracker, v4e | 4,684 | 2,799 | 400 | 504 | 1,729 |
| `merge-selected-cli` | Tracker, continuation | 4,750 | 2,711 | 399 | 527 | 988 |

Frozen merging reduced incorrect or missed attributions by 23.9% relative to the unpublished incumbent. The selected guard retains a 22.2% reduction. It removes 741 of v4e’s false detections and recovers 54 frozen misses. Its 78 fewer correct attributions and 451 additional false detections versus frozen merging quantify the development cost of the boundary repair.

With continuation merging fixed, the local scorer, constrained contextual decoder and selected Tracker give the following decoder ablation. The contextual decoder revises adjacent assignments. Tracker retains a bounded set of histories and remembers speakers and addressed characters across turns. The selected mode adds 192 correct assignments over local scoring and 61 over contextual decoding. The paired work interval against contextual decoding is +0.27 to +1.04 accuracy points.

| Resolver mode in `merge-selected-cli` | Correct | Wrong | Abstained | Missed | False detections |
| --- | ---: | ---: | ---: | ---: | ---: |
| Local | 4,558 | 2,658 | 644 | 527 | 988 |
| Contextual | 4,689 | 2,648 | 523 | 527 | 988 |
| Tracker | 4,750 | 2,711 | 399 | 527 | 988 |

The correct identity was in a matched quotation’s candidate set for 6,364 eligible cases on development and 1,529 on the inspected replay. These coverages include boundary misses in the denominators of 8,387 and 1,894. The inspected replay represents 1,697 reference speakers at the profile level when weighted by quotations, and 1,575 after requiring a matched quotation. The gaps identify separate losses from quotation grouping, identity discovery and selection among candidates. Remaining cases include distant aliases with no unambiguous profile, ambiguous short replies and wrong choices in multiparty exchanges. The boundary guard can still split a real continuation or join separate untagged speech after a pause.

### Original confirmation (1,894 eligible quotations)

The original confirmation was opened with `candidate-cli` frozen. It recovered 1,129 correct attributions against 1,336 for the unpublished incumbent. The paired 95% accuracy-difference interval was −16.14 to +23.25 percentage points. The original 25% quality target was unmet.

| Executable | Resolution and merge mode | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `incumbent-cli` | Workspace snapshot, fixed original reader | 518 | 47 | 923 | 406 | 40 |
| `wip-cli` | Unpublished reader, clean six-work refit | 1,336 | 496 | 40 | 22 | 118 |
| `candidate-cli` | Tracker, frozen, original confirmation | 1,129 | 199 | 160 | 406 | 40 |
| BookNLP Big | Stock raw pipeline, original external replay | 1,489 | 405 | 0 | 0 | 175 |

The original BookNLP Big replay gained 360 correct speakers over `candidate-cli`.

### Subsequent probes on the opened cohort

| Executable | Resolution and merge mode | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `v4e-cli` | Contextual, original v4e probe | 1,399 | 257 | 181 | 57 | 70 |
| `v4e-cli` | Tracker, original v4e probe | 1,410 | 256 | 171 | 57 | 70 |
| `boundary-cli` | Tracker, earlier continuation probe | 1,411 | 255 | 171 | 57 | 69 |

### Controlled replay on the inspected cohort (1,894 eligible quotations)

| Executable | Resolution and merge mode | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `incumbent-cli` | Workspace snapshot, fixed original reader | 518 | 47 | 923 | 406 | 40 |
| `wip-cli` | Unpublished reader, clean six-work refit | 1,336 | 496 | 40 | 22 | 118 |
| `merge-selected-cli` | Tracker, frozen | 1,129 | 199 | 160 | 406 | 40 |
| `merge-selected-cli` | Tracker, v4e | 1,410 | 256 | 171 | 57 | 70 |
| `merge-selected-cli` | Tracker, continuation | 1,345 | 241 | 172 | 136 | 62 |
| BookNLP Big | Stock entity, quote and coreference pipeline | 1,489 | 405 | 0 | 0 | 175 |

The selected guard has 270 fewer misses and 216 more correct attributions than frozen merging on this replay. It correctly attributes 234 single-fragment quotations previously subsumed by a longer output line. Among them, 152 have a tag in the repaired output and 14 follow a completed question. Its 95% paired accuracy-difference interval against frozen merging was −2.19 to +14.44 percentage points. It recovers nine more correct speakers and emits 56 fewer false detections than the unpublished reader. BookNLP Big recovers 144 more correct speakers and emits 113 more false detections than the selected guard on the same raw bytes. [BookNLP](https://github.com/booknlp/booknlp)

The intermediate probes used Tracker on the same learned resolver. The compact report improved development precision, while the source-pause requirement recovered additional speakers on the inspected works. These probes informed the choice of the final guard.

| Executable | Cohort and merge variant | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `merge-lab-cli` | Development, initial continuation guard | 4,698 | 2,766 | 402 | 521 | 1,592 |
| `merge-lab-cli` | Inspected, initial continuation guard | 1,411 | 255 | 171 | 57 | 69 |
| `merge-guard-cli` | Development, compact reports | 4,789 | 2,670 | 401 | 527 | 843 |
| `merge-guard-cli` | Inspected, compact reports | 1,320 | 239 | 173 | 162 | 59 |
| `merge-tagged-cli` | Development, compact reports with next-tag check | 4,791 | 2,668 | 401 | 527 | 844 |
| `merge-tagged-cli` | Inspected, compact reports with next-tag check | 1,320 | 239 | 173 | 162 | 59 |

## Fresh confirmation (3,074 eligible quotations)

The two additional complete works were absent from the current fit, both merge-development cohorts and the previously opened holdback. They share one author held out of the six current development works. Other works by that author occur in earlier PDNC and LitBank evaluation. The withheld historical forest saw these works. The clean unpublished refit and the frozen 28-feature model exclude them. BookNLP Big has LitBank training exposure to the author. The two-work interval measures variation across these works.

All fresh comparisons use the selected snapshot and unchanged scorer. The native ceiling is 180 seconds and 262,144 KiB peak RSS per work. The stock BookNLP Big comparison uses six CPU threads per manuscript with a 1,800-second wall ceiling. Each system receives the same complete raw bytes and automatic identity discovery.

| Executable | Resolution and merge mode | Correct | Wrong | Abstained | Missed | False detections |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `incumbent-cli` | Workspace snapshot, fixed original reader | 428 | 148 | 2,306 | 192 | 157 |
| `wip-cli` | Unpublished reader, clean six-work refit | 1,149 | 1,769 | 72 | 84 | 545 |
| `merge-selected-cli` | Tracker, frozen | 1,455 | 1,084 | 343 | 192 | 157 |
| `merge-selected-cli` | Tracker, v4e | 1,412 | 1,165 | 384 | 113 | 494 |
| `merge-selected-cli` | Tracker, continuation | 1,433 | 1,141 | 372 | 128 | 389 |
| BookNLP Big | Stock entity, quote and coreference pipeline | 1,151 | 1,899 | 0 | 24 | 715 |

The selected package had 1,641 attribution errors against 1,925 for the unpublished incumbent, a **14.75% relative reduction**. The paired 95% work interval is +5.19 to +17.74 accuracy points, or 7.79% to 32.65% relative error reduction. False detections fell by 156. The point estimate falls short of the 25% target. The two fresh works share one author, which limits the scope of these intervals.

Compared with frozen merging, the selected package has 64 fewer misses, 22 fewer correct assignments and 232 more false detections. The paired accuracy interval is −2.82 to +0.29 points. Compared with v4e, it has 21 more correct assignments, 105 fewer false detections and 15 additional misses. The correct identity was among the matched candidates for 2,570 of the 3,074 eligible quotations.

The selected package beats BookNLP Big on correct canonical attributions by 282 and on false detections by 326 on these fresh works. Its paired accuracy interval is +8.60 to +10.38 points. BookNLP Big misses 104 fewer eligible quotations and abstains on none. BookNLP Big also wins on correct attributions on the inspected cohort and on the separate BOOKCOREF replay.

## Downstream and historical checks

Correct grounding of shared first-person proposition arguments increased from 160 to 645 of 1,471 on fresh works, from 139 to 539 of 695 on the inspected raw replay, and from 1,398 to 2,832 of 4,676 on development. All three comparisons use `incumbent-cli` as the reference. The diagnostic requires the same predicate span, argument span and role on both sides and checks the argument against the annotated quote speaker.

The selected guard beat the unpublished incumbent on all five historical PDNC folds, with fewer false detections on each fold. This 22-work replay includes the development works. It is a regression check.

| Fold | Eligible | Unpublished correct | Selected correct | Unpublished false detections | Selected false detections |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 4,982 | 2,814 | 2,890 | 1,652 | 1,075 |
| 2 | 7,519 | 3,728 | 4,590 | 1,751 | 1,160 |
| 3 | 4,227 | 2,099 | 2,233 | 1,872 | 1,083 |
| 4 | 5,151 | 2,410 | 2,622 | 1,292 | 695 |
| 5 | 5,879 | 2,570 | 3,304 | 1,553 | 754 |
| Total | 27,758 | 13,621 | 15,639 | 8,120 | 4,767 |

On the three full BOOKCOREF test books with released word token spacing and the official cluster metrics, the selected guard scored 25.65 CoNLL F1. The unpublished incumbent scored 25.19, the workspace 25.03 and frozen merging 25.84. The guard improves on the unpublished incumbent by 0.46 points and loses 0.19 points against frozen merging. The archived automatic coreference outputs remain ahead. BOOKCOREF-finetuned Longdoc scored 67.05, Maverick XL 61.02 and DualCache 52.43. The off-the-shelf Longdoc, DualCache, BookNLP and Maverick XL archives scored 46.63, 42.51, 42.22 and 41.17 respectively. The archive replay uses the same released word-token references. [BOOKCOREF evaluation](https://github.com/SapienzaNLP/bookcoref)

The separate 77-work LitBank attribution replay measures speaker clustering on the prepared release. Automatic Graph output scored 35.57 pooled CoNLL F1 in selected Tracker mode. The released ModernBookNLP Joint predictions scored 77.39 under the same prepared-input scorer. Raw Joint inference was unavailable because the distributed checkpoint download was incomplete. This comparison uses prepared-text speaker clustering and the released external predictions. [ModernBookNLP](https://github.com/gasmichel/ModernBookNLP_QA)

## Package verification

The public Rust and Node checks exercise chapter replacement, later naming, repeated titles, resumed speech, nested narration and separately reported turns. On three complete inspected works and two fresh works, ordinary CLI and explicit Tracker/continuation output agreed byte for byte. The packed Node package matched the same 5,198 dialogue lines, 14,922 mentions and 24,303 propositions after converting its UTF-16 offsets to UTF-8 byte offsets for comparison. Parity covered dialogue speakers, listeners, tag and spoken spans, identity-bearing mentions, proposition speakers and predicate spans, and argument roles, entities and spans. An independent reviewer checked ordinary-input execution, scoring, hidden inputs and artifact provenance.

The selected snapshot passed 207 Rust all-features tests, formatting, strict Clippy, the Rust 1.77 and dependency-free checks, five public corpus checks, the 85% line coverage gate at 85.73%, 27 Node tests, strict TypeScript checks, and a packed offline CJS/ESM consumer smoke test. The fuzz target completed 34,332 runs in 121 seconds. Four tests of frozen scoring also passed. The pinned supply-chain gate passed its advisory, bans, license and source checks. [CI deny version](https://raw.githubusercontent.com/EmbarkStudios/cargo-deny-action/17aeb3c839e42274e2b8adf721c8c65edfdc74dd/Dockerfile)

On a 1,043,965-byte public text, median full chapter reanalysis across nine changes was 758 ms with the selected Rust snapshot and 1,463 ms with the workspace base. The same-revision fast path took 6.64 ms and 0.92 ms respectively across 100,000 lookups. The revision tests verify source occurrence spans and changed speaker and participant assignments.

## Complete processing costs

The pinned single-core timing covers each artifact’s entire raw-text command from startup through JSON serialization. The selected package includes event and proposition extraction. The unpublished reader uses an older output schema. Each cohort reports the median total across five passes and the maximum per-process peak RSS. The Node row includes Node startup and span conversion.

| Artifact and mode | Inspected wall time | Inspected peak RSS | Fresh wall time | Fresh peak RSS |
| --- | ---: | ---: | ---: | ---: |
| `incumbent-cli`, workspace reader | 0.245 s | 8,948 KiB | 0.523 s | 12,244 KiB |
| `wip-cli`, unpublished clean refit | 0.168 s | 6,640 KiB | 0.311 s | 8,640 KiB |
| `merge-selected-cli`, Tracker/frozen | 0.264 s | 10,272 KiB | 0.542 s | 14,744 KiB |
| `merge-selected-cli`, Tracker/v4e | 0.246 s | 10,272 KiB | 0.604 s | 14,912 KiB |
| `merge-selected-cli`, Tracker/continuation | 0.260 s | 10,408 KiB | 0.565 s | 14,928 KiB |
| `narrative-graph-0.4.0.tgz`, public Node API | 0.588 s | 77,740 KiB | 0.931 s | 85,396 KiB |

The selected CLI spent 44.49 ms preparing identity and quote candidates and 8.16 ms decoding across the three inspected works. Across the two fresh works it spent 43.09 ms on preparation and 27.79 ms on decoding. Its fixed scorer weights are embedded. The scorer verifies that the traced document matches ordinary output before it records phase timings.

BookNLP Big completed both fresh works within the ceiling. The two processes spent 29.18 seconds in model preparation and 2,709.66 seconds in raw-text processing through score-compatible output. Peak RSS was 7,015,128 KiB. These totals sum the two per-process measurements. They exclude Python import time and the scoring pass.

## Reproduction

The local runner verifies the frozen source, binary, model and scorer fingerprints. It accepts `development`, `inspected` or `fresh`, and omits per-work output by default. The fresh comparison verifies and replays the sealed BookNLP Big predictions while rerunning native raw-text extraction.

```sh
~/ng-private/resolver-20261202/reproduce-merge.sh fresh
```

The portable evaluator is `tests/corpus/tools/compare_resolvers.py`. The selected source archive, mode wrappers, package and binary receipts, aggregate runs and corpus manifests stay in the private evaluation directory.
