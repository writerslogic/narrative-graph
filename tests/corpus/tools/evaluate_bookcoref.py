"""Score BOOKCOREF's archived models and Graph with the official CoNLL metrics."""

import argparse
import json
import sys
from collections import defaultdict
from itertools import chain
from pathlib import Path

from evaluate_propplearner import extract


def read_jsonl(path):
    with path.open(encoding="utf8") as stream:
        return [json.loads(line) for line in stream]


def source_from_tokens(sentences):
    text = []
    start, end = {}, {}
    byte = 0
    index = 0
    for sentence in sentences:
        for token in sentence:
            start[byte] = index
            text.append(token)
            byte += len(token.encode("utf8"))
            end[byte] = index
            index += 1
            text.append(" ")
            byte += 1
        text.append("\n")
        byte += 1
    return "".join(text), start, end


def graph_clusters(binary, sentences):
    text, first, last = source_from_tokens(sentences)
    data = extract(binary, text)
    clusters = defaultdict(set)
    for mention in data["mentions"]:
        a, b = mention["span"]
        if a in first and b in last and first[a] <= last[b]:
            clusters[mention["id"]].add((first[a], last[b]))
    return [sorted(mentions) for mentions in clusters.values() if mentions]


def archived_clusters(row, reference):
    if "predicted_clusters" not in row:
        assert row["sentences"] == reference
        return row["clusters"]
    tokens = list(chain.from_iterable(reference))
    assert all(a == b.replace("\\n", "\n") for a, b in zip(tokens, row["orig_tokens"], strict=True))
    to_word = row["orig_subtoken_map"]
    assert len(to_word) == sum(map(len, row["sentences"]))
    clusters = []
    for cluster in row["predicted_clusters"]:
        aligned = set()
        for a, b in cluster:
            assert 0 <= a <= b < len(to_word)
            assert 0 <= to_word[a] <= to_word[b] < len(tokens)
            aligned.add((to_word[a], to_word[b]))
        clusters.append(sorted(aligned))
    return clusters


def score(evaluator_type, gold, rows):
    evaluator = evaluator_type()
    for expected, predicted in zip(gold, rows, strict=True):
        def mapping(clusters):
            clusters = [tuple(map(tuple, group)) for group in clusters]
            return clusters, {mention: group for group in clusters for mention in group}

        reference, to_reference = mapping(expected["clusters"])
        found, to_found = mapping(predicted)
        evaluator.update(found, reference, to_found, to_reference)
    return {metric: dict(zip(("precision", "recall", "f1"), evaluator.get_prf(metric), strict=True))
            for metric in ("muc", "b_cubed", "ceafe", "conll2012")}


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("bookcoref_checkout", type=Path)
    cli.add_argument("gold", type=Path)
    cli.add_argument("--graph", type=Path)
    args = cli.parse_args()
    checkout = args.bookcoref_checkout.resolve()
    sys.path.insert(0, str(checkout))
    from src.metrics import OfficialCoNLL2012CorefEvaluator

    gold = read_jsonl(args.gold)
    results = {}
    reference = read_jsonl(checkout / "predictions/off_the_shelf/booknlp.jsonl")
    source = [row["sentences"] for row in reference]
    for path in sorted((checkout / "predictions").glob("*/*.jsonl")):
        if "_splitted" in path.name:
            continue
        rows = read_jsonl(path)
        assert [r["doc_key"] for r in rows] == [r["doc_key"] for r in gold]
        model = f"{path.parent.name}/{path.stem}"
        clusters = [archived_clusters(row, sentences) for row, sentences in zip(rows, source, strict=True)]
        results[model] = score(OfficialCoNLL2012CorefEvaluator, gold, clusters)
    if args.graph:
        assert source and all(source)
        clusters = [graph_clusters(args.graph.resolve(), sentences) for sentences in source]
        results["graph_prepared_token_reconstruction"] = score(
            OfficialCoNLL2012CorefEvaluator, gold, clusters
        )
    print(json.dumps({"works": len(gold), "results": results}, indent=2))


if __name__ == "__main__":
    main()
