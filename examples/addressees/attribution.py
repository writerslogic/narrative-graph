"""Infer the current speaker from local Graph roles, narrative tags and past turns."""

import re
from collections import deque

import numpy as np
from sklearn.ensemble import HistGradientBoostingClassifier

from audience import normalized, roster
from scene import BREAK, QUOTE, REPORT, between, match


def speaker_rows(rows, evidence, memory):
    active = None
    for key, row in rows.items():
        book = key.split("/")[0]
        if book != active:
            active = book
            exact, unique = roster(row["cast"])
            titles = {
                cid: normalized(name).split() for cid, name in row["cast"].items()
            }
            recent = deque(maxlen=40)
            last = None
        note = evidence[key]
        line = note["line"]
        gap, broken = between(last, row)
        if BREAK.search(gap) or not memory:
            recent.clear()
        presences = {}
        for j, piece in enumerate(
            [
                gap,
                row["after"].split("“")[0].split('"')[0],
                row["turn"],
                row["before"],
                row["after"],
            ]
        ):
            # Only count names in a local window. Narration after a close quote often carries the tag.
            mentions = list(re.finditer(r"[^\W_]+", piece))
            if j in (0, 3):
                mentions.reverse()
            for idx, hit in enumerate(mentions):
                target = unique.get(hit.group().casefold())
                if not target:
                    continue
                left = piece[: hit.start()].rstrip()[-44:]
                right = piece[hit.end() :].lstrip()[:44]
                vals = [
                    idx,
                    len(left),
                    len(right),
                    int(bool(REPORT.search(left))),
                    int(bool(REPORT.search(right))),
                    int(
                        bool(
                            re.search(r"\b(?:to|at|by|toward)\s*$", left, re.IGNORECASE)
                        )
                    ),
                    int(hit.group().istitle()),
                ]
                presences.setdefault(target, {})
                presences[target].setdefault(j, vals)
        resolved = []
        for side in ["line", "prior", "reply"]:
            for role in ["speaker", "listener"]:
                resolved.append(match(note, role, side, exact, unique))
        speaker, _listener, prior, _, reply, _ = resolved
        people = list(dict.fromkeys([*resolved, *presences, *recent]))
        people = [who for who in people if who is not None]
        shared = [
            len(people),
            len(row["turn"]),
            len(gap),
            bool(REPORT.search(gap)),
            len(row["spans"]),
            bool("?" in row["turn"]),
            bool("!" in row["turn"]),
            len(QUOTE.findall(row["before"])),
            len(QUOTE.findall(row["after"])),
            len(presences),
            sum(x is not None for x in resolved),
            len(set(resolved) - {None}),
            speaker is None,
            prior == reply,
            (line.get("confidence") or 0),
            (line.get("listener_confidence") or 0),
            broken,
        ]
        cues = []
        for who in people:
            mention = presences.get(who, {})
            details = []
            for j in range(5):
                details += mention.get(j, [999, 999, 999, 0, 0, 0, 0])
            seen = list(recent)
            values = [
                *shared,
                *[who == v for v in resolved],
                len(mention),
                len(titles[who]),
                *details,
            ]
            if memory:
                values.extend(
                    [
                        seen.index(who) if who in seen else 100,
                        who in seen[:2],
                        seen.count(who),
                    ]
                )
                for n in [4, 10, 24]:
                    values.extend(
                        [seen[:n].count(who), len(set(seen[:n]) - {None, who})]
                    )
            cues.append(values)
        last = row
        recent.appendleft(speaker)
        yield key, people, cues


def speaker_matrix(rows, evidence, memory):
    data = []
    layout = []
    for key, actors, features in speaker_rows(rows, evidence, memory):
        layout.append((key, actors))
        data.extend(features)
    return np.asarray(data, np.float32), layout


def repair(train, details, evaluation, output, groups, history):
    x, layout = speaker_matrix(train, details, history)
    z, query = speaker_matrix(evaluation, output, history)
    y = np.array(
        [who == train[k]["speaker"] for k, candidates in layout for who in candidates]
    )
    blocked = np.array(
        [groups[k.split("/")[0]] for k, candidates in layout for who in candidates]
    )
    fit = np.zeros(len(y))
    probe = np.zeros(len(z))
    for fold in np.unique(blocked):
        held = blocked == fold
        model = HistGradientBoostingClassifier(
            max_iter=95,
            max_leaf_nodes=15,
            min_samples_leaf=40,
            l2_regularization=2.0,
            early_stopping=False,
            random_state=11,
        )
        model.fit(x[~held], y[~held])
        fit[held] = model.predict_proba(x[held])[:, 1]
        probe += model.predict_proba(z)[:, 1] / len(set(groups.values()))
    return predicted(train, layout, fit), predicted(evaluation, query, probe)


def predicted(rows, layout, values):
    pos = 0
    prior = None
    last = None
    result = {}
    for k, options in layout:
        book = k.split("/")[0]
        if book != last:
            prior = None
            last = book
        probs = values[pos : pos + len(options)]
        pos += len(options)
        if options:
            idx = probs.argmax()
            current = options[idx] if probs[idx] >= 0.20 else None
        else:
            current = None
        result[k] = dict(
            rows[k],
            speaker=current,
            previous=prior,
            choices={cid: float(pr) for cid, pr in zip(options, probs, strict=True)},
        )
        prior = current
    return result
