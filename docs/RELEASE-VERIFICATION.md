# Branch and release verification

On 2026-12-01, local and remote `main` were at `382129b`, the merge of PR #49. The manifests declared 0.3.2. GitHub, npm, and crates.io all reported 0.3.1 as the latest release, and the remote tag list ended at `v0.3.1`. PR #47's merge commit, `cb92527`, identifies the 0.3.2 release-only tree that preceded PR #49. [PR #49](https://github.com/writerslogic/narrative-graph/pull/49) · [GitHub release](https://github.com/writerslogic/narrative-graph/releases/tag/v0.3.1) · [npm](https://www.npmjs.com/package/narrative-graph) · [crates.io](https://crates.io/crates/narrative-graph)

## Branch disposition

Ten verified superseded branches were deleted from the remote in one atomic,
lease-checked update. Every exact tip is preserved in the local
`refs/archive/origin/<branch>` namespace. Remote main, dependency PR heads,
and the three unique WIP branches remain available.


| Branches | Verified disposition |
| --- | --- |
| `chore/deps-2026-11-28`, `feat/chinese-pack`, `feat/narrative-evidence`, `feat/real-text-recall`, `release/v0.3.2`, `test/real-text-eval` | Tips are ancestors of `382129b`. |
| `feat/document-analysis`, `feat/local-student` | Trees are identical to the squash merge trees `f289608` and `9147d60`, respectively. |
| `release/v0.3.0`, `release/v0.3.1` | The sole unmatched tip on each branch is patch-equivalent to a commit on main. |
| `wip/adoption-stash`, `wip/chinese-improvement` | Keep the branch refs. They preserve unique narrator alias and Chinese extraction work that remains unevaluated against main. |
| `wip/joint-attribution` | Keep the branch ref. Its single unique commit, `4670f9c`, preserves joint decoding, cast remapping, and the optional agreement filter. It requires a withheld speaker model to build. The prior joint scores used a model exposed to their evaluation works. A production port requires a build independent of that model, verified provenance for the remaining learned components, and fresh work-disjoint evidence. |

The four open dependency PRs had green checks and a required approving review. The repository reported no in-progress Actions runs at verification time. [PR #44](https://github.com/writerslogic/narrative-graph/pull/44) · [PR #45](https://github.com/writerslogic/narrative-graph/pull/45) · [PR #46](https://github.com/writerslogic/narrative-graph/pull/46) · [PR #48](https://github.com/writerslogic/narrative-graph/pull/48)

## 0.4.0 candidate

The candidate declares 0.4.0 in Cargo, npm and the npm lockfile. Both registries
have no upload under this version. A release would include the unpublished
single-package changes developed for 0.3.2.

The all-feature Rust test and Clippy gates passed, as did the Rust 1.77
default build, public corpus snapshots and dependency-free graph check.
Line coverage was 87.48%, above the 85% gate. The all-feature dependency
audit passed. The 120-second nightly fuzz run completed 149,805 executions
without a crash or assertion failure. The frozen crate passed packaging and
compile-through dry run. One packed npm
archive loaded on all four Linux targets through offline installation, with
CJS, ESM, strict TypeScript, UTF-16 spans and chapter cache exercised.
Native pack loads on macOS and Windows require the release matrix. The
unified workflow verifies the crate and all eight npm targets before either
registry job can run. Neither registry has received the candidate.

Release qualification remains blocked by end-to-end role and causal
recovery, by qualification of any learned replacement for the withheld
speaker model, and by the remaining target checks. Publishing requires
authorization. [Evaluation](./EVALUATION.md#frozen-040-candidate)

### Proposition utility follow-up

The revised candidate preserves all legacy fields in 182 of 182 compared
documents. Both Graph binaries were rescored with corrected PropBank tree
heights and one-to-one matches.

| Development gate | Previous candidate | Revised candidate |
| --- | ---: | ---: |
| Exact argument spans | 2,136 / 7,073 | 2,305 / 7,073 |
| Overlapping argument spans | 2,826 / 7,073 | 2,974 / 7,073 |
| Exact location arguments | 0 / 274 | 31 / 274 |
| Exact time arguments | 9 / 490 | 45 / 490 |
| Source-annotated cross-scene links through the same private Lens build | 2 / 4 | 4 / 4 |
| Cross-passage links from the nonlinear raw prose | 0 / 1,310 | 0 / 1,310 |

The seven source-annotated examples include one expected explicit cause and
three expected Lens-derived links. The revised candidate produced no false
positives. On the nonlinear cohort, supplying gold chronology to candidate
evidence or supplying gold results alone recovered zero links. Supplying
gold prerequisites with their results recovered 1,011 links with 133 false
positives. Adding gold chronology recovered 1,233 with 177 false positives.

Rust tests, Clippy, Rust 1.77, the public corpus tests, the default dependency
check, coverage, the dependency audit and 77,337 fuzz executions passed. The
packed crate compiled locally. One npm archive passed offline installation,
strict TypeScript checks and native loads on the four Linux targets. The
nonlinear causal gate and native macOS and Windows package checks remain
open. The candidate remains unpublished.

## Reproduce the checks

```sh
git ls-remote --heads --tags origin
git for-each-ref --format='%(refname) %(objectname)' refs/archive/origin
git diff --exit-code 20f0d44 f289608
git diff --exit-code 3f65cc4 9147d60
git cherry 382129b refs/archive/origin/release/v0.3.0
git cherry 382129b refs/archive/origin/release/v0.3.1
git rev-list --left-right --count 382129b...origin/wip/joint-attribution
gh pr list --state open --json number,headRefOid,reviewDecision,statusCheckRollup
gh api repos/writerslogic/narrative-graph/branches/main/protection \
  --jq .required_pull_request_reviews.required_approving_review_count
gh run list --status in_progress
gh repo view --json latestRelease
npm view narrative-graph dist-tags versions --json --registry https://registry.npmjs.org
cargo search narrative-graph --limit 1
```
