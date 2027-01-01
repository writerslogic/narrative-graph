"""Score Graph's native single-listener prediction on the marked turn."""
import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path


def normalized(name):
    return " ".join(re.findall(r"[^\W_]+", name.casefold()))


def predict(row, executable, evidence):
    text = row["before"] + row["turn"] + row["after"]
    offset = len(row["before"].encode())
    spans = [(offset + i, offset + j) for i, j in row["spans"]]
    evidence.write_text(json.dumps({"speakers": [
        {"quote": span, "speaker": row["cast"][row["speaker"]], "confidence": 1.0}
        for span in spans
    ]}))
    doc = subprocess.run([executable, "document", "--resolved", str(evidence), "-"],
                         input=text.encode(), capture_output=True, check=True)
    result = json.loads(doc.stdout)
    lines = result["dialogue"]["lines"]
    def overlap(line):
        return sum(max(0, min(end, b) - max(start, a))
                   for start, end in line["spoken_spans"] for a, b in spans)

    line = max(lines, key=overlap, default=None)
    if not line or not overlap(line) or not line.get("listener"):
        return []
    listener = line["listener"]
    forms = {normalized(listener)}
    for person in result["characters"]:
        if person["id"] == listener:
            forms.update(map(normalized, person["aliases"]))
    candidates = [cid for cid, name in row["cast"].items() if normalized(name) in forms]
    return candidates if len(candidates) == 1 else []


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        target = Path(directory) / "evidence.json"
        for line in sys.stdin:
            item = json.loads(line)
            prediction = predict(item, args.executable, target)
            print(json.dumps({"id": item["id"], "predicted": prediction}))
