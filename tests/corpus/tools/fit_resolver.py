"""Fit the small contextual speaker scorer from provenance-checked development inputs."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np
from sklearn.neural_network import MLPClassifier

from compare_resolvers import Source, aliases, matches, pinned


def rows(binary, manifest):
    for item in json.loads(manifest.read_bytes())["works"]:
        root = manifest.parent
        source = Source(pinned(root / item["text"], item["text_sha256"]))
        gold = json.loads(pinned(root / item["gold"], item["gold_sha256"]))
        output, trace = json.loads(subprocess.check_output(
            [binary, "document", "-", "--speaker-candidates"],
            input=source.bytes, timeout=180,
        ))
        traces = {tuple(row["span"]): row["candidates"] for row in (trace["quotes"] if isinstance(trace, dict) else trace)}
        lines = output["dialogue"]["lines"]
        predicted = [source.quote(line["spoken_spans"], allow_empty=True) for line in lines]
        expected = [source.quote(row["spans"]) for row in gold["quotes"]]
        mapping = aliases(output["characters"], gold["identities"])
        for g, p in matches(expected, predicted).items():
            speakers = set(gold["quotes"][g]["speakers"])
            if not speakers:
                continue
            candidates = traces.get(tuple(lines[p]["span"]), ())
            if len(candidates) < 2:
                continue
            for name, features in candidates:
                if name is not None:
                    yield features, mapping.get(name) in speakers


def rust_float(value):
    return f"{float(value):.8f}"


def rust_array(array):
    return "[" + ", ".join(map(rust_float, array)) + "]"


def write(model, path):
    hidden, width = model.coefs_[0].T.shape
    text = "#![allow(clippy::excessive_precision)]\n\n"
    text += f"use super::speech::FEATURE_COUNT;\n\nconst HIDDEN: usize = {hidden};\n"
    text += "const INPUT: [[f32; FEATURE_COUNT]; HIDDEN] = [\n"
    text += "".join(f"    {rust_array(row)},\n" for row in model.coefs_[0].T)
    text += "];\n"
    text += f"const BIAS: [f32; HIDDEN] = {rust_array(model.intercepts_[0])};\n"
    text += f"const OUTPUT: [f32; HIDDEN] = {rust_array(model.coefs_[1].ravel())};\n"
    text += f"const OFFSET: f32 = {rust_float(model.intercepts_[1].item())};\n"
    text += """
pub(super) fn score(features: &[f32; FEATURE_COUNT]) -> f32 {
    INPUT.iter().zip(BIAS).zip(OUTPUT).fold(OFFSET, |score, ((weights, bias), output)| {
        let hidden = features.iter().zip(weights).fold(bias, |sum, (x, w)| sum + x * w);
        score + output * hidden.max(0.0)
    })
}
"""
    path.write_text(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("development_manifest", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    x, y = zip(*rows(args.binary.resolve(), args.development_manifest))
    model = MLPClassifier(
        hidden_layer_sizes=(12,), activation="relu", solver="lbfgs",
        max_iter=450, max_fun=30_000, random_state=46_083, alpha=3.0, tol=1e-6,
    )
    model.fit(np.asarray(x), np.asarray(y))
    write(model, args.output)
    print(json.dumps({"rows": len(y), "correct_candidate_rows": sum(y),
                      "features": len(x[0]), "iterations": model.n_iter_}))


if __name__ == "__main__":
    main()
