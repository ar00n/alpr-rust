import random
import unittest

from split_dataset import split_real_rows


class RealSplitTests(unittest.TestCase):
    def test_keeps_same_label_in_one_split(self):
        rows = [(f"img-{i}", label) for label in ("B1234CD", "D5678EF", "L9012GH") for i in range(3)]
        train, val = split_real_rows(rows, random.Random(7), 0.34)
        train_labels = {label for _, label in train}
        val_labels = {label for _, label in val}
        self.assertTrue(train_labels.isdisjoint(val_labels))
        self.assertEqual(len(train) + len(val), len(rows))


if __name__ == "__main__":
    unittest.main()
