"""Measure same-input CPU wall time and peak RSS for Graph document decoding."""

import argparse
import json
import os
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from prepare_dependency_syntax import bounded_syntax, load_parser


def worker(model, source, output):
    started = time.perf_counter()
    parser = load_parser(model)
    initialized = time.perf_counter()
    text = source.read_bytes().decode("utf8")
    output.write_text(json.dumps(bounded_syntax(parser, text), separators=(",", ":")), encoding="utf8")
    return {"startupSeconds": initialized - started, "preparationSeconds": time.perf_counter() - initialized}


def measure(command, stats):
    environment = os.environ | {"OMP_NUM_THREADS": "1", "OPENBLAS_NUM_THREADS": "1", "MKL_NUM_THREADS": "1"}
    began = time.perf_counter()
    subprocess.run(["/usr/bin/time", "-f", "%M", "-o", str(stats), *command],
                   stdout=subprocess.DEVNULL, check=True, env=environment)
    return time.perf_counter() - began, int(stats.read_text())


if __name__ == "__main__":
    import sys

    if sys.argv[1:2] == ["--worker"]:
        model, source, output = sys.argv[2:]
        print(json.dumps(worker(model, Path(source), Path(output))), file=sys.stderr)
        raise SystemExit
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("candidate", type=Path)
    cli.add_argument("incumbent", type=Path)
    cli.add_argument("source", type=Path)
    cli.add_argument("--repeats", type=int, default=5)
    cli.add_argument("--model", default="en_core_web_sm")
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        stats, syntax = root / "rss", root / "syntax.json"
        parser_cost = measure([sys.executable, __file__, "--worker", args.model, str(args.source), str(syntax)], stats)
        base = ["document", str(args.source)]
        commands = {
            "incumbent": [str(args.incumbent.resolve()), *base],
            "native": [str(args.candidate.resolve()), *base],
            "jointWithPreparedSyntax": [str(args.candidate.resolve()), *base, "--syntax", str(syntax)],
        }
        samples = {name: [] for name in commands}
        for command in commands.values():
            measure(command, stats)
        for i in range(args.repeats):
            order = list(commands)[i % len(commands):] + list(commands)[:i % len(commands)]
            for name in order:
                samples[name].append(measure(commands[name], stats))
        print(json.dumps({
            "bytes": args.source.stat().st_size,
            "syntaxBytes": syntax.stat().st_size,
            "syntaxPreparationCold": dict(zip(("seconds", "peakRssKiB"), parser_cost, strict=True)),
            "variants": {
                name: {
                    "medianSeconds": statistics.median(t for t, _ in timings),
                    "peakRssKiB": max(rss for _, rss in timings), "samples": timings,
                }
                for name, timings in samples.items()
            },
        }, indent=2))
