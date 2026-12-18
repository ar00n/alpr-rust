from export_paddleocr_v3_onnx import validate_onnx_contract


def test_rejects_missing_dictionary(tmp_path):
    model = tmp_path / "rec_plat_v3.onnx"
    model.write_bytes(b"not an onnx model")

    try:
        validate_onnx_contract(str(model), str(tmp_path / "missing.txt"))
    except ValueError:
        return
    raise AssertionError("expected invalid artifact to be rejected")
