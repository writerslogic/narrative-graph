"""Data and submission format checks using an invented exchange."""
import csv
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from evaluate import load
from prepare import book_examples


class ProtocolTest(TestCase):
    def test_prior_speaker_is_the_immediately_preceding_turn(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "novel_text.txt").write_bytes("à11 22 33 44".encode())
            with (folder / "character_info.csv").open("w") as handle:
                csv.writer(handle).writerows([["Main Name", "Character ID"], ["A", "0"], ["B", "1"]])
            with (folder / "quotation_info.csv").open("w") as handle:
                csv.writer(handle).writerows([
                    ["quoteID", "quoteByteSpans", "speaker", "addressees", "quoteType"],
                    ["Q3", "[[11,13]]", "B", "['A','B','A']", "Implicit"],
                    ["Q1", "[[2,4]]", "B", "[]", "Explicit"],
                    ["Q2", "[[8,10],[5,7]]", "A", "['B']", "Explicit"],
                ])
            counts = Counter()
            pairs = list(book_examples("b00", folder, counts))
            self.assertEqual([x["previous"] for x, y in pairs], ["1", "0"])
            first, second = pairs
            self.assertEqual(first[0]["spans"], [[0, 2], [3, 5]])
            self.assertEqual(first[0]["before"], "à11 ")
            self.assertEqual(second[1]["targets"], ["0", "1"])
            self.assertEqual(counts["empty"], 1)
            self.assertNotIn("targets", first[0])
            self.assertNotIn("kind", first[0])

    def test_duplicate_fields_and_metadata_are_rejected(self):
        with TemporaryDirectory() as temp:
            path = Path(temp) / "guesses.jsonl"
            for row in ('{"id":"x/1","id":"x/2","predicted":[]}',
                        '{"id":"x/1","predicted":[],"targets":["a"]}'):
                path.write_text(row)
                with self.assertRaises(ValueError):
                    load(path, "predicted")
