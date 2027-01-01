"""Synthetic boundary and ranking checks. No corpus or weights needed."""

import json
import tempfile
import unittest
from collections import Counter
from pathlib import Path

from evaluate import load, score
from prepare import partition


class BenchmarkTests(unittest.TestCase):
    def test_balances_books_and_penalizes_abstention(self):
        keys = ["a/12", "a/13", "b/1"]
        inputs = {k: {"cast": {"x": "A", "y": "B", "z": "C"}} for k in keys}
        gold = {k: {"kind": "implicit", "targets": ["x", "y"]} for k in keys}
        trial = {k: {"predicted": v} for k, v in zip(keys, [["y", "x"], ["x"], []])}
        results = score(inputs, gold, trial)
        self.assertAlmostEqual(results["all"]["book_macro_set_f1"], 5 / 12)
        self.assertAlmostEqual(results["all"]["turn_mean_set_f1"], 5 / 9)
        self.assertEqual(results["multi"]["exact_set_accuracy"], 1 / 3)
        self.assertEqual(results["implicit"]["coverage"], 2 / 3)
        trial[keys[0]]["predicted"] = ["x", "z"]
        self.assertEqual(score(inputs, gold, trial)["all"]["exact_set_accuracy"], 0)
        trial[keys[0]]["predicted"] = ["foreign"]
        with self.assertRaises(ValueError):
            score(inputs, gold, trial)
        del trial[keys[0]]
        with self.assertRaises(ValueError):
            score(inputs, gold, trial)

    def test_bad_submissions_fail_closed(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "submission.jsonl"
            for ids in (["x", "x"], "x", None, [5], [""], []):
                with self.subTest(ids=ids):
                    line = json.dumps({"id": "b/2", "predicted": ids}) + "\n"
                    path.write_text(line * (2 if ids == [] else 1))
                    with self.assertRaises(ValueError):
                        load(path, "predicted")

    def test_authors_do_not_cross_partitions(self):
        books = [{"Author Code": str(i % 19), "Folder Name": str(i)} for i in range(28)]
        splits = partition(books)
        self.assertEqual(Counter(splits.values()), {"train": 12, "dev": 3, "test": 4})
        self.assertEqual(splits, partition(books[::-1]))


if __name__ == "__main__":
    unittest.main()
