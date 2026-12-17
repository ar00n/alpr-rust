#!/usr/bin/env python3
"""Buat config_gpu.yml dari template sesuai folder kerja."""
import sys, pathlib, yaml

workdir, template, out = sys.argv[1], sys.argv[2], sys.argv[3]
wd = pathlib.Path(workdir).as_posix().rstrip("/")
cfg = yaml.safe_load(open(template, encoding="utf-8"))
g = cfg["Global"]
g.update({
    "use_gpu": True,
    "epoch_num": 20,
    "print_batch_step": 20,
    "save_model_dir": f"{wd}/out_ocr",
    "save_epoch_step": 5,
    "eval_batch_step": [0, 100],
    "pretrained_model": f"{wd}/en_PP-OCRv4_rec_train/best_accuracy",
    "character_dict_path": f"{wd}/dataset_ocr/charset_nospace.txt",
    "max_text_length": 12,
    "distributed": False,
    "use_visualdl": False,
    "save_res_path": f"{wd}/out_ocr/predicts.txt",
})
cfg["Architecture"]["Head"]["head_list"][1]["NRTRHead"]["max_text_length"] = 12
cfg["Train"]["dataset"]["data_dir"] = f"{wd}/dataset_ocr"
cfg["Train"]["dataset"]["label_file_list"] = [f"{wd}/dataset_ocr/rec_gt_train.txt"]
cfg["Train"]["dataset"]["transforms"][1]["RecConAug"]["max_text_length"] = 12
cfg["Train"]["sampler"]["first_bs"] = 24
cfg["Train"]["loader"]["batch_size_per_card"] = 24
cfg["Train"]["loader"]["num_workers"] = 2
cfg["Eval"]["dataset"]["data_dir"] = f"{wd}/dataset_ocr"
cfg["Eval"]["dataset"]["label_file_list"] = [f"{wd}/dataset_ocr/rec_gt_val.txt"]
cfg["Eval"]["loader"]["batch_size_per_card"] = 50
cfg["Eval"]["loader"]["num_workers"] = 2
yaml.safe_dump(cfg, open(out, "w", encoding="utf-8"), sort_keys=False, default_flow_style=False)
print("config ditulis:", out)
