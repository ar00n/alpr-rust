from run_paddleocr_v3_experiment import build_v3_config, validate_dataset_labels


def test_rejects_question_mark_labels(tmp_path):
    labels = tmp_path / "labels.txt"
    labels.write_text("images/a.webp\tB123?XYZ\n", encoding="utf-8")

    count, errors = validate_dataset_labels(str(labels))
    assert count == 0
    assert errors


def test_builds_separate_config(tmp_path):
    config = build_v3_config(str(tmp_path / "dataset"), str(tmp_path / "out"))
    assert "charset_nospace.txt" in config
    assert "train_list.txt" in config
    assert "PP-OCRv6" not in config
