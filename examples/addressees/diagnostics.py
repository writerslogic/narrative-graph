"""Aggregate speaker resolution and receiver-set diagnostics for development only."""

import argparse
import json
from collections import Counter
from pathlib import Path

from evaluate import load, score
from rank import candidates
from speakers import inferred_rows


def report(dev, evidence, solutions):
    folder = Path(dev)
    if json.loads((folder / "partition.json").read_text())["split"] != "dev":
        raise ValueError("Only development data are permitted for error analysis")
    inputs = load(folder / "inputs.jsonl", None)
    rows = load(evidence, None)
    if inputs.keys() != rows.keys() or any(
        d["line"].get("supplied") for d in rows.values()
    ):
        raise ValueError("Require one automatic Graph document per input")
    refs = load(folder / "gold.jsonl", "targets")
    guesses = dict(inferred_rows(inputs, rows))
    counts = Counter()
    for k, r in inputs.items():
        raw = rows[k]["line"].get("speaker")
        mapped = guesses[k]["speaker"]
        counts["eligible"] += 1
        counts["has_graph_id"] += int(bool(raw))
        counts["mapped_to_cast"] += int(mapped is not None)
        counts["correct_speaker"] += int(mapped == r["speaker"])
        counts["correct_pair"] += int(
            mapped == r["speaker"] and guesses[k]["previous"] == r["previous"]
        )

    def metric(system):
        return 100 * score(inputs, refs, system)["all"]["book_macro_set_f1"]

    limits = {}
    manuscript = any("left" in doc for doc in rows.values())
    for history in [True] if manuscript else [True, False]:
        for given, track in [(True, "given"), (False, "auto")]:
            stamp = track + (
                "-manuscript" if manuscript else "-history" if history else "-window"
            )
            pool = {
                k: set(ids)
                for k, ids, _, _ in candidates(
                    inputs if given else guesses, rows, history, False
                )
            }
            best = {
                k: {"predicted": list(pool[k] & set(y["targets"]))}
                for k, y in refs.items()
            }
            limits[stamp] = metric(best)

    def compare(system):
        def fix(multiple):
            ideal = {
                k: {"predicted": ref["targets"]}
                if (len(ref["targets"]) > 1) == multiple
                else system[k]
                for k, ref in refs.items()
            }
            return metric(ideal)

        return {
            "observed": metric(system),
            "perfect_single": fix(False),
            "perfect_multi": fix(True),
        }

    normalized = {path.stem: compare(load(path, "predicted")) for path in solutions}
    return {
        "speakers": dict(counts),
        "oracle_candidate_selection": limits,
        "diagnostics": normalized,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dev", type=Path)
    parser.add_argument("records", type=Path)
    parser.add_argument("systems", nargs="+", type=Path)
    args = parser.parse_args()
    print(json.dumps(report(args.dev, args.records, args.systems), indent=2))
