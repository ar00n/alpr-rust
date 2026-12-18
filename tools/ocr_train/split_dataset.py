from collections import defaultdict
import random


def split_real_rows(rows: list[tuple[object, str]], rng: random.Random, val_frac: float):
    """Split real samples by label so one plate cannot leak across train/validation."""
    groups: dict[str, list[tuple[object, str]]] = defaultdict(list)
    for row in rows:
        groups[row[1]].append(row)

    labels = list(groups)
    rng.shuffle(labels)
    target = round(len(rows) * min(1.0, max(0.0, val_frac)))
    val_labels: set[str] = set()
    val_count = 0
    for label in labels:
        if val_count >= target and val_labels:
            break
        val_labels.add(label)
        val_count += len(groups[label])

    train = [row for label in labels if label not in val_labels for row in groups[label]]
    val = [row for label in labels if label in val_labels for row in groups[label]]
    return train, val
