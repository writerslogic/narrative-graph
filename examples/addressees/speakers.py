"""Replace supplied speakers in input order with local Graph predictions."""

from audience import resolve, roster


def identify(document, exact, tokens):
    speaker = document["line"].get("speaker")
    if speaker is None:
        return None
    profile = {"line": {"listener": speaker}, "cast": document["cast"]}
    return resolve(profile, exact, tokens)[0]


def inferred_rows(rows, documents):
    book = None
    previous = None
    for key, row in rows.items():
        current = key.split("/")[0]
        if current != book:
            book = current
            previous = None
            exact, tokens = roster(row["cast"])
        who = identify(documents[key], exact, tokens)
        yield key, dict(row, speaker=who, previous=previous)
        previous = who
