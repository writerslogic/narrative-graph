"""Prepare dependency forests for the frozen Lens replay inputs."""

import argparse
import hashlib
import json
from pathlib import Path

from prepare_dependency_syntax import bounded_syntax, load_parser


def inputs(nonlinear, litbank):
    for path in sorted(nonlinear.glob("*.json")):
        work = json.loads(path.read_text(encoding="utf8"))
        if work["story_id"] == "S01" or work["source_index"] == 1:
            continue
        source = work["events_chronological"]
        yield "\n\n".join(source[i - 1] for i in work["syuzhet_order"])
    for path in sorted(litbank.glob("*.ann")):
        yield path.with_suffix(".txt").read_bytes().decode("utf8")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("nonlinear", type=Path)
    cli.add_argument("litbank", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--model", default="en_core_web_sm")
    args = cli.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    parser = load_parser(args.model)
    for text in inputs(args.nonlinear, args.litbank):
        key = hashlib.sha256(text.encode("utf8")).hexdigest()
        path = args.output / f"{key}.json"
        path.write_text(json.dumps(bounded_syntax(parser, text), separators=(",", ":")), encoding="utf8")
