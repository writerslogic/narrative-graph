# Propose dialogue addressees with Narrative Graph

Use this optional Python reader with the Narrative Graph CLI to estimate who hears each line of dialogue. It can use later replies, so run it after a scene is complete. The reader trains locally and makes no network or model-service calls. No corpus, fitted weights or new Rust or Node dependencies are bundled.

## Read a manuscript

Install the Graph CLI with `cargo install narrative-graph --locked --features cli --version 0.12.2` or build it from the matching release. npm users also need this executable. Install Python 3.12 and uv. In a fresh environment, allow uv to install the listed dependencies once. After that you can pass `--offline` to uv.

Obtain the [Project Dialogism Novel Corpus](https://github.com/Priya22/project-dialogism-novel-corpus) at revision `e507a27b89a85c1e9710a897ad0b3f5a9ad73dc4` under its data license. Keep your training files and manuscript private. Run the following commands from this directory.

```bash
set -eu
umask 077
export OMP_NUM_THREADS=6 OPENBLAS_NUM_THREADS=1
study() { uv run --no-project --python 3.12 --with scikit-learn==1.10.0 --with numpy==2.6.0 python "$@"; }
exe=$(command -v narrative-graph)
corpus=/absolute/path/to/PDNC
data=/absolute/path/to/new-directory
mkdir -m700 "$data"
study prepare.py "$corpus" train "$data/train"
study whole.py "$corpus" "$exe" "$data" train > "$data/train-full.jsonl"
study read.py "$exe" "$data" manuscript.txt > "$data/proposals.jsonl"
```

Reuse the prepared training files for other manuscripts. Each invocation fits the set predictor in memory. A document with no dialogue produces no rows. A read with coverage gaps fails so that missing text cannot be mistaken for silence.

For each Graph line, the reader emits one JSON object. For example, a later reply could suggest a second recipient.

```json
{"span":[0,19],"speaker":"nora","supported_addressees":["dave"],"proposed_addressees":["dave","lee"]}
```

The half-open span uses UTF-8 bytes in the original file. The character IDs belong to that document. The speaker can be null. An empty proposal means no candidate was found. Preserve supported addressees as evidence. Treat proposals as predictions, including when a proposal omits a supported listener.

## Reproduce the development comparison

These experiments used Graph 0.12.0. The 0.12.1 package adds the reader and keeps the same scene analysis. In the automatic-speaker control, reading isolated windows with prior turn history scored 52.34. Switching to full-manuscript identities and nearby replies raised the score to 68.81. Both runs used marked quotations and a supplied roster. The speaker alternatives in the soft track are a separate diagnostic. The manuscript command uses the simpler automatic track.

Use the training files above. The diagnostic runs require a complete development partition. Run each command from this directory.

```bash
study -m unittest -q
study prepare.py "$corpus" dev "$data/dev"
study whole.py "$corpus" "$exe" "$data" dev > "$data/dev-full.jsonl"
for track in auto given soft; do
    study run.py "$data" "$corpus" --track "$track" --history --manuscript > "$data/$track.jsonl"
    study evaluate.py "$data/dev" "$data/$track.jsonl" > "$data/$track.json"
done
```

The scorer averages recipient-set F1 across turns in each book, then weights books equally. Exact set accuracy counts turns where the complete predicted set matches. Models learn from 23,027 training turns. Development covers 5,315 eligible turns from four author-disjoint development books, including 2,570 with multiple recipients. These experiments used the same development material repeatedly. The test set remains reserved.

| Inputs | Book-macro F1 | One recipient | Multiple recipients | Exact set % |
|---|---:|---:|---:|---:|
| Automatic speakers, full Graph manuscript | 68.81 | 76.60 | 58.18 | 36.80 |
| Automatic speakers with alternatives, full Graph manuscript | 68.83 | 76.28 | 58.47 | 36.65 |
| Supplied speakers, full Graph manuscript | 83.04 | 94.56 | 66.92 | 54.94 |

The PDNC runs have marked quotations, the roster, and the order of eligible turns. Automatic inference replaces both speaker fields before computing features. The given track consumes the annotated current and previous speakers. The soft control trains a second speaker model using author-blocked predictions. The direct automatic reader avoids that extra training. Scores for marked turns with a roster cannot establish performance for raw manuscripts.

For the narrower context control, use a separate data directory with the same prepared splits. Generate each cache with `study evidence.py "$exe" < "$data/$split/inputs.jsonl" > "$data/$split-full.jsonl"` and omit `--manuscript`. Graph then reads only the marked turn and up to 512 bytes on either side, retaining prior inferred speakers through the ranker. That automatic run scored 52.34. The full read also uses identities across the manuscript and up to 24 preceding and following Graph lines. The improvement combines these changes. The benchmark’s isolated-window score uses its own input conditions.

## Which recipients can the reader recover?

Run `study diagnostics.py "$data/dev" "$data/dev-full.jsonl" "$data/auto.jsonl"` after scoring. This command uses development answers only for analysis. It intersects each proposed candidate pool with the correct set to measure the best possible selection from that pool.

The automatic candidate ceiling was **85.57**, compared with **98.61** using supplied speakers. Graph returned a speaker identity for 5,248 of 5,315 turns. The name resolver could link 3,898 to a roster member and got 3,127 right. Only 1,999 current and previous speaker pairs matched. To reach 90 the automatic reader must recover additional eligible people. A better ranking of the current candidates alone cannot do it.
