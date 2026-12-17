#!/usr/bin/env python3
"""Buat dataset OCR sintetis plat Indonesia (font plat RI) untuk fine-tune
recognizer PaddleOCR.

Contoh (dari root repo):

    docker run --rm -v "$PWD:/app" python:3.12-slim bash -c \
      "pip install -q pillow numpy && python /app/tools/synth_ocr_dataset.py \
         --out /app/dataset_ocr --count 3000 --val 300"

Keluaran:
    dataset_ocr/images/*.jpg
    dataset_ocr/rec_gt_train.txt   ->  images/xxx.jpg<TAB>W 8770 KE
    dataset_ocr/rec_gt_val.txt
    dataset_ocr/charset.txt        (A-Z, 0-9, spasi)
    dataset_ocr/preview.png        (contoh 12 gambar)

Font: semua .ttf di tools/fonts/ (default: INDONESIA_LICENSE_PLATE + FE_FONT, atribusi
di tools/fonts/README.txt). Pilih tertentu dengan --font (boleh diulang).

Catatan: data sintetis sebaiknya DICAMPUR crop asli dari History
(Export dataset) sebelum training — lihat docs/TRAIN_OCR.md.
"""

import argparse
import random
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageEnhance, ImageFilter, ImageFont

LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
DIGITS = "0123456789"

# Kode wilayah nyata (prefix 1-2 huruf) supaya distribusinya mirip lapangan.
PREFIXES = (
    ["A", "B", "D", "E", "F", "G", "H", "K", "L", "M", "N", "P", "R", "S", "T", "W", "Z"]
    + ["AA", "AB", "AD", "AG", "BA", "BE", "BG", "BK", "BL", "BM", "BN"]
    + ["DA", "DB", "DD", "DE", "DG", "DH", "DK", "DL", "DM", "DN", "DR"]
    + ["EA", "EB", "ED", "KB", "KH", "KT", "PA", "PB", "RI"]
)

# (latar, teks, border)
STYLES = [
    ("white", (243, 243, 240), (18, 18, 18)),   # plat putih (baru)
    ("black", (16, 16, 16), (240, 240, 240)),   # plat hitam (lama, pribadi)
    ("yellow", (232, 190, 22), (18, 18, 18)),   # plat kuning (angkutan/niaga)
]


def random_plate(rng: random.Random) -> str:
    prefix = rng.choice(PREFIXES)
    n_digits = rng.choices([1, 2, 3, 4], weights=[4, 14, 30, 52])[0]
    digits = rng.choice("123456789")
    digits += "".join(rng.choice(DIGITS) for _ in range(n_digits - 1))
    n_suffix = rng.choices([1, 2, 3], weights=[18, 46, 36])[0]
    suffix = "".join(rng.choice(LETTERS) for _ in range(n_suffix))
    return f"{prefix} {digits} {suffix}"


def draw_text_spaced(
    draw: ImageDraw.ImageDraw,
    xy: tuple[float, float],
    text: str,
    font: ImageFont.FreeTypeFont,
    size: int,
    fill,
) -> float:
    """Gambar teks manual per karakter (font tidak punya glyph spasi)."""
    x, y = xy
    space_w = size * 0.42
    for ch in text:
        if ch == " ":
            x += space_w
            continue
        draw.text((x, y), ch, font=font, fill=fill)
        x += font.getlength(ch)
    return x


def text_width(text: str, font: ImageFont.FreeTypeFont, size: int) -> float:
    space_w = size * 0.42
    total = 0.0
    for ch in text:
        total += space_w if ch == " " else font.getlength(ch)
    return total


