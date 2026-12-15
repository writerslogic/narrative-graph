"""Run the narrative model over prepared LitBank speaker inputs and write
ModernBookNLP-scorer predictions: one quote per detected quotation, with the
speaker mention's cluster as speaker_char_id."""

import argparse
import json
import subprocess
import sys
from pathlib import Path

QUOTES = "\"'‘’“”"

cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument("binary", type=Path)
cli.add_argument("model", type=Path)
cli.add_argument("modernbooknlp", type=Path)
cli.add_argument("inputs", type=Path)
cli.add_argument("doc_order", type=Path)
cli.add_argument("output", type=Path)
cli.add_argument("--union", action="store_true", help="add double-quoted spans Graph did not report")
cli.add_argument("--graph", type=Path, help="take quotations from this Graph CLI's dialogue spoken spans")
args = cli.parse_args()
sys.path.insert(0, str(args.modernbooknlp / "evaluation"))
from booknlp_quotes_to_predictions import GoldCharIndex, project_span  # noqa: E402

def double_quotes(raw):
    text = raw.decode("utf8")
    spans, open_, byte = [], None, 0
    for ch in text:
        width = len(ch.encode("utf8"))
        if open_ is None and ch in "\"“":
            open_ = (byte, "”" if ch == "“" else ch)
        elif open_ is not None and ch == open_[1]:
            spans.append((open_[0], byte + width))
            open_ = None
        byte += width
    return spans


keys = [k for k in args.doc_order.read_text(encoding="utf8").splitlines() if k]
with args.output.open("w", encoding="utf8") as out:
    for key in keys:
        path = args.inputs / f"{key}.txt"
        text = path.read_text(encoding="utf8")
        raw = text.encode("utf8")
        command = [str(args.binary), str(args.model), str(path)]
        if args.graph:
            document = json.loads(subprocess.run([str(args.graph), "document", "-"], input=raw, capture_output=True, check=True).stdout)
            spans = {tuple(s) for line in document["dialogue"]["lines"] for s in line["spoken_spans"]}
            if args.union:
                spans |= {s for s in double_quotes(raw) if not any(s[0] < g[1] and g[0] < s[1] for g in spans)}
            spans = sorted(spans)
            kept = []
            for s in spans:
                if not kept or s[0] >= kept[-1][1]:
                    kept.append(s)
            spans_path = args.output.parent / "quote-spans.json"
            spans_path.write_text(json.dumps(kept))
            command.append(str(spans_path))
        run = subprocess.run(command, capture_output=True, check=True)
        analysis = json.loads(run.stdout)
        cache = args.output.parent / ("analyses-union" if args.union else "analyses-graph" if args.graph else "analyses")
        cache.mkdir(exist_ok=True)
        (cache / f"{key}.json").write_bytes(run.stdout)
        char_of = lambda b: len(raw[:b].decode("utf8"))
        index = GoldCharIndex(json.loads((args.inputs / f"{key}.offsets.json").read_text(encoding="utf8")))
        quotes = []
        for q in analysis["quotes"]:
            a, b = char_of(q["start"]), char_of(q["end"])
            while a < b and (text[a] in QUOTES or text[a].isspace()):
                a += 1
            while a < b and (text[b - 1] in QUOTES or text[b - 1].isspace()):
                b -= 1
            if a >= b:
                continue
            speaker = None
            if q["speaker"] is not None:
                speaker = analysis["mentions"][q["speaker"]]["cluster"]
            quotes.append({"quote_span": project_span(index, a, b), "speaker_char_id": speaker})
        out.write(json.dumps({"doc_key": key, "quotes": quotes}) + "\n")
        print(key, len(quotes), flush=True)
