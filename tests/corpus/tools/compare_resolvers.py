"""Compare raw-text document resolvers on a pinned UTF-8 quotation reference."""

import argparse
import hashlib
import json
import os
import random
import signal
import statistics
import subprocess
import time
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path

BOUNDARIES = "'\"‘’“”„«»「」"
BOOTSTRAP_SEED = 46_083
REPLICATES = 10_000


def pinned(path, digest):
    content = path.read_bytes()
    if hashlib.sha256(content).hexdigest() != digest:
        raise ValueError(f"input digest mismatch: {path.name}")
    return content


def normalize(name):
    name = unicodedata.normalize("NFKC", name).casefold()
    return " ".join("".join(c if c.isalnum() else " " for c in name).split())


def aliases(profiles, identities):
    owners = defaultdict(set)
    for identity, surfaces in identities.items():
        for alias in surfaces:
            if alias := normalize(alias):
                owners[alias].add(identity)
    mapping = {}
    for profile in profiles:
        evidence = [owners[key] for surface in profile["aliases"]
                    if (key := normalize(surface)) in owners]
        matches = set.intersection(*evidence) if evidence else owners[normalize(profile["id"])]
        if len(matches) == 1:
            mapping[profile["id"]] = next(iter(matches))
    return mapping


class Source:
    def __init__(self, raw):
        self.bytes = raw
        self.text = raw.decode("utf-8")
        self.offsets = {0: 0}
        byte = 0
        for i, char in enumerate(self.text, 1):
            byte += len(char.encode("utf-8"))
            self.offsets[byte] = i

    def quote(self, fragments, *, allow_empty=False):
        spans = []
        for start, end in sorted(fragments):
            if start >= end:
                raise ValueError("a quotation fragment is reversed or empty")
            a, b = self.offsets[start], self.offsets[end]
            while a < b and (self.text[a].isspace() or self.text[a] in BOUNDARIES):
                a += 1
            while a < b and (self.text[b - 1].isspace() or self.text[b - 1] in BOUNDARIES):
                b -= 1
            if a >= b:
                continue
            if spans and a <= spans[-1][1]:
                spans[-1] = (spans[-1][0], max(b, spans[-1][1]))
            else:
                spans.append((a, b))
        if not spans and not allow_empty:
            raise ValueError("a quotation has no content after trimming")
        return spans


def matches(gold, predicted):
    edges = []
    gold_size = [sum(b - a for a, b in spans) for spans in gold]
    p_order = sorted(((p, spans) for p, spans in enumerate(predicted) if spans),
                     key=lambda row: row[1][0][0])
    g_order = sorted(enumerate(gold), key=lambda row: row[1][0][0])
    first = 0
    for p, ps in p_order:
        plen = sum(b - a for a, b in ps)
        while first < len(gold) and g_order[first][1][-1][1] <= ps[0][0]:
            first += 1
        for j in range(first, len(gold)):
            g, gs = g_order[j]
            if gs[0][0] >= ps[-1][1]:
                break
            overlap = sum(max(0, min(b, d) - max(a, c)) for a, b in ps for c, d in gs)
            union = gold_size[g] + plen - overlap
            if 2 * overlap >= union:
                edges.append((-overlap / union, -overlap, g, p))
    assigned, used = {}, {}
    adjacency = defaultdict(list)
    for _, _, g, p in sorted(edges):
        adjacency[g].append(p)
        if g not in assigned and p not in used:
            assigned[g] = p
            used[p] = g
    for origin in adjacency:
        if origin in assigned:
            continue
        frontier, visited, parents = [origin], {origin}, {}
        tail = None
        for g in frontier:
            for p in adjacency[g]:
                if p in parents:
                    continue
                parents[p] = g
                if p not in used:
                    tail = p
                    break
                if used[p] not in visited:
                    frontier.append(used[p])
                    visited.add(used[p])
            if tail is not None:
                break
        while tail is not None:
            g = parents[tail]
            used[tail] = g
            previous = assigned.get(g)
            assigned[g] = tail
            tail = previous
    return assigned


