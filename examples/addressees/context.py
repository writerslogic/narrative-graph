"""Use a bounded neighborhood of Graph turns, including later inferred replies."""


def surround(doc, speaker, ids, values, width):
    left, right = doc["left"], doc["right"]
    present = doc["current"]
    pool = dict.fromkeys(ids)
    for line in present + left[:12] + right[:12]:
        for actor in [*line[:2], *line[4]]:
            if actor is not None and actor != speaker:
                pool.setdefault(actor)
    common = []
    features = {p: [] for p in pool}
    for side in (left, right):
        voices = [q[0] for q in side]
        listeners = [q[1] for q in side]
        for size in (3, 8, 24):
            active = set(voices[:size]) - {None, speaker}
            common.extend(
                [
                    len(active),
                    voices[:size].count(None),
                    voices[:size].count(speaker),
                    len(set(listeners[:size]) - {None, speaker}),
                ]
            )
        for who, cue in features.items():
            for role in [voices, listeners]:
                cue.append(role.index(who) if who in role else 100)
                cue.extend(role[:size].count(who) for size in (3, 8, 24))
            cue.extend(
                [
                    sum(q[2] and q[0] == who for q in side),
                    sum(q[3] for q in side[:8] if q[0] == who),
                    sum(who in q[4] for q in side[:8]),
                ]
            )
    common.extend(
        [len(pool), len(present), max((len(q[4]) for q in present), default=0)]
    )
    result = []
    for index, (who, cue) in enumerate(features.items()):
        base = values[index] if index < len(ids) else [0] * width
        result.append(
            [
                *base,
                *common,
                *cue,
                index >= len(ids),
                any(who in q[4] for q in present),
                any(who == q[0] for q in present),
            ]
        )
    return list(pool), result, common
