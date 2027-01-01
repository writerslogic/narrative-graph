from unittest import TestCase

import numpy as np

from audience import examples, predict_set, resolve, roster


class Recipients(TestCase):
    def test_shared_alias_abstains_unique_given_name_matches(self):
        alias, names = roster({"A": "Rachel Wells", "B": "Sara Wells"})
        self.assertIsNone(
            resolve({"line": {"listener": "Wells"}, "cast": []}, alias, names)[0]
        )
        self.assertEqual(
            resolve({"line": {"listener": "SARA"}, "cast": []}, alias, names)[0], "B"
        )

    def test_output_can_grow_or_abstain(self):
        self.assertEqual(predict_set([], np.array([])), [])
        self.assertEqual(
            predict_set(["p", "q", "r"], np.array([0.93, 0.07, 0.92])), ["p", "r"]
        )

    def test_history_resets_and_only_sees_prior_speakers(self):
        def line(speaker, previous):
            return {
                "speaker": speaker,
                "previous": previous,
                "cast": {"a": "Anna", "b": "Martin", "c": "Anaïs"},
                "before": "",
                "turn": "Can you both hear me?",
                "after": "",
            }

        rows = {
            "b0/1": line("a", None),
            "b0/2": line("b", "a"),
            "b0/3": line("c", "b"),
            "b1/1": line("c", None),
        }
        details = {key: {"line": {}, "cast": []} for key in rows}
        events = list(examples(rows, details, True))
        self.assertEqual([event[1] for event in events], [[], ["a"], ["b", "a"], []])
        self.assertEqual(
            [event[1] for event in examples(rows, details, False)],
            [[], ["a"], ["b"], []],
        )
        self.assertTrue(events[2][2][0][10])
