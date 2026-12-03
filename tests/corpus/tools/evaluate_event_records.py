"""Evaluate exact event records and decoder ablations from unannotated prose."""

import argparse
import hashlib
import json
import random
import subprocess
import tempfile
import time
from collections import Counter, defaultdict
from pathlib import Path
from zipfile import ZipFile

from evaluate_caters import matching_anchors, works as caters_works
from evaluate_propplearner import ARCHIVE_SHA256, extract, gold_document
from prepare_dependency_syntax import bounded_syntax, load_parser, passages, syntax_tokens


PARTICIPANT_OR_COMPLEMENT = {
    "agent", "patient", "theme", "recipient", "experiencer", "speaker", "subject",
    "content", "state", "source", "destination",
}
MODAL = {"possible", "necessary", "conditional", "future"}
MODES = ("independent", "shared", "joint")


def extract_with_syntax(binary, text, syntax, mode):
    run = subprocess.run(
        [str(binary), "document", "-", "--syntax", str(syntax), "--syntax-mode", mode],
        input=text.encode("utf8"), stdout=subprocess.PIPE, check=True,
    )
    return json.loads(run.stdout)


def predicted_records(document):
    records = {tuple(p["predicate"]): p for p in document["propositions"]}
    assert len(records) == len(document["propositions"])
    return records


def roles_by_event(roles):
    core, adjuncts = defaultdict(set), defaultdict(set)
    for predicate, span, role in roles:
        if role.startswith("ARGM-"):
            adjuncts[predicate].add((span, "location" if role == "ARGM-LOC" else "time"))
        else:
            core[predicate].add(span)
    return core, adjuncts


def record_parts(p):
    core = {tuple(a["span"]) for a in p["arguments"] if a["role"] in PARTICIPANT_OR_COMPLEMENT}
    adjuncts = {(tuple(a["span"]), a["role"]) for a in p["arguments"] if a["role"] in {"time", "location"}}
    return core, adjuncts, (p["polarity"] == "denied", p["modality"] in MODAL)


def scores(rows, events, excluded, roles):
    counts = Counter()
    core, adjuncts = roles_by_event(roles)
    eligible = {anchor for anchor, stance in events.items() if stance is not None and core[anchor]}
    counts["goldHeads"] = len(events)
    counts["goldRecords"] = len(eligible)
    counts["goldCoreArguments"] = sum(len(core[a]) for a in events)
    counts["goldAdjuncts"] = sum(len(adjuncts[a]) for a in events)
    counts["goldNegations"] = sum(s is not None and s[0] for s in events.values())
    counts["goldModalSignals"] = sum(s is not None and s[1] for s in events.values())
    for anchor, p in rows.items():
        if anchor in excluded and anchor not in events:
            continue
        parts, adjunct, stance = record_parts(p)
        counts["predictedHeads"] += 1
        counts["predictedWithIdentity"] += any(
            a["entity"] is not None for a in p["arguments"] if a["role"] in PARTICIPANT_OR_COMPLEMENT
        )
        counts["predictedCoreArguments"] += len(parts)
        counts["predictedAdjuncts"] += len(adjunct)
        counts["predictedNegations"] += stance[0]
        counts["predictedModalSignals"] += stance[1]
        if anchor in eligible or anchor not in events:
            counts["predictedRecords"] += 1
        if anchor not in events:
            continue
        counts["matchedHeads"] += 1
        counts["matchedCoreArguments"] += len(parts & core[anchor])
        counts["matchedAdjuncts"] += len(adjunct & adjuncts[anchor])
        expected = events[anchor]
        if expected is not None:
            counts["matchedNegations"] += stance[0] and expected[0]
            counts["matchedModalSignals"] += stance[1] and expected[1]
            counts["localizedStanceLabels"] += 1
            counts["matchedStance"] += stance == expected
            counts["matchedRecords"] += anchor in eligible and stance == expected and parts == core[anchor]
    return counts


def metrics(tp, predicted, gold):
    return {
        "tp": tp, "fp": predicted - tp, "fn": gold - tp,
        "precision": tp / predicted if predicted else None,
        "recall": tp / gold if gold else None,
        "f1": 2 * tp / (predicted + gold) if predicted + gold else None,
    }


def paired_interval(before, after, metric):
    assert len(before) == len(after)
    rng = random.Random(20261201)
    n = len(before)
    fields = tuple(f"{name}{metric}" for name in ("matched", "predicted", "gold"))
    a = [tuple(row.get(field, 0) for field in fields) for row in before]
    b = [tuple(row.get(field, 0) for field in fields) for row in after]
    a_num, a_den = [2 * r[0] for r in a], [r[1] + r[2] for r in a]
    b_num, b_den = [2 * r[0] for r in b], [r[1] + r[2] for r in b]
    deltas = []
    for _ in range(10000):
        selected = rng.choices(range(n), k=n)
        old = sum(a_num[i] for i in selected) / (sum(a_den[i] for i in selected) or 1)
        new = sum(b_num[i] for i in selected) / (sum(b_den[i] for i in selected) or 1)
        deltas.append(new - old)
    deltas.sort()
    return [deltas[250], deltas[9749]]


