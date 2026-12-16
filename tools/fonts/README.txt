Font plat Indonesia untuk generator data sintetis (tools/synth_ocr_dataset.py).

Sumber : "Indonesia License Plate" oleh antiskullz (antiskullz.deviantart.com)
          file asli: Indonesia License Plate.ttf + Misc/readme.txt dari
          Indonesia-License-Plate-Font.zip (diberikan pemilik proyek).
Lisensi: tidak dinyatakan eksplisit oleh pembuat (fan-made, gratis).
          Sematkan atribusi di atas; hapus file ini bila tidak ingin
          mendistribusikannya di repo.

Perubahan dari file asli:
- cmap Unicode diperbaiki (font asli memakai cmap symbol 0xF0xx sehingga
  tidak bisa dirender dengan teks ASCII biasa). Glyph tidak diubah.
- Properti font & glyph asli tetap; hanya tabel cmap diganti ke
  platform 3 (Unicode BMP) -> A-Z, 0-9.

Font ini punya glyph A-Z dan 0-9 saja (tanpa spasi); generator menggambar
teks per karakter dan menambahkan jarak manual untuk spasi.
