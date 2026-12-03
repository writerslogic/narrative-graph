"""Fit work-held-out confidence for complete role-boundary and stance records."""

from collections import defaultdict

import numpy as np


VARIANTS = ("native", "independent", "shared", "joint")
SCORES = (0.0, 0.10, 0.25, 0.50, 0.75)


def examples(documents, parts, events, excluded, core):
    pools = defaultdict(dict)
    for mode in VARIANTS:
        for anchor, record in documents[mode].items():
            pools[anchor][mode] = record
    rows = []
    for anchor, candidates in sorted(pools.items()):
        if "joint" not in candidates:
            continue
        joint = candidates["joint"]
        eligible = (anchor not in events and anchor not in excluded
                    or anchor in events and events[anchor] is not None and bool(core[anchor]))
        joint_core, _, joint_stance = parts(joint)
        bundles = {}
        for mode, alternative in reversed(list(candidates.items())):
            arguments, _, _ = parts(alternative)
            if arguments != joint_core and (
                alternative["kind"] != joint["kind"] or alternative["factuality"] != joint["factuality"]
                or alternative["modality"] != joint["modality"] or alternative["polarity"] != joint["polarity"]
            ):
                continue
            bundles.setdefault(frozenset(arguments), (mode, alternative))
        for arguments, (mode, record) in bundles.items():
            features = [
                1.0,
                *(variant in candidates and parts(candidates[variant])[0] == arguments for variant in VARIANTS),
                *(record["rule"] == rule for rule in ("coordinated", "complement", "copular", "speech_tag")),
                *(record["factuality"] == form for form in ("reported", "embedded", "hypothetical", "directive")),
                len(arguments) == 0, len(arguments) == 1, len(arguments) == 2, len(arguments) > 2,
                any(a["entity"] is not None for a in record["arguments"]),
                min(1.0, (record["span"][1] - record["span"][0]) / 160),
                min(1.0, max((b - a for a, b in arguments), default=0) / 64),
                *joint_stance,
            ]
            rows.append({
                "anchor": anchor, "variant": mode, "features": features,
                "correct": (
                    anchor in events and events[anchor] == joint_stance and arguments == core[anchor]
                ) if eligible else None,
            })
    return rows


def probability(x, weights):
    return 1 / (1 + np.exp(-np.clip(x @ weights, -30, 30)))


def fit(train):
    x = np.array([row["features"] for row in train], dtype=np.float64)
    y = np.array([row["correct"] for row in train], dtype=np.float64)
    weights = np.zeros(x.shape[1])
    for _ in range(500):
        residual = probability(x, weights) - y
        gradient = x.T @ residual / len(y)
        gradient[1:] += 0.01 * weights[1:]
        weights -= 0.4 * gradient
    return weights


def cross_validate(works, denominators):
    assert len(works) == len(denominators) and len(works) > 1
    counts = {threshold: [] for threshold in SCORES}
    bins = [[0, 0, 0.0] for _ in range(10)]
    squared_error = 0.0
    for i, test in enumerate(works):
        weights = fit([row for j, work in enumerate(works) if i != j for row in work if row["correct"] is not None])
        best = {}
        scores = probability(np.array([r["features"] for r in test], dtype=np.float64), weights)
        for row, score in zip(test, scores):
            anchor = row["anchor"]
            priority = (score, row["variant"] == "joint")
            if anchor not in best or priority > best[anchor][0]:
                best[anchor] = (priority, row)
        for (score, _), row in best.values():
            if row["correct"] is None:
                continue
            bin_ = min(9, int(10 * score))
            n, correct, total = bins[bin_]
            bins[bin_] = [n + 1, correct + int(row["correct"]), total + score]
            squared_error += (score - row["correct"]) ** 2
        for threshold in SCORES:
            accepted = [row for (score, _), row in best.values()
                        if score >= threshold and row["correct"] is not None]
            counts[threshold].append({
                "goldRecords": denominators[i], "predictedRecords": len(accepted),
                "matchedRecords": sum(row["correct"] for row in accepted),
            })
    n = sum(row[0] for row in bins)
    return counts, {
        "brier": squared_error / n,
        "expectedCalibrationError": sum(abs(correct - predicted) for _, correct, predicted in bins) / n,
        "bins": [
            {"records": n, "correct": correct, "meanConfidence": predicted / n if n else None}
            for n, correct, predicted in bins
        ],
    }
