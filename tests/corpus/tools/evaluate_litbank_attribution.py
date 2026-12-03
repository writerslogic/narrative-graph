"""Project raw Graph quote predictions into the ModernBookNLP LitBank scorer."""

import argparse
import json
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

from evaluate_caters import byte_offsets
from evaluate_event_records import extract_with_syntax
from evaluate_propplearner import extract
from prepare_dependency_syntax import bounded_syntax, load_parser


QUOTES = "\"'‘’“”"


def predictions(key, text, document, index, project_span, use_propositions):
    scalars = {byte: char for char, byte in enumerate(byte_offsets(text))}
    evidence = defaultdict(set)
    if use_propositions:
        for row in document["propositions"]:
            if row["speaker"] is not None and row["utterance"] is not None:
                evidence[tuple(row["utterance"])].add(row["speaker"])
    quotes = []
    for line in document["dialogue"]["lines"]:
        ids = {identity for span in line["spoken_spans"] for identity in evidence[tuple(span)]}
        speaker = line["speaker"]
        if speaker is None and len(ids) == 1:
            speaker = next(iter(ids))
        for start, end in line["spoken_spans"]:
            a, b = scalars[start], scalars[end]
            while a < b and (text[a] in QUOTES or text[a].isspace()):
                a += 1
            while a < b and (text[b - 1] in QUOTES or text[b - 1].isspace()):
                b -= 1
            if a < b:
                quotes.append({"quote_span": project_span(index, a, b), "speaker_char_id": speaker})
    return {"doc_key": key, "quotes": quotes}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("graph", type=Path)
    cli.add_argument("modernbooknlp_checkout", type=Path)
    cli.add_argument("inputs", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    sys.path.insert(0, str(args.modernbooknlp_checkout / "evaluation"))
    from booknlp_quotes_to_predictions import GoldCharIndex, project_span

    binary = args.graph.resolve()
    order = (args.inputs / "doc_order.txt").read_text(encoding="utf8").splitlines()
    assert len(order) == len(set(order)) and order
    nlp = load_parser("en_core_web_sm")
    args.output.mkdir(parents=True, exist_ok=True)
    with (
        tempfile.TemporaryDirectory() as workspace,
        (args.output / "graph-dialogue.jsonl").open("w", encoding="utf8") as legacy,
        (args.output / "graph-propositions.jsonl").open("w", encoding="utf8") as joint,
    ):
        path = Path(workspace) / "syntax.json"
        for key in order:
            text = (args.inputs / f"{key}.txt").read_bytes().decode("utf8")
            index = GoldCharIndex(json.loads((args.inputs / f"{key}.offsets.json").read_text(encoding="utf8")))
            document = extract(binary, text)
            legacy.write(json.dumps(predictions(key, text, document, index, project_span, False)) + "\n")
            path.write_text(json.dumps(bounded_syntax(nlp, text), separators=(",", ":")), encoding="utf8")
            document = extract_with_syntax(binary, text, path, "joint")
            joint.write(json.dumps(predictions(key, text, document, index, project_span, True)) + "\n")
