import hashlib
import json
import re
import subprocess
import sys
from bisect import bisect_right
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree
from zipfile import ZipFile


ARCHIVE_SHA256 = "33cb514caf58f9a02cdb80ced140b1ef142049a97d1aa327e8254af7fe074bae"
ROLE = re.compile(r"(\d+):(\d+)-(ARG[0-5]|ARGM-(?:TMP|LOC))(?:-.*)?")
ADJUNCTS = {"ARGM-TMP": "time", "ARGM-LOC": "location"}


def coordinates(node):
    start = int(node.attrib["off"])
    return start, start + int(node.attrib["len"])


def parse_tree(text, tokens):
    parts = iter(re.findall(r"[()]|[^\s()]+", text))
    leaves = []
    assert next(parts) == "("

    def visit(ancestors):
        next(parts)
        part = next(parts)
        if part != "(":
            span = tokens[part.rsplit("_", 1)[1]]
            leaves.append((span, ancestors))
            assert next(parts) == ")"
            return span
        first = len(leaves)
        branch = []
        start, end = visit([branch, *ancestors])
        while (part := next(parts)) == "(":
            _, end = visit([branch, *ancestors])
        assert part == ")" and len(leaves) > first
        branch.extend((start, end))
        return start, end

    visit([])
    assert next(parts, None) is None
    return leaves


def gold_document(xml, counts, *, extended=False):
    root = ElementTree.fromstring(xml)
    layers = {rep.attrib["id"]: rep.findall("desc") for rep in root.findall("rep")}
    (source,) = layers["edu.mit.story.char"]
    (body,) = [r for r in layers["edu.mit.story.text"] if r.text == "TEXT"]
    source_text = source.text[1:-1]
    assert source.text.startswith("\n") and source.text.endswith("\n")
    assert coordinates(source) == (0, len(source_text))
    assert len(source_text.encode("utf-16-le")) == 2 * len(source_text)
    start, end = coordinates(body)
    assert end == len(source_text)
    text = source_text[start:end]
    byte = [0]
    for char in text:
        byte.append(byte[-1] + len(char.encode("utf8")))
    tokens = {}
    for token in layers["edu.mit.parsing.token"]:
        a, b = coordinates(token)
        assert start <= a < b <= end and text[a - start:b - start].strip()
        tokens[token.attrib["id"]] = (byte[a - start], byte[b - start])

    events, excluded, event_ids = {}, set(), {}
    for event in layers["edu.mit.semantics.rep.event"]:
        _, head, _, _, _, _, positive, _, _, _, modal = event.text.split("|")
        ids = re.split(r"[~,]", head)
        if len(ids) != 1:
            counts["eventsWithMultipleHeadTokens"] += 1
            excluded.update(tokens[id_] for id_ in ids)
            continue
        span = tokens[head]
        event_ids[event.attrib["id"]] = span
        value = positive == "false", bool(modal)
        assert positive in {"true", "false"}
        events[span] = value if events.get(span, value) == value else None

    parses = sorted(layers["edu.mit.parsing.parse"], key=coordinates)
    starts = [coordinates(p)[0] for p in parses]
    trees = [parse_tree(p.text, tokens) for p in parses]
    roles = set()
    for frame in layers["edu.mit.semantics.semroles"]:
        head, _, _, _, *arguments = frame.text.split()
        a, b = coordinates(frame)
        sentence = bisect_right(starts, a) - 1
        assert sentence >= 0 and b <= coordinates(parses[sentence])[1]
        leaves = trees[sentence]
        predicate, _ = leaves[int(head)]
        for argument in arguments:
            match = ROLE.fullmatch(argument)
            if not match:
                counts["excludedArguments"] += 1
                continue
            leaf, height, role = match.groups()
            token, parents = leaves[int(leaf)]
            # Story Workbench counts from the terminal POS node, not its word child.
            span = tuple(parents[int(height) - 1]) if int(height) > 0 else token
            roles.add((predicate, span, role))
    if not extended:
        return text, events, excluded, roles
    return text, events, excluded, roles, references(layers, byte, start), timeline(layers, event_ids)


def references(layers, byte, start):
    spans = {}
    for referring in layers["edu.mit.discourse.rep.refexp"]:
        a, b = coordinates(referring)
        if "," not in referring.text and start <= a < b < start + len(byte):
            spans[referring.attrib["id"]] = (byte[a - start], byte[b - start])
    memberships = defaultdict(set)
    for cluster in layers["edu.mit.discourse.rep.coref"]:
        ids = cluster.text.split("|", 1)[1]
        for id_ in ids.split(","):
            if id_ in spans:
                memberships[spans[id_]].add(cluster.attrib["id"])
    return {span: next(iter(groups)) for span, groups in memberships.items() if len(groups) == 1}


def timeline(layers, events):
    links = set()
    for row in layers["edu.mit.semantics.rep.timelink"]:
        category, relation, from_, to_, _ = row.text.split("|")
        if category != "TEMPORAL" or from_ not in events or to_ not in events:
            continue
        a, b = events[from_], events[to_]
        if a == b:
            continue
        if relation == "BEFORE":
            links.add(("before", a, b))
        elif relation == "AFTER":
            links.add(("before", b, a))
        elif relation == "SIMULTANEOUS":
            links.add(("overlap", *sorted((a, b))))
    return links


