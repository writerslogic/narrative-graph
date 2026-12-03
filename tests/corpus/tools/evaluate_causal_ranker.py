"""Test work-held-out causal rankings over Graph's raw proposition pairs."""

import argparse
import json
import re
import tempfile
from collections import Counter
from pathlib import Path

import numpy as np

from calibrate_event_records import fit, probability
from evaluate_caters import byte_offsets, matching_anchors, works
from evaluate_event_records import extract_with_syntax, metrics, paired_interval, predicted_records
from prepare_dependency_syntax import load_parser, syntax_tokens


CUES = re.compile(r"\b(?:because|consequently|therefore|as a result|which caused|resulted in)\b", re.I)
CAUSATIVES = re.compile(r"(?:caus|forc|allow|enabl|prevent|trigger|prompt|result)(?:e|es|ed|s|ing)?", re.I)
KINDS = ("action", "state", "state_change", "communication", "belief", "intention")
THRESHOLDS = (0.005, 0.01, 0.02, 0.05, 0.10, 0.20)


def pair_features(text, doc, rows):
    active = {
        anchor: p for anchor, p in rows.items()
        if (p["factuality"], p["modality"], p["polarity"]) == ("asserted", "actual", "asserted")
    }
    source = text.encode("utf8")
    starts = byte_offsets(text)
    sentence = {starts[token.idx]: token.sent.start for token in doc}
    identities = {
        anchor: {a["entity"] for a in p["arguments"] if a["entity"] is not None}
        for anchor, p in active.items()
    }
    objects = {
        anchor: {
            source[a["span"][0]:a["span"][1]].decode().lower().strip(" .?!")
            for a in p["arguments"] if a["role"] in {"theme", "patient", "state", "source", "destination"}
        } - {"it", "this", "that", "them", "him", "her"}
        for anchor, p in active.items()
    }
    heads = {anchor: source[anchor[0]:anchor[1]].decode() for anchor in active}
    for a, left in active.items():
        for b, right in active.items():
            if a == b or a[0] not in sentence or b[0] not in sentence:
                continue
            first, last = sorted((a, b))
            distance = max(0, last[0] - first[1])
            if distance > 512:
                continue
            cue = bool(CUES.search(source[first[1]:last[0]].decode()))
            same_person = bool(identities[a] & identities[b])
            same_object = bool(objects[a] & objects[b])
            left_causative = bool(CAUSATIVES.fullmatch(heads[a]))
            right_causative = bool(CAUSATIVES.fullmatch(heads[b]))
            state_pair = "state_change" in {left["kind"], right["kind"]} and same_object
            distance_features = [
                1.0, a < b, sentence[a[0]] == sentence[b[0]], min(1.0, distance / 256),
            ]
            evidence = [
                cue, same_person, same_object, left_causative, right_causative, state_pair,
                *(left["kind"] == k for k in KINDS),
                *(right["kind"] == k for k in KINDS),
            ]
            eligible = cue or state_pair or (same_person or same_object) and (left_causative or right_causative)
            yield (a, b), distance_features, distance_features + evidence, eligible


def examples(text, parsed, document, events, gold):
    rows = predicted_records(document)
    anchors = matching_anchors(set(rows), events)
    explicit = {
        (tuple(l["from"]), tuple(l["to"]))
        for l in document["proposition_links"] if l["kind"] == "cause"
    }
    selected = []
    for pair, distance, evidence, eligible in pair_features(text, parsed, rows):
        if pair in explicit:
            continue
        a, b = pair
        correct = (anchors.get(a), anchors.get(b)) in gold
        selected.append((distance, evidence, eligible, correct))
    return {
        "rows": selected,
        "explicit": (len(explicit), sum((anchors.get(a), anchors.get(b)) in gold for a, b in explicit)),
        "gold": len(gold),
    }


def experiment(folds):
    totals = {}
    reports = {}
    for model, index, supported_only in (
        ("distance_diagnostic", 0, False),
        ("unrestricted_grammar_diagnostic", 1, False),
        ("source_supported_grammar", 1, True),
    ):
        by_threshold = {"top_one": [], **{str(t): [] for t in THRESHOLDS}}
        baseline = []
        opportunity = Counter()
        for i, fold in enumerate(folds):
            training = [
                {"features": row[index], "correct": row[3]}
                for j, group in enumerate(folds) if i != j for work in group for row in work["rows"]
            ]
            weights = fit(training)
            for work in fold:
                n, correct = work["explicit"]
                gold = work["gold"]
                baseline.append(Counter(goldCauses=gold, predictedCauses=n, matchedCauses=correct))
                rows = [row for row in work["rows"] if not supported_only or row[2]]
                if rows:
                    x = np.array([r[index] for r in rows], dtype=np.float64)
                    ranked = list(zip(probability(x, weights), rows, strict=True))
                else:
                    ranked = []
                opportunity["pairs"] += len(ranked)
                opportunity["gold_supported_pairs"] += sum(row[3] for _, row in ranked)
                top = [max(ranked, key=lambda item: item[0])[1]] if ranked else []
                for threshold in by_threshold:
                    selected = top if threshold == "top_one" else [row for p, row in ranked if p >= float(threshold)]
                    by_threshold[threshold].append(Counter(
                        goldCauses=gold, predictedCauses=n + len(selected),
                        matchedCauses=correct + sum(row[3] for row in selected),
                    ))
        totals[model] = by_threshold
        output = {}
        for threshold, rows in by_threshold.items():
            s = sum(rows, Counter())
            output[threshold] = metrics(s["matchedCauses"], s["predictedCauses"], s["goldCauses"])
            output[threshold]["deltaF1IntervalVsExplicit"] = paired_interval(baseline, rows, "Causes")
        reports[model] = {"opportunity": opportunity, "thresholds": output}
    totals["explicit"] = baseline
    return reports, totals


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("graph", type=Path)
    cli.add_argument("caters", type=Path)
    cli.add_argument("--raw", type=Path)
    args = cli.parse_args()
    parser = load_parser("en_core_web_sm")
    folds = [[] for _ in range(5)]
    with tempfile.TemporaryDirectory() as directory:
        syntax = Path(directory) / "syntax.json"
        for part, annotation in enumerate(sorted(args.caters.glob("*.ann"))):
            stories, _ = works(annotation.with_suffix(".txt").read_text(encoding="utf8"),
                               annotation.read_text(encoding="utf8"))
            for text, gold_heads, gold_causes, _ in stories:
                parsed = parser(text)
                syntax.write_text(json.dumps(syntax_tokens(parsed)), encoding="utf8")
                result = extract_with_syntax(args.graph.resolve(), text, syntax, "joint")
                folds[part % len(folds)].append(examples(text, parsed, result, gold_heads, gold_causes))
    assert all(folds)
    reports, raw = experiment(folds)
    if args.raw:
        args.raw.write_text(json.dumps(raw, indent=2), encoding="utf8")
    print(json.dumps({"folds": len(folds), "works": sum(map(len, folds)), "results": reports}, indent=2))