def summarize(rows, fields):
    report = {}
    for name, counts_by_work in rows.items():
        counts = sum(counts_by_work, Counter())
        report[name] = {
            "counts": dict(sorted(counts.items())),
            **{
                field: metrics(counts[f"matched{field}"], counts[f"predicted{field}"], counts[f"gold{field}"])
                for field in fields
            },
        }
        if name != "incumbent":
            report[name]["pairedDeltaF1IntervalVsIncumbent"] = {
                field: paired_interval(rows["incumbent"], counts_by_work, field) for field in fields
            }
    return report


def document_variants(args, nlp, text, path, elapsed):
    for name, binary in (("incumbent", args.incumbent), ("native", args.candidate)):
        began = time.perf_counter()
        result = extract(binary, text)
        elapsed[name] += time.perf_counter() - began
        yield name, result
    began = time.perf_counter()
    path.write_text(json.dumps(syntax_tokens(nlp(text)), separators=(",", ":")), encoding="utf8")
    elapsed["syntaxPreparation"] += time.perf_counter() - began
    for mode in MODES:
        began = time.perf_counter()
        result = extract_with_syntax(args.candidate, text, path, mode)
        elapsed[mode] += time.perf_counter() - began
        yield mode, result


def passage_local(binary, nlp, text, path):
    base = 0
    propositions = []
    links = []
    for passage, separator in passages(text):
        if passage.strip():
            path.write_text(json.dumps(syntax_tokens(nlp(passage)), separators=(",", ":")), encoding="utf8")
            document = extract_with_syntax(binary, passage, path, "joint")
            for row in document["propositions"]:
                for name in ("span", "predicate", "utterance"):
                    if row[name] is not None:
                        row[name] = [offset + base for offset in row[name]]
                for argument in row["arguments"]:
                    argument["span"] = [offset + base for offset in argument["span"]]
                    if argument["entity"] is not None:
                        argument["entity"] = f"{base}:{argument['entity']}"
                propositions.append(row)
            for link in document["proposition_links"]:
                for name in ("from", "to", "cue"):
                    link[name] = [offset + base for offset in link[name]]
                links.append(link)
        base += len(passage.encode("utf8")) + len(separator.encode("utf8"))
    return {"propositions": propositions, "proposition_links": links}


