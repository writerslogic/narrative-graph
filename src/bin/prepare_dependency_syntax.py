"""Convert local spaCy predictions to Narrative Graph's byte-offset syntax input."""

import argparse
import json
import re
import sys
from pathlib import Path


DEPENDENCIES = {
    "ROOT": "root", "nsubj": "subject", "csubj": "subject",
    "nsubjpass": "passive_subject", "csubjpass": "passive_subject",
    "dobj": "object", "obj": "object", "dative": "indirect_object",
    "iobj": "indirect_object", "ccomp": "complement", "xcomp": "open_complement",
    "acl": "clause", "advcl": "clause", "relcl": "relative_clause",
    "conj": "conjunct", "aux": "auxiliary", "auxpass": "passive_auxiliary",
    "mark": "marker", "neg": "negation", "advmod": "adverb",
    "acomp": "predicate", "attr": "predicate", "oprd": "predicate",
    "prt": "particle", "prep": "preposition", "pobj": "prepositional_object",
    "pcomp": "clause", "agent": "agent_phrase", "expl": "expletive",
    "poss": "possessor", "cc": "coordinator", "npadvmod": "temporal",
}


def load_parser(model):
    import spacy

    return spacy.load(model, exclude=["ner", "lemmatizer"])


def token_kind(token):
    if token.pos_ == "VERB":
        return {"VB": "infinitive", "VBG": "participle", "VBN": "participle"}.get(
            token.tag_, "verb"
        )
    if token.pos_ in {"NOUN", "PROPN", "PRON", "NUM"}:
        return "nominal"
    return {
        "AUX": "auxiliary", "ADJ": "adjective", "PUNCT": "punctuation", "SPACE": "punctuation",
    }.get(token.pos_, "other")


def syntax_tokens(document, base_byte=0, base_token=0):
    byte = [base_byte]
    for char in document.text:
        byte.append(byte[-1] + len(char.encode("utf8")))
    return [
        {
            "span": [byte[token.idx], byte[token.idx + len(token)]],
            "head": token.head.i + base_token,
            "kind": token_kind(token),
            "dependency": "root" if token.head.i == token.i else DEPENDENCIES.get(token.dep_, "other"),
        }
        for token in document
    ]


def passages(text):
    start = 0
    for match in re.finditer(r"\n(?:[ \t]*\n)+", text):
        yield text[start:match.start()], text[match.start():match.end()]
        start = match.end()
    yield text[start:], ""


def bounded_syntax(parser, text, limit=32768):
    def slices():
        base = 0
        for paragraph, separator in passages(text):
            start = 0
            while start < len(paragraph):
                end = min(len(paragraph), start + limit)
                if end < len(paragraph):
                    for cut in range(end, max(start, end - 1024), -1):
                        if paragraph[cut - 1].isspace():
                            end = cut
                            break
                chunk = paragraph[start:end]
                yield chunk, base
                base += len(chunk.encode("utf8"))
                start = end
            base += len(separator.encode("utf8"))

    tokens = []
    for document, base in parser.pipe(slices(), as_tuples=True, batch_size=8):
        tokens.extend(syntax_tokens(document, base, len(tokens)))
    return tokens


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--model", default="en_core_web_sm")
    cli.add_argument("--whole-document", action="store_true")
    args = cli.parse_args()
    text = sys.stdin.read() if str(args.source) == "-" else args.source.read_bytes().decode("utf8")
    parser = load_parser(args.model)
    tokens = syntax_tokens(parser(text)) if args.whole_document else bounded_syntax(parser, text)
    output = json.dumps(tokens, separators=(",", ":"))
    if str(args.output) == "-":
        sys.stdout.write(output)
    else:
        args.output.write_text(output, encoding="utf8")
