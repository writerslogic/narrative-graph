"""Propose recipient sets for Graph dialogue using a local, prepared training partition."""

import argparse
import json
from pathlib import Path

from evaluate import load
from prepare import PROTOCOL
from rank import encode, infer
from speakers import inferred_rows
from whole import analyze, project


def turns(data, scene):
    doc = scene["read"]["document"]
    cast = {
        person["id"]: person["id"].replace("_", " ") for person in doc["characters"]
    }
    for turn in scene["turns"]:
        for actor in [
            turn["line"]["speaker"],
            turn["line"]["listener"],
            *turn["addressees"],
        ]:
            if actor:
                cast.setdefault(actor, actor.replace("_", " "))
    for i, line in enumerate(doc["dialogue"]["lines"]):
        spans = line["spoken_spans"]
        start, end = spans[0][0], spans[-1][1]
        yield (
            {
                "id": f"document/{i}",
                "cast": cast,
                "turn": data[start:end].decode(),
                "before": data[max(0, start - 512) : start].decode(errors="ignore"),
                "after": data[end : end + 512].decode(errors="ignore"),
                "spans": [[a - start, b - start] for a, b in spans],
            },
            spans,
        )


def propose(root, data, scene):
    queries = list(turns(data, scene))
    rows = {row["id"]: row for row, _ in queries}
    docs = {doc["id"]: doc for doc in project(data, scene, queries)}
    if not queries:
        return
    automatic = dict(inferred_rows(rows, docs))
    query = encode(automatic, docs, True, False)
    if not len(query[0]):
        predictions = ({"id": k, "predicted": []} for k in rows)
    else:
        meta = json.loads((root / "train/partition.json").read_text())
        if meta["protocol"] != PROTOCOL or meta["split"] != "train" or "sample" in meta:
            raise ValueError("Expected the complete training partition")
        train = load(root / "train/inputs.jsonl", None)
        evidence = load(root / "train-full.jsonl", None)
        if train.keys() != evidence.keys() or len(train) != meta["counts"]["scored"]:
            raise ValueError("Incomplete training material")
        if any(
            "left" not in doc or doc["line"].get("supplied")
            for doc in evidence.values()
        ):
            raise ValueError("Rebuild training evidence with whole.py")
        training = encode(dict(inferred_rows(train, evidence)), evidence, True, False)
        labels = load(root / "train/gold.jsonl", "targets")
        predictions = infer(training, query, labels, "group")
    for line, item in zip(scene["turns"], predictions, strict=True):
        key = item["id"]
        yield {
            "span": line["line"]["span"],
            "speaker": automatic[key]["speaker"],
            "supported_addressees": line["addressees"],
            "proposed_addressees": item["predicted"],
        }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("training", type=Path)
    parser.add_argument("manuscript", type=Path)
    args = parser.parse_args()
    data = args.manuscript.read_bytes()
    for row in propose(args.training, data, analyze(args.executable, data)):
        print(json.dumps(row))