def render_plate(text: str, font_path: str, rng: random.Random, final_height: int) -> Image.Image:
    """Render satu plat (belum augmentasi berat) pada resolusi kerja lalu perkecil."""
    _name, bg, fg = rng.choice(STYLES)
    work_h = 220
    font_size = int(work_h * rng.uniform(0.58, 0.66))
    font = ImageFont.truetype(font_path, font_size)
    # kecilkan sedikit bila teks panjang supaya tetap muat
    tw = text_width(text, font, font_size)
    pad_x = int(work_h * 0.18)
    pad_y = int(work_h * 0.16)
    plate_w = max(int(work_h * 2.55), int(tw + pad_x * 2))
    img = Image.new("RGB", (plate_w, work_h), bg)
    d = ImageDraw.Draw(img)

    # border (pilihan: ada/tidak)
    if rng.random() < 0.85:
        bw = max(2, int(work_h * rng.uniform(0.02, 0.035)))
        r = int(work_h * 0.09)
        d.rounded_rectangle(
            [bw, bw, plate_w - bw - 1, work_h - bw - 1], radius=r, outline=fg, width=bw
        )

    tx = (plate_w - tw) / 2
    ty = (work_h - font_size) / 2 - font_size * 0.10
    x_end = draw_text_spaced(d, (tx, ty), text, font, font_size, fg)

    # efek emboss/timbul: bayangan tipis di bawah-teks lalu teks utama
    if rng.random() < 0.5:
        shadow = tuple(max(0, min(255, c + (40 if sum(fg) < 200 else -40))) for c in fg[:3])
        draw_text_spaced(d, (tx + work_h * 0.008, ty + work_h * 0.012), text, font, font_size, shadow)
        draw_text_spaced(d, (tx, ty), text, font, font_size, fg)
    _ = x_end

    # perkecil ke tinggi akhir (mensimulasikan plat kecil di kamera)
    out_w = max(8, int(round(plate_w * final_height / work_h)))
    img = img.resize((out_w, final_height), Image.LANCZOS)
    return img


