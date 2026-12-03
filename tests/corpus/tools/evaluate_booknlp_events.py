"""Re-score the released BookNLP Big event tagger on raw LitBank and ProppLearner."""

import argparse
import json
import sys
import tempfile
import time
from collections import Counter, defaultdict
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

from evaluate_caters import byte_offsets
from evaluate_event_records import extract_with_syntax, metrics, paired_interval, predicted_records, scores
from evaluate_propplearner import extract, gold_document
from prepare_dependency_syntax import load_parser, syntax_tokens


def booknlp(source, checkpoint, bert_config, threads):
    import spacy
    import torch
    from transformers import AutoConfig, BertModel, BertTokenizer

    sys.path.insert(0, str(source))
    from booknlp.common.pipelines import SpacyPipeline
    from booknlp.english.entity_tagger import LitBankEntityTagger

    torch.set_num_threads(threads)
    torch.manual_seed(0)
    config = AutoConfig.from_pretrained(bert_config, local_files_only=True)
    load_tokenizer = BertTokenizer.from_pretrained
    load_weights = torch.nn.Module.load_state_dict

    def load(module, weights, *args, **kwargs):
        obsolete = "bert.embeddings.position_ids"
        if module.__class__.__name__ == "Tagger" and obsolete in weights:
            positions = weights.pop(obsolete)
            assert positions.shape == (1, config.max_position_embeddings)
            assert torch.equal(positions[0], torch.arange(config.max_position_embeddings))
        return load_weights(module, weights, *args, **kwargs)

    with (
        patch.object(BertModel, "from_pretrained", side_effect=lambda _: BertModel(config)),
        patch.object(BertTokenizer, "from_pretrained", side_effect=lambda _, **kwargs:
            load_tokenizer(bert_config, local_files_only=True, **kwargs)),
        patch.object(torch.nn.Module, "load_state_dict", new=load),
    ):
        tagger = LitBankEntityTagger(
            str(checkpoint), str(source / "booknlp/english/data/entity_cat.tagset")
        )
    tagger.model.eval()
    parser = SpacyPipeline(spacy.load("en_core_web_sm", disable=["ner"]))

    @torch.inference_mode()
    def predict(text):
        offsets = byte_offsets(text)
        tokens = parser.tag(text)
        events = tagger.tag(tokens, doEvent=True, doEntities=False, doSS=False).get("events", {})
        result = set()
        for t in tokens:
            if t.token_id in events:
                assert parser.filter_ws(text[t.startByte:t.endByte]) == t.text
                result.add((offsets[t.startByte], offsets[t.endByte]))
        return result

    return predict


def litbank(corpus):
    for path in sorted(corpus.glob("*.ann")):
        text = path.with_suffix(".txt").read_text(encoding="utf8")
        byte = byte_offsets(text)
        heads = set()
        for line in path.read_text(encoding="utf8").splitlines():
            if not line.startswith("T"):
                continue
            _, descriptor, quote = line.split("\t")
            kind, a, b = descriptor.split()
            a, b = int(a), int(b)
            assert kind.upper() == "EVENT" and text[a:b] == quote
            heads.add((byte[a], byte[b]))
        yield text, heads


def realis(record):
    return (record["factuality"], record["modality"], record["polarity"]) == ("asserted", "actual", "asserted")


def trigger_counts(predicted, gold):
    return Counter(matchedHeads=len(predicted & gold), predictedHeads=len(predicted), goldHeads=len(gold))


def summarize(rows, metric, reference):
    result = {}
    for name, works in rows.items():
        total = sum(works, Counter())
        result[name] = metrics(total[f"matched{metric}"], total[f"predicted{metric}"], total[f"gold{metric}"])
        if name != reference:
            result[name]["deltaF1IntervalVsReference"] = paired_interval(rows[reference], works, metric)
    return result


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for name in ("booknlp_source", "checkpoint", "bert_config", "litbank", "propplearner", "candidate", "incumbent"):
        cli.add_argument(name, type=Path)
    cli.add_argument("--threads", type=int, default=1)
    cli.add_argument("--raw", type=Path)
    args = cli.parse_args()
    predictor = booknlp(args.booknlp_source.resolve(), args.checkpoint.resolve(), args.bert_config, args.threads)
    parser = load_parser("en_core_web_sm")
    durations = Counter()
    counts = defaultdict(list)
    role_counts = defaultdict(list)

    def parse(text, path):
        start = time.perf_counter()
        path.write_text(json.dumps(syntax_tokens(parser(text)), separators=(",", ":")), encoding="utf8")
        durations["syntaxInputSeconds"] += time.perf_counter() - start

    def timed(name, fn, *args):
        start = time.perf_counter()
        result = fn(*args)
        durations[name] += time.perf_counter() - start
        return result

    with tempfile.TemporaryDirectory() as temp:
        token_path = Path(temp) / "syntax.json"
        for text, gold in litbank(args.litbank):
            heads = timed("booknlpSeconds", predictor, text)
            parse(text, token_path)
            joint = timed("jointSeconds", extract_with_syntax, args.candidate, text, token_path, "joint")
            old = timed("incumbentSeconds", extract, args.incumbent, text)
            counts["booknlp"].append(trigger_counts(heads, gold))
            counts["graph_joint"].append(trigger_counts({a for a, r in predicted_records(joint).items() if realis(r)}, gold))
            counts["graph_incumbent"].append(trigger_counts({a for a, r in predicted_records(old).items() if realis(r)}, gold))
        with ZipFile(args.propplearner) as archive:
            for name in sorted(n for n in archive.namelist() if n.endswith(".sty")):
                text, events, excluded, roles = gold_document(archive.read(name), Counter())
                heads = timed("booknlpTransferSeconds", predictor, text)
                parse(text, token_path)
                independent = predicted_records(extract_with_syntax(args.candidate, text, token_path, "independent"))
                joint = predicted_records(extract_with_syntax(args.candidate, text, token_path, "joint"))
                stitched = {a: record for a, record in independent.items() if a in heads}
                role_counts["booknlp_plus_independent_roles"].append(scores(stitched, events, excluded, roles))
                role_counts["graph_joint"].append(scores(joint, events, excluded, roles))
                role_counts["booknlp_heads_only"].append(trigger_counts(heads - (excluded - events.keys()), events.keys()))
    if args.raw:
        args.raw.write_text(json.dumps({"litbank": counts, "propplearner": role_counts}, indent=2), encoding="utf8")
    output = {
        "litbankWorks": len(counts["booknlp"]),
        "litbankExactRealis": summarize(counts, "Heads", "booknlp"),
        "propplearnerEventHeads": summarize(role_counts, "Heads", "booknlp_heads_only"),
        "propplearnerRecordBoundaryAndStance": summarize(
            {name: rows for name, rows in role_counts.items() if name != "booknlp_heads_only"},
            "Records", "booknlp_plus_independent_roles",
        ),
        "seconds": dict(durations), "threads": args.threads,
    }
    print(json.dumps(output, indent=2))


if __name__ == "__main__":
    main()
