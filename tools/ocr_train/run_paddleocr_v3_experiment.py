"""Small, dependency-light helpers for the isolated PaddleOCR v3 experiment."""

from __future__ import annotations

import re
from pathlib import Path

PLATE_RE = re.compile(r"^[A-Z]{1,2}[1-9][0-9]{0,3}[A-Z]{1,3}$")


def validate_dataset_labels(path: str) -> tuple[int, list[str]]:
    accepted = 0
    errors: list[str] = []
    for line_no, raw_line in enumerate(Path(path).read_text(encoding="utf-8").splitlines(), 1):
        if not raw_line.strip():
            continue
        try:
            image, label = raw_line.split("\t", 1)
        except ValueError:
            errors.append(f"line {line_no}: expected image<TAB>label")
            continue
        label = label.strip().upper().replace(" ", "")
        if "?" in label:
            errors.append(f"line {line_no}: uncertain label is excluded")
        elif not image.strip():
            errors.append(f"line {line_no}: missing image")
        elif not PLATE_RE.fullmatch(label):
            errors.append(f"line {line_no}: invalid Indonesian plate label {label!r}")
        else:
            accepted += 1
    return accepted, errors


def build_v3_config(dataset_dir: str, output_dir: str) -> str:
    """Build a PaddleOCR v3-compatible CTC/NRTR recognition config.

    The architecture intentionally keeps the existing Rust contract: BGR input,
    48x320 preprocessing, CTC output, and a vocabulary with a trailing space class.
    """
    dataset = Path(dataset_dir).as_posix()
    output = Path(output_dir).as_posix()
    return f"""Global:
  debug: false
  use_gpu: true
  epoch_num: 20
  log_smooth_window: 20
  print_batch_step: 5
  save_model_dir: {output}
  save_epoch_step: 1
  eval_batch_step: [0, 1000]
  cal_metric_during_train: true
  pretrained_model:
  checkpoints:
  save_inference_dir:
  use_visualdl: false
  character_dict_path: {dataset}/charset_nospace.txt
  max_text_length: 10
  infer_mode: false
  use_space_char: true
  distributed: false
  save_res_path: {output}/eval.txt
Optimizer:
  name: Adam
  beta1: 0.9
  beta2: 0.999
  lr:
    name: Cosine
    learning_rate: 0.0005
    warmup_epoch: 5
  regularizer:
    name: L2
    factor: 0.00003
Architecture:
  model_type: rec
  algorithm: SVTR_LCNet
  Transform: null
  Backbone:
    name: PPLCNetV3
    scale: 0.95
  Head:
    name: MultiHead
    head_list:
      - CTCHead:
          Neck:
            name: svtr
            dims: 120
            depth: 2
            hidden_dims: 120
            kernel_size: [1, 3]
            use_guide: true
          Head:
            fc_decay: 0.00001
      - NRTRHead:
          nrtr_dim: 384
          max_text_length: 10
Loss:
  name: MultiLoss
  loss_config_list:
    - CTCLoss: null
    - NRTRLoss: null
PostProcess:
  name: CTCLabelDecode
Metric:
  name: RecMetric
  main_indicator: acc
Train:
  dataset:
    name: MultiScaleDataSet
    ds_width: false
    data_dir: {dataset}
    ext_op_transform_idx: 1
    label_file_list: [{dataset}/train_list.txt]
    transforms:
      - DecodeImage:
          img_mode: BGR
          channel_first: false
      - RecConAug:
          prob: 0.5
          ext_data_num: 2
          image_shape: [48, 320, 3]
          max_text_length: 10
      - RecAug: null
      - MultiLabelEncode:
          gtc_encode: NRTRLabelEncode
      - KeepKeys:
          keep_keys: [image, label_ctc, label_gtc, length, valid_ratio]
  sampler:
    name: MultiScaleSampler
    scales: [[320, 32], [320, 48], [320, 64]]
    first_bs: 24
    fix_bs: false
    divided_factor: [8, 16]
    is_training: true
  loader:
    shuffle: true
    batch_size_per_card: 24
    drop_last: true
    num_workers: 2
Eval:
  dataset:
    name: SimpleDataSet
    data_dir: {dataset}
    label_file_list: [{dataset}/val_list.txt]
    transforms:
      - DecodeImage:
          img_mode: BGR
          channel_first: false
      - MultiLabelEncode:
          gtc_encode: NRTRLabelEncode
      - RecResizeImg:
          image_shape: [3, 48, 320]
      - KeepKeys:
          keep_keys: [image, label_ctc, label_gtc, length, valid_ratio]
  loader:
    shuffle: false
    drop_last: false
    batch_size_per_card: 24
    num_workers: 2
"""


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("labels")
    args = parser.parse_args()
    count, errors = validate_dataset_labels(args.labels)
    print(f"accepted: {count}")
    for error in errors:
        print(f"error: {error}")
    raise SystemExit(1 if errors else 0)
