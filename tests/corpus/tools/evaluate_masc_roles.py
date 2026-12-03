"""Check complete core-argument boundaries on a separately annotated MASC work."""

import argparse
import io
import json
import re
import tarfile
import tempfile
from collections import defaultdict
from pathlib import Path

from evaluate_caters import byte_offsets
from evaluate_event_records import extract_with_syntax, metrics, predicted_records, record_parts
from evaluate_propplearner import ROLE, extract
from prepare_dependency_syntax import bounded_syntax, load_parser


PTB_PUNCT = {
    "-LRB-": ("(",), "-RRB-": (")",), "``": ('"', "“", "‘"), "''": ('"', "”", "’"),
}
EMPTY_CATEGORY = re.compile(r"\*(?:PRO|T|ICH|EXP|PPA|RNR|U|NOT|\?)?\*(?:-\d+)?")


def trees(text):
    from nltk.tree import Tree

    block = []
    depth = 0
    for line in text.splitlines():
        if line.strip():
            block.append(line)
            depth += line.count("(") - line.count(")")
            if depth == 0:
                yield Tree.fromstring(" ".join(block))
                block = []
    assert not block


def align(source, forest):
    byte = byte_offsets(source)
    cursor = 0
    sentence_spans = []
    for tree in forest:
        spans = []
        for word, tag in tree.pos():
            if tag == "-NONE-" or EMPTY_CATEGORY.fullmatch(word):
                spans.append(None)
                continue
            while cursor < len(source) and source[cursor].isspace():
                cursor += 1
            options = PTB_PUNCT.get(word, (word,))
            expected = next((value for value in options if source.startswith(value, cursor)), None)
            if expected is None:
                raise ValueError(f"Treebank source mismatch at character {cursor}")
            spans.append((byte[cursor], byte[cursor + len(expected)]))
            cursor += len(expected)
        sentence_spans.append(spans)
    if source[cursor:].strip():
        raise ValueError("Treebank did not cover the full supplied text")
    return sentence_spans


def gold(treebank, propbank, source):
    forest = list(trees(treebank))
    aligned = align(source, forest)
    arguments, rejected = defaultdict(set), set()
    for line in propbank.splitlines():
        if not line.strip():
            continue
        sentence, index, _, _, _, _, *roles = line.split()
        sentence, index = int(sentence), int(index)
        tree, spans = forest[sentence], aligned[sentence]
        anchor = spans[index]
        if anchor is None:
            continue
        for role in roles:
            if match := ROLE.fullmatch(role):
                leaf, height, label = match.groups()
                if label.startswith("ARGM"):
                    continue
                leaf, height = int(leaf), int(height)
                leaf_path = tree.leaf_treeposition(leaf)
                branch = leaf_path[:-height] if height else leaf_path
                indexes = [n for n in range(len(spans))
                           if tree.leaf_treeposition(n)[:len(branch)] == branch]
                ranges = [spans[n] for n in indexes if spans[n] is not None]
                if not ranges:
                    rejected.add(anchor)
                else:
                    arguments[anchor].add((ranges[0][0], ranges[-1][1]))
            elif any(f"-ARG{i}" in role for i in range(6)):
                rejected.add(anchor)
    return {head: args for head, args in arguments.items() if head not in rejected}


def archive_read(archive, suffix):
    files = [p for p in archive.getmembers() if p.isfile() and p.name.endswith(suffix)]
    (name,) = files
    with io.TextIOWrapper(archive.extractfile(name), encoding="utf8") as stream:
        return stream.read()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("graph", type=Path)
    cli.add_argument("frozen", type=Path)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--work", default="lw1")
    args = cli.parse_args()
    with tarfile.open(args.archive, "r:gz") as archive:
        source = archive_read(archive, f"/written/{args.work}.txt")
        roles = gold(archive_read(archive, f"/written/{args.work}.mrg"),
                     archive_read(archive, f"/written/{args.work}.prop"), source)
    assert roles
    parser = load_parser("en_core_web_sm")
    with tempfile.TemporaryDirectory() as dirname:
        syntax = Path(dirname) / "syntax.json"
        syntax.write_text(json.dumps(bounded_syntax(parser, source)), encoding="utf8")
        variants = {"incumbent": extract(args.frozen.resolve(), source)}
        variants.update({
            name: extract_with_syntax(args.graph.resolve(), source, syntax, name)
            for name in ("independent", "shared", "joint")
        })
    results = {}
    for name, variant in variants.items():
        complete = localized = 0
        for anchor, item in predicted_records(variant).items():
            if anchor in roles:
                localized += 1
                complete += record_parts(item)[0] == roles[anchor]
        results[name] = metrics(complete, localized, len(roles))
    print(json.dumps({"works": 1, "goldRecords": len(roles), "results": results}, indent=2))