def augment(img: Image.Image, rng: random.Random) -> Image.Image:
    """Augmentasi realistis: miring/perspektif, blur, noise, kotor, cahaya."""
    w, h = img.size

    # rotasi kecil
    if rng.random() < 0.8:
        angle = rng.uniform(-8, 8)
        img = img.rotate(angle, resample=Image.BICUBIC, expand=False, fillcolor=img.getpixel((0, 0)))

    # perspektif ringan
    if rng.random() < 0.6:
        dx = w * rng.uniform(0.02, 0.08)
        dy = h * rng.uniform(0.02, 0.10)
        # urutan PIL QUAD: kiri-atas, kiri-bawah, kanan-bawah, kanan-atas
        quad = (
            rng.uniform(0, dx), rng.uniform(0, dy),
            rng.uniform(0, dx), h - rng.uniform(0, dy),
            w - rng.uniform(0, dx), h - rng.uniform(0, dy),
            w - rng.uniform(0, dx), rng.uniform(0, dy),
        )
        img = img.transform((w, h), Image.QUAD, quad, resample=Image.BICUBIC)

    # blur lembut (radius relatif terhadap tinggi plat) + sesekali blur gerak ringan
    if rng.random() < 0.6:
        img = img.filter(ImageFilter.GaussianBlur(max(0.3, h * rng.uniform(0.004, 0.020))))
    if rng.random() < 0.25 and h >= 36:
        k = rng.choice([3, 5])
        arr = np.asarray(img, dtype=np.float32)
        acc = arr * 2.0  # pusat lebih dominan supaya tidak terlalu smear
        for s in range(1, k // 2 + 1):
            acc[:, s:] += arr[:, :-s]
            acc[:, :-s] += arr[:, s:]
        arr = acc / (2.0 + 2 * (k // 2))
        img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8))

    arr = np.asarray(img, dtype=np.float32)

    # cahaya tidak rata (gradien) + kilau
    if rng.random() < 0.6:
        gx = np.linspace(rng.uniform(0.75, 1.0), rng.uniform(0.85, 1.15), w, dtype=np.float32)
        gy = np.linspace(rng.uniform(0.85, 1.05), rng.uniform(0.85, 1.1), h, dtype=np.float32)
        arr *= gy[:, None, None] * gx[None, :, None]
    if rng.random() < 0.25:
        glare = Image.new("L", (w, h), 0)
        gd = ImageDraw.Draw(glare)
        x0 = rng.uniform(0, w)
        gd.polygon(
            [(x0, 0), (x0 + w * 0.18, 0), (x0 + w * 0.05, h), (x0 - w * 0.12, h)],
            fill=int(rng.uniform(40, 110)),
        )
        glare = glare.filter(ImageFilter.GaussianBlur(2))
        ga = np.asarray(glare, dtype=np.float32)[..., None] / 255.0
        arr = arr * (1 - ga) + 245 * ga

    # noise sensor
    sigma = rng.uniform(1.0, 12.0)
    arr += rng.gauss(0, 1) * 0 + np.random.default_rng(rng.randint(0, 10**9)).normal(0, sigma, arr.shape)

    img = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8))

    # kotor: bercak / coretan tipis
    if rng.random() < 0.55:
        overlay = Image.new("RGBA", img.size, (0, 0, 0, 0))
        od = ImageDraw.Draw(overlay)
        for _ in range(rng.randint(1, 4)):
            cx, cy = rng.uniform(0, w), rng.uniform(0, h)
            rx, ry = rng.uniform(w * 0.03, w * 0.14), rng.uniform(h * 0.04, h * 0.16)
            col = rng.choice([(40, 35, 30), (90, 80, 70), (200, 195, 185)])
            od.ellipse([cx - rx, cy - ry, cx + rx, cy + ry], fill=col + (int(rng.uniform(20, 70)),))
        overlay = overlay.filter(ImageFilter.GaussianBlur(1.2))
        img = Image.alpha_composite(img.convert("RGBA"), overlay).convert("RGB")

    # kecerahan/kontras
    if rng.random() < 0.7:
        img = ImageEnhance.Brightness(img).enhance(rng.uniform(0.7, 1.2))
    if rng.random() < 0.7:
        img = ImageEnhance.Contrast(img).enhance(rng.uniform(0.75, 1.35))

    return img


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True, help="direktori output dataset")
    ap.add_argument("--count", type=int, default=3000, help="jumlah gambar train")
    ap.add_argument("--val", type=int, default=300, help="jumlah gambar validasi")
    ap.add_argument(
        "--font",
        action="append",
        help="file font (boleh diulang untuk campuran); default: semua .ttf di tools/fonts/",
    )
    ap.add_argument("--seed", type=int, default=42)
    args = ap.parse_args()

    if args.font:
        fonts = [str(Path(f)) for f in args.font]
    else:
        fonts = sorted(str(f) for f in (Path(__file__).parent / "fonts").glob("*.ttf"))
    missing = [f for f in fonts if not Path(f).exists()]
    if missing or not fonts:
        raise SystemExit(f"Font tidak ditemukan: {missing or '(tidak ada di tools/fonts)'}")

    rng = random.Random(args.seed)
    np.random.seed(args.seed)
    out = Path(args.out)
    img_dir = out / "images"
    img_dir.mkdir(parents=True, exist_ok=True)

    preview: list[tuple[str, Image.Image]] = []

    def make(split: str, idx: int, preview_pick: bool) -> str:
        text = random_plate(rng)
        # tinggi huruf/plat bervariasi: banyak yang kecil (lapangan) sampai besar
        final_h = int(rng.triangular(24, 96, 46))
        img = render_plate(text, rng.choice(fonts), rng, final_h)
        img = augment(img, rng)
        name = f"{split}_{idx:06d}_{text.replace(' ', '')}.jpg"
        q = rng.randint(35, 92)
        img.save(img_dir / name, "JPEG", quality=q)
        if preview_pick:
            preview.append((text, img.copy()))
        return f"images/{name}\t{text}"

    lines_train = [make("train", i, i < 12) for i in range(args.count)]
    lines_val = [make("val", i, False) for i in range(args.val)]

    (out / "rec_gt_train.txt").write_text("\n".join(lines_train) + "\n", encoding="utf-8")
    (out / "rec_gt_val.txt").write_text("\n".join(lines_val) + "\n", encoding="utf-8")
    charset = LETTERS + DIGITS + " "
    (out / "charset.txt").write_text("\n".join(list(charset)) + "\n", encoding="utf-8")

    # lembar pratinjau 4x3
    if preview:
        cell_w, cell_h = 300, 90
        sheet = Image.new("RGB", (cell_w * 4, cell_h * 3), (25, 25, 28))
        sd = ImageDraw.Draw(sheet)
        small = ImageFont.load_default()
        for i, (label, im) in enumerate(preview[:12]):
            im2 = im.copy()
            scale = min(1.0, (cell_w - 16) / im2.width, (cell_h - 30) / im2.height)
            im2 = im2.resize((max(1, int(im2.width * scale)), max(1, int(im2.height * scale))), Image.LANCZOS)
            x = (i % 4) * cell_w + (cell_w - im2.width) // 2
            y = (i // 4) * cell_h + 6 + (cell_h - 26 - im2.height) // 2
            sheet.paste(im2, (x, y))
            sd.text(((i % 4) * cell_w + 8, (i // 4) * cell_h + cell_h - 18), label, fill=(200, 200, 200), font=small)
        sheet.save(out / "preview.png")

    print(f"selesai: {args.count} train + {args.val} val -> {out} (font: {len(fonts)})")
    print(f"label: {out / 'rec_gt_train.txt'} | charset: {out / 'charset.txt'} | pratinjau: {out / 'preview.png'}")


if __name__ == "__main__":
    main()