def evaluate(source, gold, output):
    lines = output["dialogue"]["lines"]
    predicted = [source.quote(line["spoken_spans"], allow_empty=True) for line in lines]
    expected = [source.quote(row["spans"]) for row in gold["quotes"]]
    paired = matches(expected, predicted)
    mapping = aliases(output["characters"], gold["identities"])
    present = set(mapping.values())
    counts = Counter(
        quotes=len(expected), predictions=len(predicted), detections=len(paired),
        false_detections=len(predicted) - len(paired), missed=len(expected) - len(paired),
    )
    for g, row in enumerate(gold["quotes"]):
        if not row["speakers"]:
            continue
        counts["eligible"] += 1
        identity_is_present = bool(present.intersection(row["speakers"]))
        counts["identity_present"] += identity_is_present
        i = paired.get(g)
        if i is None:
            counts["missed_eligible"] += 1
            continue
        counts["detected_identity_present"] += identity_is_present
        speaker = lines[i].get("speaker")
        if speaker is None:
            counts["abstained"] += 1
        elif mapping.get(speaker) in row["speakers"]:
            counts["correct"] += 1
        else:
            counts["wrong"] += 1
        if "candidates" in lines[i]:
            counts["candidate_covered"] += any(
                mapping.get(name) in row["speakers"] for name in lines[i]["candidates"]
            )
    return counts


def interval(before, after):
    pairs = [(x["eligible"], y["correct"] - x["correct"], x["eligible"] - x["correct"])
             for x, y in zip(before, after, strict=True)]
    if (not pairs or not sum(p[0] for p in pairs)
            or any(x["eligible"] != y["eligible"] for x, y in zip(before, after, strict=True))):
        raise ValueError("inconsistent evaluation denominators")
    rng = random.Random(BOOTSTRAP_SEED)
    gains, reductions = [], []
    for _ in range(REPLICATES):
        n, d, e = map(sum, zip(*rng.choices(pairs, k=len(pairs))))
        if n:
            gains.append(d / n)
        if e:
            reductions.append(d / e)

    def bounds(values):
        s = sorted(values)
        return [s[int(p * (len(s) - 1))] for p in (0.025, 0.975)] if s else None

    n, d, e = map(sum, zip(*pairs))
    return {
        "correct_delta": d, "accuracy_delta": d / n if n else None,
        "relative_error_reduction": d / e if e else None,
        "accuracy_delta_ci95": bounds(gains), "relative_error_reduction_ci95": bounds(reductions),
    }


