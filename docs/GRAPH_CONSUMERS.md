# Narrative Graph consumers

`DocumentAnalysis` is the document evidence contract. `analyze_document` and
`analyze_document_in` run extraction in Rust. The Node binding exposes that same
analysis with UTF-16 spans and the package’s JavaScript field casing. Rust values,
Rust JSON, and CLI document JSON use UTF-8 byte spans. A span addresses the exact
input passed to the extractor. When a consumer masks markup, it must use the
masked text supplied to Graph and retain the source mapping.

| Consumer | Read or install evidence | Revision and scope |
| --- | --- | --- |
| Narrative Lens | `set_graph_document` accepts a whole-manuscript `DocumentAnalysis`. Its local fallback analyzes a scene with the same upstream engine. | Validates the expected revision, source digest and structured ranges. Uses voice evidence to distinguish live testimony, thought and embedded text. `set_graph_feedback` checks the scene text revision and retains its mechanical measurements. |
| BluePencil | `AnalysisEngine::set_graph_document` installs a precomputed document. `set_evidence` and its JavaScript `setEvidence` entry remain available. | Checks the expected revision and the retained name, dialogue and structured ranges. The JavaScript setter accepts Rust JSON. `set_graph_feedback` reruns extraction on current masked prose. |
| StoryLogic | `extract_graph_evidence` projects Graph aggregates, endings, knowledge and dialogue for storage. | Stores source revision and local anchors. A spoken turn can support multiple live recipients. Aggregate-only passes use a smaller operation. |

`set_graph_document` means installing a specific upstream artifact on the current
revision. `analyze_document` means reading source text. `extract_graph_evidence`
means StoryLogic’s narrower projection for its existing persistence model.
Those operations have different contracts.

Graph accepts mention, speaker and addressee feedback through `Context` and the Node
resolved-evidence argument. An addressee proposal must match a complete spoken range
and an existing canonical or uniquely named character. It can fill an open role.
Conflicting equally confident proposals leave the role unresolved. Installed roles
carry supplied provenance. Consumers provide the expected text revision before
reanalysis. StoryLogic already resolves saved author aliases for Lens, and uses the
same cast in its BluePencil manuscript overview. Shared aliases and aliases that
match a cast member’s primary name are excluded from automatic name corrections.
Source-scoped author coreference
feeds Lens through scene Graph analyses. Both the corrected mention and its antecedent
must match their saved source revisions and byte spans. The author annotation
store rejects a second identity link for the same mention.

`analyzeDocumentAsyncNapi` runs the same document analysis and offset conversion on
the libuv worker pool. Applications can keep the last complete revision visible while
recomputing and install evidence only if the source revision still matches.
StoryLogic's analysis-progress events carry the request ID and current stage. Once
Lens produces findings, the active dialog can show up to five messages while the
report finishes. Actions are available after the final report passes the saved-source
checks.

WARM is the retrieval layer. A passage hit includes the source ID, revision and byte range.
Reopen and verify the hit before using it as evidence. Keep retrieval scores out of
speaker confidence and factuality. StoryLogic keeps a single mutable retrieval index
operation at a time and can run a bounded lexical scan on its existing fallback path.
The background index build ingests saved sources and checkpoints the index without
running a query.
Its WARM embedder reserves a core for interactive work on multicore machines. WARM’s
local-model runtime tries compiled-in CUDA or Metal and falls back to CPU if device
initialization fails. This does not change the backend used by StoryLogic’s existing
`.hmsemb` passage index.

Structured training uses a separate experimental head. The document API returns
the extractor’s own source-anchored evidence and provenance.
