import json
import re
import sys
from bisect import bisect_right
from collections import Counter
from pathlib import Path

from evaluate_propplearner import extract


def byte_offsets(text):
    offsets = [0]
    for char in text:
        offsets.append(offsets[-1] + len(char.encode("utf8")))
    return offsets


def works(source, annotations):
    separators = list(re.finditer(r"(?m)^\*\*\*[ \t]*(?:\n|$)", source))
    starts = [0, *(m.end() for m in separators)]
    ends = [m.start() for m in separators]
    assert not source[starts[-1]:].strip()
    offsets = byte_offsets(source)
    events = [{} for _ in ends]
    index = {}
    causes = [set() for _ in ends]
    temporal = [set() for _ in ends]
    pending = []
    for line in annotations.splitlines():
        if line.startswith("T"):
            id_, fields, quote = line.split("\t", 2)
            predicate = fields.split()
            assert predicate[0] == "Event"
            if len(predicate) != 3:
                continue
            a, b = map(int, predicate[1:])
            work = bisect_right(starts, a) - 1
            assert b <= ends[work] and source[a:b] == quote
            events[work][id_] = (offsets[a] - offsets[starts[work]], offsets[b] - offsets[starts[work]])
            index[id_] = work
        elif line.startswith("R"):
            _, fields, *_ = line.split("\t")
            label, cause, effect = fields.split()
            if label in {"CAUSE_BEFORE", "CAUSE_OVERLAPS", "BEFORE", "OVERLAPS"}:
                pending.append((label, cause.removeprefix("Arg1:"), effect.removeprefix("Arg2:")))
    unaligned = 0
    for label, cause, effect in pending:
        if cause not in index or effect not in index or index[cause] != index[effect]:
            unaligned += label.startswith("CAUSE_")
            continue
        if label.startswith("CAUSE_"):
            causes[index[cause]].add((cause, effect))
        kind = "before" if label.endswith("BEFORE") else "overlap"
        if kind == "overlap":
            cause, effect = sorted((cause, effect))
        temporal[index[cause]].add((kind, cause, effect))
    return [(source[a:b], events[i], causes[i], temporal[i])
            for i, (a, b) in enumerate(zip(starts, ends))], unaligned


def matching_anchors(anchors, events):
    by_span = {}
    available = set(events)
    for span in sorted(anchors):
        matches = [id_ for id_ in available if span == events[id_]]
        if len(matches) == 1:
            by_span[span] = matches[0]
            available.remove(matches[0])
    for a, b in sorted(anchors - by_span.keys()):
        matches = [id_ for id_ in available if a < events[id_][1] and events[id_][0] < b]
        if len(matches) == 1:
            by_span[a, b] = matches[0]
            available.remove(matches[0])
    return by_span


def evaluate(candidate, corpus):
    counts = Counter()
    for path in sorted(corpus.glob("*.ann")):
        items, unaligned = works(path.with_suffix(".txt").read_text(encoding="utf8"), path.read_text(encoding="utf8"))
        counts["goldCausesWithUnalignedEndpoints"] += unaligned
        for text, events, causes, _ in items:
            document = extract(candidate, text)
            spans = {tuple(p["predicate"]) for p in document["propositions"]}
            anchors = matching_anchors(spans, events)
            predicted = {tuple(tuple(link[k]) for k in ("from", "to"))
                         for link in document["proposition_links"] if link["kind"] == "cause"}
            links = {(anchors[a], anchors[b]) for a, b in predicted if a in anchors and b in anchors}
            localized = set(anchors.values())
            counts["works"] += 1
            counts["goldEventHeads"] += len(events)
            counts["predictedEventHeads"] += len(spans)
            counts["matchedEventHeads"] += len(anchors)
            counts["goldCausalEdges"] += len(causes)
            counts["goldCausesWithMatchedEvents"] += sum(a in localized and b in localized for a, b in causes)
            counts["predictedCausalEdges"] += len(predicted)
            counts["predictedCausesWithMatchedEvents"] += len(links)
            counts["matchedCausalEdges"] += len(links & causes)
    assert counts["works"] > 0
    return dict(sorted(counts.items()))


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Usage: evaluate_caters.py GRAPH_BINARY CATERS_BRAT_DIR")
    executable, corpus = (Path(p).resolve() for p in sys.argv[1:])
    print(json.dumps(evaluate(executable, corpus), indent=2))