def extract(binary, text):
    result = subprocess.run(
        [str(binary), "document", "-"], input=text.encode("utf8"),
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=True,
    )
    return json.loads(result.stdout)


def record_predictions(counts, label, predicted, events, excluded):
    counts[f"{label}Matched"] += len(predicted & events.keys())
    counts[f"{label}Predictions"] += len(predicted - (excluded - events.keys()))


def match_arguments(gold, candidate, compatible):
    claimed = {}

    def assign(g, visited):
        for i, arg in enumerate(candidate):
            if i in visited or not compatible(g, arg):
                continue
            visited.add(i)
            if i not in claimed or assign(claimed[i], visited):
                claimed[i] = g
                return True
        return False

    return sum(assign(g, set()) for g in gold)


def overlap(left, right):
    return max(left[0], right[0]) < min(left[1], right[1])


def record_arguments(counts, gold, predicted):
    by_predicate = defaultdict(list)
    for anchor, span, role in sorted(gold):
        by_predicate[anchor].append((span, role))
    for anchor, labels in by_predicate.items():
        counts["goldArguments"] += len(labels)
        counts["goldArgumentsWithPredicate"] += len(labels) if anchor in predicted else 0
        arguments = [(tuple(a["span"]), a["role"]) for a in predicted.get(anchor, {}).get("arguments", [])]
        counts["candidateArgumentsOnAnnotatedPredicates"] += len(arguments)
        counts["exactArgumentSpans"] += match_arguments(labels, arguments, lambda g, p: g[0] == p[0])
        counts["overlappingArgumentSpans"] += match_arguments(labels, arguments, lambda g, p: overlap(g[0], p[0]))
        for role, label in ADJUNCTS.items():
            spans = [span for span, tag in labels if tag == role]
            typed = [span for span, tag in arguments if tag == label]
            candidate_spans = [span for span, _ in arguments]
            exact = match_arguments(spans, typed, lambda g, p: g == p)
            relaxed = match_arguments(spans, typed, overlap)
            boundary_oracle = match_arguments(spans, candidate_spans, overlap)
            counts[f"gold_{label}"] += len(spans)
            counts[f"predictedOnAnnotatedPredicates_{label}"] += len(typed)
            counts[f"exact_{label}"] += exact
            counts[f"overlapping_{label}"] += relaxed
            counts[f"boundaryDifference_{label}"] += relaxed - exact
            counts[f"missingPredicate_{label}"] += len(spans) if anchor not in predicted else 0
            counts[f"missingOverlappingArgument_{label}"] += len(spans) - boundary_oracle if anchor in predicted else 0
            counts[f"otherRoleOverlap_{label}"] += boundary_oracle - relaxed


def evaluate(candidate, archive, incumbent=None):
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == ARCHIVE_SHA256, "Unexpected ProppLearner edition"
    counts = Counter()
    with ZipFile(archive) as corpus:
        for name in sorted(n for n in corpus.namelist() if n.endswith(".sty")):
            text, events, excluded, roles = gold_document(corpus.read(name), counts)
            candidate_rows = extract(candidate, text)["propositions"]
            predicted = {tuple(p["predicate"]): p for p in candidate_rows}
            assert len(predicted) == len(candidate_rows)
            counts["works"] += 1
            counts["goldSingleTokenEvents"] += len(events)
            record_predictions(counts, "candidate", predicted.keys(), events, excluded)
            if incumbent:
                old = {tuple(e["trigger"]) for e in extract(incumbent, text)["events"]}
                record_predictions(counts, "incumbent", old, events, excluded)

            for predicate, gold_attributes in events.items():
                if gold_attributes is None:
                    counts["ambiguousEventFactuality"] += 1
                    continue
                negated, modal = gold_attributes
                counts["goldNegated"] += negated
                counts["goldModal"] += modal
                if (row := predicted.get(predicate)) is not None:
                    deny = row["polarity"] == "denied"
                    marked = row["modality"] in {"possible", "necessary", "conditional", "future"}
                    counts["matchedCorrectPolarity"] += deny == negated
                    counts["matchedNegated"] += negated
                    counts["matchedModal"] += modal
                    counts["matchedCorrectNegated"] += deny and negated
                    counts["matchedCorrectModal"] += marked and modal
                    counts["matchedPredictedNegated"] += deny
                    counts["matchedPredictedModal"] += marked

            record_arguments(counts, roles, predicted)
    assert counts["works"] == 15
    return dict(sorted(counts.items()))


if __name__ == "__main__":
    if len(sys.argv) not in {3, 4}:
        raise SystemExit("Usage: evaluate_propplearner.py GRAPH_BINARY PROPPLEARNER_ZIP [INCUMBENT_BINARY]")
    executable, archive, *baseline = map(lambda p: Path(p).resolve(), sys.argv[1:])
    output = evaluate(executable, archive, *baseline)
    print(json.dumps(output, indent=2))
