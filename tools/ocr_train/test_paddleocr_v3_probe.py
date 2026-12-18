from paddleocr_v3_probe import probe_environment


def test_probe_reports_required_keys():
    result = probe_environment()
    assert "python" in result
    assert "paddleocr" in result
    assert "paddlepaddle" in result
