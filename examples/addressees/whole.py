"""Align marked UTF-8 dialogue to Narrative Graph's complete, unhinted scene."""

import argparse
import ast
import hashlib
import json
import subprocess
from bisect import bisect_left
from pathlib import Path

from audience import resolve, roster
from evaluate import load
from evidence import extract
from prepare import INDEX, INDEX_SHA256, partition, read_csv

RADIUS = 24


def books(source, split):
    index = source / INDEX
    if hashlib.sha256(index.read_bytes()).hexdigest() != INDEX_SHA256:
        raise ValueError("Require the pinned corpus index")
    rows = read_csv(index)
    groups = partition(rows)
    for i, record in enumerate(rows, 1):
        if groups[record["Author Code"]] == split:
            yield f"b{i:02}", source / "data" / record["Folder Name"]


def project(data, scene, prompts):
    read = scene["read"]
    if read["gaps"]:
        raise ValueError("Incomplete Graph coverage")
    doc = read["document"]
    lines = doc["dialogue"]["lines"]
    if any(line["supplied"] for line in lines):
        raise ValueError("Expected an automatic read")
    if not prompts:
        return
    profiles = {r["id"]: r for r in doc["characters"]}
    exact, tokens = roster(prompts[0][0]["cast"])
    identities = {}

    def identity(name):
        if name and name not in identities:
            profile = [profiles[name]] if name in profiles else []
            identities[name] = resolve(
                {"line": {"listener": name}, "cast": profile}, exact, tokens
            )[0]
        return identities.get(name)

    voices = [
        (
            identity(q["speaker"]),
            identity(q["listener"]),
            bool(q["tag_span"]),
            q["confidence"] or 0,
            [identity(a) for a in turn["addressees"]],
        )
        for q, turn in zip(lines, scene["turns"], strict=True)
    ]
    starts = [line["span"][0] for line in lines]
    if starts != sorted(starts):
        raise ValueError("Graph dialogue must be in source order")
    for row, spans in prompts:
        start = spans[0][0]
        end = spans[-1][1]
        if (
            data[start:end] != row["turn"].encode()
            or [[a - start, b - start] for a, b in spans] != row["spans"]
        ):
            raise ValueError("Input bytes or quotation offsets changed")
        i = bisect_left(starts, start)
        while i and lines[i - 1]["span"][1] > start:
            i -= 1
        j = bisect_left(starts, end)
        local = lines[max(0, i - 1) : j + 1]
        selected = {q[k] for q in local for k in ["speaker", "listener"]}
        local_doc = {
            "dialogue": {"lines": local},
            "characters": [
                profiles[k] for k in sorted(selected - {None}) if k in profiles
            ],
        }
        out = extract(dict(row, before="", spans=spans), local_doc)
        out["left"] = voices[max(0, i - RADIUS) : i][::-1]
        out["right"] = voices[j : j + RADIUS]
        out["current"] = voices[i:j]
        yield out


def analyze(executable, data):
    result = subprocess.run(
        [executable, "scene", "-"], input=data, stdout=subprocess.PIPE, check=True
    )
    return json.loads(result.stdout)


def collect(source, executable, root, split):
    prompts = load(root / split / "inputs.jsonl", None)
    for book, folder in books(source, split):
        data = (folder / "novel_text.txt").read_bytes()
        scene = analyze(executable, data)
        spans = {
            r["quoteID"]: sorted(ast.literal_eval(r["quoteByteSpans"]))
            for r in read_csv(folder / "quotation_info.csv")
        }
        queries = [
            (row, spans[key.split("/")[1]])
            for key, row in prompts.items()
            if key.startswith(book + "/")
        ]
        for item in project(data, scene, queries):
            print(json.dumps(item))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("executable", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("split", choices=("train", "dev"))
    args = parser.parse_args()
    collect(args.source, args.executable, args.data, args.split)
