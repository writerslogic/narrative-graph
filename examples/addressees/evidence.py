"""Collect local Graph predictions. No speaker IDs, recipient labels or rosters are sent to Graph."""

import argparse
import json
import subprocess
import sys
from pathlib import Path


def extract(row, output):
    start = len(row["before"].encode())
    spans = [(start + i, start + j) for i, j in row["spans"]]
    lines = output["dialogue"]["lines"]

    def overlap(line):
        return sum(
            max(0, min(end, b) - max(a, begin))
            for a, b in spans
            for begin, end in line["spoken_spans"]
        )

    line = max(lines, key=overlap, default=None)
    if line is None or not overlap(line):
        line = {}
    prior = max(
        (q for q in lines if q["span"][1] <= spans[0][0]),
        key=lambda q: q["span"][1],
        default={},
    )
    reply = min(
        (q for q in lines if q["span"][0] >= spans[-1][1]),
        key=lambda q: q["span"][0],
        default={},
    )
    selected = {
        p.get(role) for p in (prior, line, reply) for role in ["speaker", "listener"]
    } - {None}
    profiles = [
        {"id": p["id"], "aliases": p["aliases"]}
        for p in output["characters"]
        if p["id"] in selected
    ]

    def roles(line):
        return {
            k: line.get(k)
            for k in [
                "listener",
                "listener_confidence",
                "speaker",
                "confidence",
                "supplied",
            ]
        }

    return {
        "id": row["id"],
        "line": roles(line),
        "cast": profiles,
        "prior": roles(prior),
        "reply": roles(reply),
    }


def predict(row, executable):
    data = (row["before"] + row["turn"] + row["after"]).encode()
    result = subprocess.run(
        [executable, "document", "-"], input=data, capture_output=True, check=True
    )
    return extract(row, json.loads(result.stdout))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    args = parser.parse_args()
    for line in sys.stdin:
        print(json.dumps(predict(json.loads(line), args.executable)))
