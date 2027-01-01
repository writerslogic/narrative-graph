"""Prepare only a requested PDNC partition. No network or model calls."""

import argparse
import ast
import csv
import hashlib
import json
from collections import Counter
from pathlib import Path

INDEX = "PDNC-Novel-Index.csv"
INDEX_SHA256 = "1a0f38e68dc57ada0c1d4e7fe6049e2286ddc01b67ff4d68b7c9a6c637588f40"
PROTOCOL = "PDNC-addressee-v1"
SPLITS = ("train", "dev", "test")


def partition(index):
    authors = {row["Author Code"] for row in index}
    if (
        "" in authors
        or len(authors) != 19
        or len({row["Folder Name"] for row in index}) != 28
    ):
        raise ValueError("Unexpected PDNC author or book inventory")
    ordered = sorted(
        authors, key=lambda a: hashlib.sha256(f"{PROTOCOL}/{a}".encode()).digest()
    )
    return (
        dict.fromkeys(ordered[:12], "train")
        | dict.fromkeys(ordered[12:15], "dev")
        | dict.fromkeys(ordered[15:], "test")
    )


def read_csv(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def book_examples(book, folder, counts):
    people = read_csv(folder / "character_info.csv")
    cast = {r["Main Name"]: r["Character ID"] for r in people}
    if (
        len(cast) != len(people)
        or len(set(cast.values())) != len(people)
        or not all(cast.values())
    ):
        raise ValueError("Each name and character ID must be unique within a book")
    roster = {cid: name for name, cid in cast.items()}
    quotes = read_csv(folder / "quotation_info.csv")
    raw = (folder / "novel_text.txt").read_bytes()
    turns = []
    for row in quotes:
        spans = sorted(ast.literal_eval(row["quoteByteSpans"]))
        if not spans or any(not 0 <= i < j <= len(raw) for i, j in spans):
            raise ValueError("Quotation outside the book")
        for i, j in spans:
            raw[i:j].decode()
        turns.append((spans[0][0], row["quoteID"], spans[-1][1], row, spans))
    previous = None
    for start, qid, end, row, spans in sorted(turns, key=lambda t: t[:2]):
        counts["total"] += 1
        prior = previous
        speaker = previous = cast.get(row["speaker"])
        targets = ast.literal_eval(row["addressees"])
        if not isinstance(targets, list) or any(type(t) is not str for t in targets):
            raise ValueError("Malformed addressee list")
        if not targets:
            counts["empty"] += 1
        elif speaker is None:
            counts["unmapped_speaker"] += 1
        elif not set(targets) <= cast.keys():
            counts["unmapped_target"] += 1
        else:
            kind = row["quoteType"].lower()
            if kind not in ("explicit", "anaphoric", "implicit"):
                kind = "other"
            left = raw[max(0, start - 512) : start].decode(errors="ignore")
            right = raw[end : end + 512].decode(errors="ignore")
            prompt = {
                "id": f"{book}/{qid}",
                "speaker": speaker,
                "previous": prior,
                "cast": roster,
                "before": left,
                "turn": raw[start:end].decode(),
                "after": right,
                "spans": [[a - start, b - start] for a, b in spans],
            }
            gold = {
                "id": prompt["id"],
                "kind": kind,
                "targets": sorted({cast[t] for t in targets}),
            }
            counts["scored"] += 1
            counts["multiple"] += len(gold["targets"]) > 1
            yield prompt, gold


def prepare(source, split, directory):
    path = source / INDEX
    if hashlib.sha256(path.read_bytes()).hexdigest() != INDEX_SHA256:
        raise ValueError("PDNC index differs from the pinned release")
    rows = read_csv(path)
    groups = partition(rows)
    counts = Counter()
    directory.mkdir(parents=True, exist_ok=False)
    with (
        (directory / "inputs.jsonl").open("w", encoding="utf-8") as inputs,
        (directory / "gold.jsonl").open("w", encoding="utf-8") as labels,
    ):
        for n, row in enumerate(rows, 1):
            if groups[row["Author Code"]] != split:
                continue
            counts["books"] += 1
            folder = source / "data" / row["Folder Name"]
            for prompt, gold in book_examples(f"b{n:02}", folder, counts):
                print(json.dumps(prompt, ensure_ascii=False), file=inputs)
                print(json.dumps(gold), file=labels)
    meta = {"protocol": PROTOCOL, "split": split, "counts": dict(counts)}
    (directory / "partition.json").write_text(json.dumps(meta, indent=2) + "\n")
    print(split, dict(counts))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("split", choices=SPLITS)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    prepare(args.source, args.split, args.directory)