def process(binary, source, mode, timeout, trace=False):
    command = [str(binary.resolve()), "document", "-"]
    if mode:
        command += ["--resolution", mode]
    if trace:
        command.append("--speaker-candidates")
    command = ["/usr/bin/time", "-f", "%M", *command]
    start = time.perf_counter()
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, start_new_session=True) as process:
        try:
            stdout, stderr = process.communicate(source.bytes, timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.communicate()
            raise
        if process.returncode != 0:
            raise subprocess.CalledProcessError(process.returncode, command, stdout, stderr)
    elapsed = time.perf_counter() - start
    return json.loads(stdout), elapsed, int(stderr.splitlines()[-1])


def event_grounding(source, gold, before, after):
    def arguments(document):
        return {(tuple(row["predicate"]), argument["role"], tuple(argument["span"])): argument["entity"]
                for row in document["propositions"] for argument in row["arguments"]}

    references = [([(a, b) for a, b in q["spans"]], set(q["speakers"])) for q in gold["quotes"]
                  if q["speakers"]]
    a, b = arguments(before), arguments(after)
    before_ids = aliases(before["characters"], gold["identities"])
    after_ids = aliases(after["characters"], gold["identities"])
    counts = Counter()
    for key in a.keys() & b.keys():
        (pa, pb), _, (aa, ab) = key
        if source.bytes[aa:ab].lower() not in (b"i", b"me", b"myself"):
            continue
        x, y = min(pa, aa), max(pb, ab)
        candidates = [(right - left, ids) for spans, ids in references for left, right in spans
                      if left <= x and y <= right]
        if not candidates:
            continue
        smallest = min(width for width, _ in candidates)
        ids = set.intersection(*(ids for width, ids in candidates if width == smallest))
        if ids:
            counts.update(eligible=1, before_correct=before_ids.get(a[key]) in ids,
                          after_correct=after_ids.get(b[key]) in ids)
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--incumbent", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--reference", action="append", default=[], metavar="LABEL=BINARY")
    parser.add_argument("--predictions", action="append", default=[], metavar="LABEL=DIRECTORY")
    parser.add_argument("--ablation", action="append", choices=["local", "tracker", "legacy", "contextual"], default=[])
    parser.add_argument("--timeout", type=float, default=180)
    parser.add_argument("--rss-ceiling-kib", type=int)
    parser.add_argument("--work-counts", type=Path)
    parser.add_argument("--coverage", action="store_true")
    parser.add_argument("--grounding-reference")
    args = parser.parse_args()

    work = json.loads(args.manifest.read_bytes())["works"]
    if not work or len({row["key"] for row in work}) != len(work):
        raise ValueError("expected a nonempty manifest with unique work keys")
    totals, timings, memory = defaultdict(list), defaultdict(list), defaultdict(list)
    specs = {"incumbent": (args.incumbent, None), "candidate": (args.candidate, None)}
    for mode in args.ablation:
        specs[mode] = (args.candidate, mode)
    for ref in args.reference:
        label, path = ref.split("=", 1)
        if label in specs:
            raise ValueError(f"duplicate label {label}")
        specs[label] = (Path(path), None)
    external = {}
    for entry in args.predictions:
        label, path = entry.split("=", 1)
        if label in specs or label in external:
            raise ValueError(f"duplicate label {label}")
        external[label] = Path(path)
    root = args.manifest.parent
    grounding = Counter()
    phases = Counter()
    for item in work:
        key = item["key"]
        if key != Path(key).name or key in (".", ".."):
            raise ValueError("invalid work key")
        source = Source(pinned(root / item["text"], item["text_sha256"]))
        gold = json.loads(pinned(root / item["gold"], item["gold_sha256"]))
        outputs = {}
        for label, (binary, mode) in specs.items():
            doc, elapsed, rss = process(binary, source, mode, args.timeout)
            if args.rss_ceiling_kib and rss > args.rss_ceiling_kib:
                raise ValueError(f"{label} exceeded the RSS ceiling")
            timings[label].append(elapsed)
            memory[label].append(rss)
            outputs[label] = doc
        if args.coverage:
            (trace_doc, trace), _, _ = process(args.candidate, source, None, args.timeout, trace=True)
            if trace_doc != outputs["candidate"]:
                raise ValueError("candidate trace changed the document output")
            choices = {tuple(row["span"]): row["candidates"] for row in trace["quotes"]}
            for line in outputs["candidate"]["dialogue"]["lines"]:
                line["candidates"] = [name for name, _ in choices.get(tuple(line["span"]), ())]
            phases.update(preparation_ns=trace["preparation_ns"], decoding_ns=trace["decoding_ns"])
        for label, doc in outputs.items():
            totals[label].append(evaluate(source, gold, doc))
        if args.grounding_reference:
            grounding.update(event_grounding(source, gold, outputs[args.grounding_reference], outputs["candidate"]))
        for label, path in external.items():
            doc = json.loads((path / f"{key}.json").read_bytes())
            if doc.get("text_sha256") != item["text_sha256"]:
                raise ValueError(f"external input digest mismatch for {label}")
            totals[label].append(evaluate(source, gold, doc))
    if args.work_counts:
        args.work_counts.write_text(json.dumps(totals, indent=2) + "\n")
    print(json.dumps({
        "manifest_sha256": hashlib.sha256(args.manifest.read_bytes()).hexdigest(),
        "works": len(work),
        "candidate_phase_nanoseconds": dict(phases),
        "matched_first_person_arguments": dict(grounding),
        "results": {label: sum(rows, Counter()) for label, rows in totals.items()},
        "vs_incumbent": {label: interval(totals["incumbent"], rows) for label, rows in totals.items()
                         if label != "incumbent"},
        "vs_candidate": {label: interval(rows, totals["candidate"]) for label, rows in totals.items()
                         if label not in ("incumbent", "candidate")},
        "resources": {label: {"total_seconds": sum(values), "median_seconds": statistics.median(values),
                              "max_peak_rss_kib": max(memory[label])}
                      for label, values in timings.items()},
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