def identity_and_time(document, coreference, roles, gold_temporal):
    core, _ = roles_by_event(roles)
    gold_mentions = {a: coreference[a] for spans in core.values() for a in spans if a in coreference}
    candidates = defaultdict(set)
    for p in document["propositions"]:
        for a in p["arguments"]:
            span = tuple(a["span"])
            if a["entity"] is not None and span in gold_mentions:
                candidates[span].add(a["entity"])
    found = {a: next(iter(ids)) for a, ids in candidates.items() if len(ids) == 1}
    pairs = lambda counts: sum(n * (n - 1) // 2 for n in counts.values())
    localized = Counter((identity, gold_mentions[a]) for a, identity in found.items())
    predicted_temporal = set()
    for link in document.get("proposition_links", []):
        kind = link["kind"]
        a, b = tuple(link["from"]), tuple(link["to"])
        if kind == "overlap":
            a, b = sorted((a, b))
        if kind in {"overlap", "before"}:
            predicted_temporal.add((kind, a, b))
    return Counter(
        goldIdentityPairs=pairs(Counter(gold_mentions.values())),
        predictedIdentityPairs=pairs(Counter(found.values())),
        matchedIdentityPairs=pairs(localized),
        coveredIdentityMentions=len(found), goldIdentityMentions=len(gold_mentions),
        goldTemporal=len(gold_temporal), predictedTemporal=len(predicted_temporal),
        matchedTemporal=len(gold_temporal & predicted_temporal),
    )


def propplearner(args, nlp, syntax_path):
    assert hashlib.sha256(args.propplearner.read_bytes()).hexdigest() == ARCHIVE_SHA256
    rows, elapsed = defaultdict(list), Counter()
    learning = []
    with ZipFile(args.propplearner) as archive:
        for name in sorted(n for n in archive.namelist() if n.endswith(".sty")):
            text, events, excluded, roles, coref, timing = gold_document(archive.read(name), Counter(), extended=True)
            records = {}
            for mode, document in document_variants(args, nlp, text, syntax_path, elapsed):
                records[mode] = predicted_records(document)
                counts = scores(records[mode], events, excluded, roles)
                counts.update(identity_and_time(document, coref, roles, timing))
                rows[mode].append(counts)
            if args.passage_ablation:
                began = time.perf_counter()
                local = passage_local(args.candidate, nlp, text, syntax_path)
                elapsed["passageLocal"] += time.perf_counter() - began
                counts = scores(predicted_records(local), events, excluded, roles)
                counts.update(identity_and_time(local, coref, roles, timing))
                rows["passageLocal"].append(counts)
                began = time.perf_counter()
                syntax_path.write_text(json.dumps(bounded_syntax(nlp, text), separators=(",", ":")), encoding="utf8")
                bounded = extract_with_syntax(args.candidate, text, syntax_path, "joint")
                elapsed["boundedSyntax"] += time.perf_counter() - began
                counts = scores(predicted_records(bounded), events, excluded, roles)
                counts.update(identity_and_time(bounded, coref, roles, timing))
                rows["boundedSyntax"].append(counts)
            if args.calibrate:
                from calibrate_event_records import examples

                core, _ = roles_by_event(roles)
                learning.append(examples(records, record_parts, events, excluded, core))
    report = {
        "works": len(rows["incumbent"]),
        "results": summarize(rows, (
            "Records", "Heads", "CoreArguments", "Adjuncts", "Negations", "ModalSignals",
            "IdentityPairs", "Temporal",
        )),
        "seconds": dict(elapsed),
    }
    if learning:
        from calibrate_event_records import cross_validate

        calibrated, reliability = cross_validate(learning, [r["goldRecords"] for r in rows["joint"]])
        selected = {
            threshold: sum(map(Counter, counts), Counter()) for threshold, counts in calibrated.items()
        }
        report["calibration"] = {
            **reliability, "folds": len(learning),
            "thresholds": {
                threshold: {
                    **metrics(r["matchedRecords"], r["predictedRecords"], r["goldRecords"]),
                    "coverage": r["predictedRecords"] / selected[0.0]["predictedRecords"],
                    "deltaF1IntervalVsJoint": paired_interval(rows["joint"], calibrated[threshold], "Records"),
                }
                for threshold, r in selected.items()
            },
        }
        rows["calibration"] = calibrated
    return report, rows


def edge_scores(document, gold_events, gold_causes, gold_temporal):
    predicted = set(predicted_records(document))
    anchors = matching_anchors(predicted, gold_events)
    localized = set(anchors.values())
    links = {
        (tuple(link["from"]), tuple(link["to"]))
        for link in document["proposition_links"] if link["kind"] == "cause"
    }
    aligned = {(anchors[a], anchors[b]) for a, b in links if a in anchors and b in anchors}
    temporal = {
        (link["kind"], tuple(link["from"]), tuple(link["to"]))
        for link in document["proposition_links"] if link["kind"] in {"before", "overlap"}
    }
    time_aligned = set()
    for kind, a, b in temporal:
        if a not in anchors or b not in anchors:
            continue
        from_, to = anchors[a], anchors[b]
        if kind == "overlap":
            from_, to = sorted((from_, to))
        time_aligned.add((kind, from_, to))
    return Counter(
        goldHeads=len(gold_events), predictedHeads=len(predicted), matchedHeads=len(anchors),
        goldCauses=len(gold_causes), predictedCauses=len(links), matchedCauses=len(aligned & gold_causes),
        goldCausesWithBothEndpoints=sum(a in localized and b in localized for a, b in gold_causes),
        goldTemporal=len(gold_temporal), predictedTemporal=len(temporal), matchedTemporal=len(time_aligned & gold_temporal),
        goldTemporalWithBothEndpoints=sum(a in localized and b in localized for _, a, b in gold_temporal),
    )


def caters(args, nlp, syntax_path):
    rows, elapsed, unaligned = defaultdict(list), Counter(), 0
    for path in sorted(args.caters.glob("*.ann")):
        stories, skipped = caters_works(
            path.with_suffix(".txt").read_text(encoding="utf8"), path.read_text(encoding="utf8")
        )
        unaligned += skipped
        for text, events, causes, temporal in stories:
            for mode, document in document_variants(args, nlp, text, syntax_path, elapsed):
                rows[mode].append(edge_scores(document, events, causes, temporal))
    return {
        "works": len(rows["incumbent"]), "unscorableCauses": unaligned,
        "results": summarize(rows, ("Heads", "Causes", "Temporal")), "seconds": dict(elapsed),
    }, rows


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("candidate", type=Path)
    cli.add_argument("incumbent", type=Path)
    cli.add_argument("propplearner", type=Path)
    cli.add_argument("--caters", type=Path)
    cli.add_argument("--model", default="en_core_web_sm")
    cli.add_argument("--calibrate", action="store_true")
    cli.add_argument("--passage-ablation", action="store_true")
    cli.add_argument("--raw", type=Path, help="Write per-work counts in corpus order to a local JSON file")
    args = cli.parse_args()
    args.candidate = args.candidate.resolve()
    args.incumbent = args.incumbent.resolve()
    nlp = load_parser(args.model)
    report = {"model": args.model, "modelVersion": nlp.meta["version"]}
    raw = {}
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "syntax.json"
        report["propplearner"], raw["propplearner"] = propplearner(args, nlp, path)
        if args.caters:
            report["caters"], raw["caters"] = caters(args, nlp, path)
    if args.raw:
        args.raw.write_text(json.dumps(raw, indent=2), encoding="utf8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
