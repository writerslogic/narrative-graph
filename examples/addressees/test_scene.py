"""The given and automatic tracks must stay separate even for cached dialogue evidence."""

from unittest import TestCase

import numpy as np

from attribution import predicted
from evidence import extract
from rank import group_cut
from scene import Scene, scene_examples
from speakers import inferred_rows
from uncertainty import soft_examples


def sample(current, prior=None, text="Wait!", before=""):
    return {
        "speaker": current,
        "previous": prior,
        "cast": {"a": "Nora", "b": "Dave", "c": "Lee"},
        "before": before,
        "turn": text,
        "after": "",
        "spans": [[0, len(text.encode())]],
    }


def proof(person=None):
    return {"line": {"speaker": person}, "cast": []}


class SceneTest(TestCase):
    def test_exits_reentry_and_breaks(self):
        memory = Scene()
        memory.step(sample("a"), ["c"], [])
        memory.step(sample("b", "a"), ["c"], ["c"])
        cue = memory.step(sample("a", "b"), [], [])
        self.assertIn("c", cue[-1])
        memory.step(sample("c", "a"), [], [])
        self.assertNotIn("c", memory.step(sample("a", "c"), [], [])[-1])
        cue = memory.step(sample("a", "b", before="\nCHAPTER THREE\n"), [], [])
        self.assertEqual(cue[2], [])
        self.assertFalse(cue[4])

    def test_profile_ids_not_gold_or_previous_book(self):
        rows = {
            "one/1": sample("b", "c"),
            "one/2": sample("c", "b"),
            "two/1": sample("a", "b"),
        }
        docs = dict(zip(rows, [proof("Nora"), proof(), proof("Lee")], strict=True))
        blind = dict(inferred_rows(rows, docs))
        signatures = [(row["speaker"], row["previous"]) for row in blind.values()]
        self.assertEqual(signatures, [("a", None), (None, "a"), ("c", None)])
        changed = {k: dict(v, speaker="c", previous="a") for k, v in rows.items()}
        self.assertEqual(blind, dict(inferred_rows(changed, docs)))

    def test_unresolved_does_not_commit_uncertain_speaker_or_include_future_ids(self):
        rows = {
            "one/1": sample("a", "b"),
            "one/2": sample("c", "a"),
            "two/1": sample("b", "c"),
        }
        records = {k: proof() for k in rows}
        layout = [("one/1", ["a", "b"]), ("one/2", []), ("two/1", ["c"])]
        answers = predicted(rows, layout, np.array([0.19, 0.11, 0.91]))
        self.assertIsNone(answers["one/1"]["speaker"])
        self.assertIsNone(answers["two/1"]["previous"])
        examples = list(soft_examples(answers, records, True))
        self.assertEqual(examples[0][1], ["a", "b"])
        self.assertNotIn("c", examples[1][1])
        self.assertEqual(examples[2][1], ["c"])

    def test_group_can_include_a_silent_listener_but_not_across_books(self):
        rows = {
            "one/1": sample("a", None, "Good evening, Lee!"),
            "one/2": sample("b", "a"),
            "two/1": sample("b"),
        }
        docs = {k: proof() for k in rows}
        events = list(scene_examples(rows, docs, True))
        self.assertIn("c", events[1][1])
        self.assertNotIn("c", events[2][1])
        self.assertNotIn("c", list(scene_examples(rows, docs, False))[1][1])
        self.assertEqual(
            group_cut(
                ["a", "c"], np.array([0.95, 0.05]), np.array([0.9, 0.88]), 0.99, 2
            ),
            ["a", "c"],
        )
        self.assertEqual(
            group_cut(
                ["a", "c"], np.array([0.95, 0.05]), np.array([0.9, 0.88]), 0.01, 2
            ),
            ["a"],
        )
        self.assertEqual(group_cut([], np.array([]), np.array([]), 0.7, 2), [])

    def test_evidence_uses_byte_overlap_and_ignores_supplied_ids(self):
        row = sample("c", "b", "Ábcd", before="♥")
        row["id"] = "o/q"
        data = {
            "dialogue": {
                "lines": [
                    {"span": [0, 3], "spoken_spans": [[0, 3]], "speaker": "nora"},
                    {"span": [3, 8], "spoken_spans": [[3, 8]], "speaker": "lee"},
                    {"span": [8, 9], "spoken_spans": [[8, 9]], "speaker": "dave"},
                ]
            },
            "characters": [],
        }
        document = extract(row, data)
        self.assertEqual(document["line"]["speaker"], "lee")
        self.assertEqual(document["prior"]["speaker"], "nora")
        self.assertEqual(document["reply"]["speaker"], "dave")
        self.assertEqual(document, extract(dict(row, speaker="a", previous="b"), data))

    def test_automatic_speaker_features_ignore_delivered_roles(self):
        from attribution import speaker_matrix

        rows = {"p/1": sample("a", "c", "Nora, wait!"), "p/2": sample("c", "a", "Now?")}
        docs = {"p/1": proof("Dave"), "p/2": proof("Lee")}
        original, keys = speaker_matrix(rows, docs, True)
        disguised = {
            k: dict(item, speaker="b", previous="c") for k, item in rows.items()
        }
        changed, after = speaker_matrix(disguised, docs, True)
        self.assertEqual(keys, after)
        np.testing.assert_array_equal(original, changed)

    def test_later_turns_cannot_change_earlier_candidates(self):
        rows = {"b1/1": sample("a", "b"), "b1/2": sample("b", "a")}
        docs = {key: proof() for key in rows}
        original = list(scene_examples(rows, docs, True))
        rows["b1/3"] = sample("c", "b", "Lee, welcome back!")
        docs["b1/3"] = proof("Lee")
        self.assertEqual(original, list(scene_examples(rows, docs, True))[:2])
