"""Official offline scorer for quotation-level addressee sets. Standard library only."""

import argparse
import json
from collections import defaultdict
from pathlib import Path
from statistics import fmean

from prepare import PROTOCOL, SPLITS


def unique_fields(pairs):
    obj = {}
    for k, value in pairs:
        if k in obj:
            raise ValueError("Duplicate key inside JSON object")
        obj[k] = value
    return obj


def load(path, field):
    rows = {}
    with path.open(encoding="utf-8") as data:
        for n, line in enumerate(data, 1):
            if len(line) > 1_000_000:
                raise ValueError(f"Oversized row at line {n}")
            row = json.loads(line, object_pairs_hook=unique_fields)
            if not isinstance(row, dict):
                raise TypeError(f"Expected an object at line {n}")
            key = row.get("id")
            if not isinstance(key, str) or not key or key in rows:
                raise ValueError(f"Invalid or repeated turn ID at line {n}")
            if field == "predicted" and row.keys() != {"id", "predicted"}:
                raise ValueError(f"Unexpected submission fields at line {n}")
            if field is not None:
                ids = row.get(field)
                if (
                    not isinstance(ids, list)
                    or any(type(x) is not str or not x for x in ids)
                    or len(ids) != len(set(ids))
                ):
                    raise ValueError(
                        f"Expected distinct nonempty string IDs at line {n}"
                    )
                if field == "targets" and not ids:
                    raise ValueError(f"Missing reference at line {n}")
            rows[key] = row
    if not rows:
        raise ValueError("Empty file")
    return rows


def score(inputs, gold, guesses):
    if inputs.keys() != gold.keys() or guesses.keys() != gold.keys():
        raise ValueError(
            "Supply exactly one prediction per eligible turn. Use [] to abstain."
        )
    groups = defaultdict(list)
    for key, row in gold.items():
        book, turn = key.split("/", 1)
        if not book or not turn:
            raise ValueError("Invalid book/turn ID")
        roster = inputs[key]["cast"].keys()
        true = set(row["targets"])
        predicted = set(guesses[key]["predicted"])
        if not true or not true <= roster or not predicted <= roster:
            raise ValueError(f"Unrecognized roster ID or empty key for {key}")
        f1 = 2 * len(true & predicted) / (len(true) + len(predicted))
        breakdowns = ("all", "multi" if len(true) > 1 else "single", row["kind"])
        for section in breakdowns:
            groups[section].append((book, f1, predicted == true, bool(predicted)))

    def metrics(items):
        by_book = defaultdict(list)
        for book, f1, exact, covered in items:
            by_book[book].append(f1)
        return {
            "turns": len(items),
            "books": len(by_book),
            "book_macro_set_f1": fmean(fmean(scores) for scores in by_book.values()),
            "turn_mean_set_f1": fmean(x[1] for x in items),
            "exact_set_accuracy": fmean(x[2] for x in items),
            "coverage": fmean(x[3] for x in items),
        }

    return {section: metrics(items) for section, items in sorted(groups.items())}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dataset", type=Path)
    parser.add_argument("predictions", type=Path)
    args = parser.parse_args()
    try:
        folder = args.dataset
        meta = json.loads((folder / "partition.json").read_text())
        if meta["protocol"] != PROTOCOL or meta["split"] not in SPLITS:
            raise ValueError("Unknown protocol or partition")
        examples = load(folder / "inputs.jsonl", None)
        if "sample" in meta:
            if (
                meta["split"] != "dev"
                or meta["sample"] != "pilot-8"
                or len(examples) != 32
            ):
                raise ValueError("Invalid pilot partition")
        elif len(examples) != meta["counts"]["scored"]:
            raise ValueError("Partition size does not match preparation record")
        report = score(
            examples,
            load(folder / "gold.jsonl", "targets"),
            load(args.predictions, "predicted"),
        )
        print(
            json.dumps(
                {
                    "protocol": PROTOCOL,
                    "split": meta["split"],
                    "sample": meta.get("sample", "full"),
                    "scores": report,
                },
                indent=2,
            )
        )
    except (OSError, KeyError, ValueError) as error:
        parser.error(str(error))
