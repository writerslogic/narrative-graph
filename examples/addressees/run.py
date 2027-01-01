"""Fit on train, emit predictions for dev. Evaluation is a separate command."""

import argparse
import hashlib
import json
from pathlib import Path

from attribution import repair
from evaluate import load
from prepare import INDEX, INDEX_SHA256, PROTOCOL, partition, read_csv
from rank import encode, infer
from speakers import inferred_rows


def development_data(root, source, track, manuscript=False):
    index = source / INDEX
    if hashlib.sha256(index.read_bytes()).hexdigest() != INDEX_SHA256:
        raise ValueError("Require the pinned corpus index")
    novels = read_csv(index)
    memberships = partition(novels)
    authors = sorted(a for a, s in memberships.items() if s == "train")
    groups = {
        f"b{i:02}": authors.index(row["Author Code"]) % 4
        for i, row in enumerate(novels, 1)
        if row["Author Code"] in authors
    }

    def dataset(split):
        loc = root / split
        meta = json.loads((loc / "partition.json").read_text())
        if meta["protocol"] != PROTOCOL or meta["split"] != split or "sample" in meta:
            raise ValueError("Expected a full train or dev partition")
        prompts = load(loc / "inputs.jsonl", None)
        expected = {
            f"b{i:02}"
            for i, row in enumerate(novels, 1)
            if memberships[row["Author Code"]] == split
        }
        if {k.split("/")[0] for k in prompts} != expected or len(prompts) != meta[
            "counts"
        ]["scored"]:
            raise ValueError("Partition inventory differs from the protocol")
        if track in {"text", "blind"}:
            return prompts, {k: {"line": {}, "cast": []} for k in prompts}
        docs = load(root / f"{split}-full.jsonl", None)
        if docs.keys() != prompts.keys():
            raise ValueError("Graph evidence must cover the entire partition")
        if any(("left" in doc) != manuscript for doc in docs.values()):
            raise ValueError("Graph context must match --manuscript")
        if any(doc["line"].get("supplied") for doc in docs.values()):
            raise ValueError("Regenerate Graph evidence without speaker hints")
        return prompts, docs

    train, a = dataset("train")
    dev, b = dataset("dev")
    if track == "auto":
        train = dict(inferred_rows(train, a))
        dev = dict(inferred_rows(dev, b))
    elif track in ["repair", "soft", "blind"]:
        # Only the ranker trained on other training authors can produce a training row's speaker.
        train, dev = repair(train, a, dev, b, groups, True)
    return (train, a), (dev, b)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "data", type=Path, help="Private directory with train and dev folders"
    )
    parser.add_argument(
        "corpus", type=Path, help="Public index directory, for author blocking"
    )
    parser.add_argument(
        "--track",
        choices=("given", "text", "auto", "repair", "soft", "blind"),
        required=True,
    )
    parser.add_argument("--history", action="store_true")
    parser.add_argument("--decoder", choices=("group", "flat"), default="group")
    parser.add_argument(
        "--manuscript",
        action="store_true",
        help="Use whole.py evidence including future dialogue",
    )
    args = parser.parse_args()
    if args.manuscript and (not args.history or args.track in {"text", "blind"}):
        parser.error("Manuscript experiments require Graph and --history")
    if args.track not in {"given", "text"} and not args.history:
        parser.error(
            "Automatic comparisons use earlier inferred turns. Supply --history."
        )
    train, dev = development_data(args.data, args.corpus, args.track, args.manuscript)
    labels = load(args.data / "train/gold.jsonl", "targets")
    train_data = encode(*train, args.history, args.track in {"soft", "blind"})
    dev_data = encode(*dev, args.history, args.track in {"soft", "blind"})
    for row in infer(train_data, dev_data, labels, args.decoder):
        print(json.dumps(row))


if __name__ == "__main__":
    main()
