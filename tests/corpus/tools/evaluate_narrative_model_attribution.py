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
args = cli.parse_args()
sys.path.insert(0, str(args.modernbooknlp / "evaluation"))
from booknlp_quotes_to_predictions import GoldCharIndex, project_span  # noqa: E402

keys = [k for k in args.doc_order.read_text(encoding="utf8").splitlines() if k]
with args.output.open("w", encoding="utf8") as out:
    for key in keys:
        path = args.inputs / f"{key}.txt"
        text = path.read_text(encoding="utf8")
        raw = text.encode("utf8")
        run = subprocess.run([str(args.binary), str(args.model), str(path)], capture_output=True, check=True)
        analysis = json.loads(run.stdout)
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
