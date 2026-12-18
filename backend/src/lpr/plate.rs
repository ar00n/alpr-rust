//! Normalisasi plat nomor Indonesia + persiapan kontras untuk OCR.
//!
//! Layout plat RI: `1-2 huruf kode wilayah + 1-4 angka + 1-3 huruf` (3..=9 karakter,
//! tanpa pemisah). Skema warna yang harus didukung:
//!   - hitam di atas kuning (angkutan niaga)
//!   - hitam di atas putih  (dinas / listrik)
//!   - putih di atas hitam  (pribadi) -> perlu invert sebelum masuk model OCR
//!
//! Modul ini sengaja bebas dependency supaya logikanya bisa diuji terpisah.

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Letter,
    Digit,
}

fn to_letter(c: char) -> char {
    match c {
        '0' => 'O',
        '1' => 'I',
        '2' => 'Z',
        '3' => 'J',
        '5' => 'S',
        '6' => 'G',
        '7' => 'T',
        '8' => 'B',
        _ => c,
    }
}

fn to_digit(c: char) -> char {
    match c {
        'O' | 'Q' | 'D' => '0',
        'I' | 'L' => '1',
        'Z' => '2',
        'S' => '5',
        'B' => '8',
        'G' => '6',
        'J' => '3',
        'T' => '7',
        _ => c,
    }
}

fn fits(c: char, kind: Kind) -> bool {
    match kind {
        Kind::Letter => c.is_ascii_alphabetic(),
        Kind::Digit => c.is_ascii_digit(),
    }
}

/// Bisa dikoreksi ke tipe yang diharapkan (0<->O, 1<->I, 8<->B, ...).
fn repairable(c: char, kind: Kind) -> bool {
    match kind {
        Kind::Letter => to_letter(c).is_ascii_alphabetic(),
        Kind::Digit => to_digit(c).is_ascii_digit(),
    }
}

/// Buang semua pemisah, uppercase, buang karakter non-ASCII.
pub fn canonicalize(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Jarak edit antar plat untuk mengelompokkan varian OCR.
///
/// Tanda `?` berarti karakter yang tidak yakin, sehingga cocok dengan karakter
/// apa pun tanpa menambah biaya substitusi.
pub fn plate_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == cb || *ca == '?' || *cb == '?' {
                0
            } else {
                1
            };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Aturan format plat yang bisa dikonfigurasi lewat env (default = perilaku lama).
#[derive(Debug, Clone, Copy)]
pub struct FormatRule {
    pub min_len: usize,
    pub max_len: usize,
    pub prefix_max: usize,
    pub digits_max: usize,
    pub suffix_max: usize,
    /// None = otomatis (1 untuk panjang >= 6, 0 untuk pendek).
    pub max_repairs: Option<usize>,
    /// Wajib lolos validasi layout akhir (harus ada angka di blok tengah).
    pub require_digits: bool,
}

impl Default for FormatRule {
    fn default() -> Self {
        Self {
            min_len: 3,
            max_len: 9,
            prefix_max: 2,
            digits_max: 4,
            suffix_max: 3,
            max_repairs: None,
            require_digits: true,
        }
    }
}

impl FormatRule {
    pub fn from_env() -> Self {
        use crate::config::{bool_var, i64_var, usize_var};
        let default = Self::default();
        let repairs = i64_var("PLATE_MAX_REPAIRS", -1);

        Self {
            min_len: usize_var("PLATE_MIN_LEN", default.min_len).clamp(1, 16),
            max_len: usize_var("PLATE_MAX_LEN", default.max_len).clamp(1, 16),
            prefix_max: usize_var("PLATE_PREFIX_MAX", default.prefix_max).clamp(1, 4),
            digits_max: usize_var("PLATE_DIGITS_MAX", default.digits_max).clamp(1, 6),
            suffix_max: usize_var("PLATE_SUFFIX_MAX", default.suffix_max).clamp(1, 4),
            max_repairs: if repairs < 0 {
                None
            } else {
                Some(repairs as usize)
            },
            require_digits: bool_var("PLATE_REQUIRE_DIGITS", default.require_digits),
        }
    }
}

/// Teks OCR -> plat RI kanonik tanpa pemisah. `None` kalau tidak berbentuk plat RI.
///
/// Default: layout `1-2 huruf + 1-4 angka + 1-3 huruf` (3..=9 char), toleransi
/// maksimal 1 koreksi untuk panjang >= 6. Semua angka bisa ditimpa lewat env
/// (`PLATE_MIN_LEN`, `PLATE_MAX_LEN`, `PLATE_PREFIX_MAX`, `PLATE_DIGITS_MAX`,
/// `PLATE_SUFFIX_MAX`, `PLATE_MAX_REPAIRS`, `PLATE_REQUIRE_DIGITS`).
/// shortcut: tidak memvalidasi daftar kode wilayah, hanya pola; perketat kalau
/// ada false-accept di allow list.
pub fn normalize_plate(raw: &str) -> Option<String> {
    normalize_plate_with(&FormatRule::from_env(), raw)
}

pub fn normalize_plate_with(rule: &FormatRule, raw: &str) -> Option<String> {
    let canonical = canonicalize(raw);
    let n = canonical.len();
    if n < rule.min_len || n > rule.max_len {
        return None;
    }
    let chars: Vec<char> = canonical.chars().collect();

    // Cari pembagian yang paling cocok: (skor, jumlah koreksi, prefix, angka).
    // Skor menghitung char yang sudah benar ATAU bisa dikoreksi, supaya split yang
    // butuh 1 koreksi (mis. I->1) menang atas split yang menyisakan char tak terbaca.
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for prefix in 1..=rule.prefix_max {
        for digits in 1..=rule.digits_max {
            let Some(suffix) = n.checked_sub(prefix + digits) else {
                continue;
            };
            if suffix == 0 || suffix > rule.suffix_max {
                continue;
            }

            let mut score = 0;
            let mut repairs = 0;
            for (i, &c) in chars.iter().enumerate() {
                let kind = if i < prefix || i >= prefix + digits {
                    Kind::Letter
                } else {
                    Kind::Digit
                };
                if fits(c, kind) {
                    score += 1;
                } else {
                    repairs += 1;
                    if repairable(c, kind) {
                        score += 1;
                    }
                }
            }

            let is_better = match best {
                None => true,
                Some((best_score, best_repairs, _, _)) => {
                    score > best_score || (score == best_score && repairs < best_repairs)
                }
            };
            if is_better {
                best = Some((score, repairs, prefix, digits));
            }
        }
    }

    // Tie-break: kandidat yang lebih awal menang, sehingga kode wilayah 1 huruf
    // (B, D, F, L, ... mayoritas plat) dipilih saat ambigu secara statistik.
    let (_, repairs, prefix, digits) = best?;
    let max_repairs = rule
        .max_repairs
        .unwrap_or(if n >= 6 { 1 } else { 0 });
    if repairs > max_repairs {
        return None;
    }

    let output: String = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if i < prefix || i >= prefix + digits {
                to_letter(c)
            } else {
                to_digit(c)
            }
        })
        .collect();

    // Validasi akhir: hasil HARUS benar-benar berbentuk plat RI. Tanpa ini teks
    // seperti "Trucks" (tanpa angka) lolos karena "1 koreksi" dianggap cukup
    // padahal to_digit('U') tidak mengubah apa pun.
    // Aturan tambahan plat RI: blok angka tidak pernah diawali '0'
    // (mis. W 0135 AK mustahil -> tolak, jangan tebak jadi angka lain).
    let digit_first = output.chars().nth(prefix);
    let leading_zero = digit_first == Some('0');
    let valid = !rule.require_digits
        || (!leading_zero
            && output.chars().enumerate().all(|(i, c)| {
                let kind = if i < prefix || i >= prefix + digits {
                    Kind::Letter
                } else {
                    Kind::Digit
                };
                fits(c, kind)
            }));

    if valid {
        Some(output)
    } else {
        None
    }
}



/// Seperti `normalize_plate`, tetapi mengizinkan `?` sebagai tanda "tidak yakin".
/// `?` boleh menggantikan huruf (prefix/suffix) atau angka (blok tengah); posisi
/// dan panjang tetap harus berbentuk plat RI. Minimal 1 karakter diketahui.
pub fn normalize_plate_pattern(raw: &str) -> Option<String> {
    normalize_plate_pattern_with(&FormatRule::from_env(), raw)
}

pub fn normalize_plate_pattern_with(rule: &FormatRule, raw: &str) -> Option<String> {
    let upper: String = raw
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| c.is_ascii_alphanumeric() || *c == '?')
        .collect();
    if !upper.contains('?') {
        return normalize_plate_with(rule, raw);
    }
    let n = upper.len();
    if n < rule.min_len || n > rule.max_len {
        return None;
    }
    let chars: Vec<char> = upper.chars().collect();
    let known = chars.iter().filter(|&&c| c != '?').count();
    if known == 0 {
        return None;
    }
    for prefix in 1..=rule.prefix_max {
        for digits in 1..=rule.digits_max {
            let Some(suffix) = n.checked_sub(prefix + digits) else {
                continue;
            };
            if suffix == 0 || suffix > rule.suffix_max {
                continue;
            }
            let fit = chars.iter().enumerate().all(|(i, &c)| {
                if c == '?' {
                    return true;
                }
                if i == prefix && c == '0' {
                    return false; // angka tengah tidak boleh diawali 0
                }
                let kind = if i < prefix || i >= prefix + digits {
                    Kind::Letter
                } else {
                    Kind::Digit
                };
                fits(c, kind)
            });
            if fit {
                return Some(chars.iter().collect());
            }
        }
    }
    None
}


/// Ganti karakter plat dengan `?` bila skor OCR karakter itu < `threshold`.
/// Posisi & jumlah karakter tetap (layout tidak berubah); dipakai untuk kategori
/// "ragu" sehingga tidak memaksa menebak huruf/angka yang tidak yakin.
///
/// `raw_text` dan `raw_scores` harus sejajar (satu skor per karakter raw);
/// `plate` adalah plat ternormalisasi tanpa spasi. Mengembalikan None bila tidak
/// ada karakter yang perlu ditandai atau pemetaan tidak memungkinkan.
pub fn mask_uncertain_chars(
    raw_text: &str,
    raw_scores: &[f32],
    plate: &str,
    threshold: f32,
) -> Option<(String, usize)> {
    if threshold <= 0.0 {
        return None;
    }
    let raw_chars: Vec<char> = raw_text.chars().collect();
    if raw_chars.len() != raw_scores.len() {
        return None;
    }
    // Ambil skor hanya untuk karakter alfanumerik (sama seperti canonicalize).
    let alnum_scores: Vec<f32> = raw_chars
        .iter()
        .zip(raw_scores.iter())
        .filter(|(c, _)| c.is_ascii_alphanumeric())
        .map(|(_, s)| *s)
        .collect();
    let plate_chars: Vec<char> = plate.chars().collect();
    if alnum_scores.len() != plate_chars.len() || plate_chars.is_empty() {
        return None;
    }
    // FastALPR memberi skor seragam utk semua karakter; kalau semua sama,
    // lewati (tidak bisa tahu karakter mana yang ragu).
    if alnum_scores.len() > 1
        && alnum_scores
            .iter()
            .all(|s| (s - alnum_scores[0]).abs() < 1e-6)
    {
        return None;
    }
    let mut marked = 0usize;
    let masked: String = plate_chars
        .iter()
        .zip(alnum_scores.iter())
        .map(|(&c, &score)| {
            if score < threshold {
                marked += 1;
                '?'
            } else {
                c
            }
        })
        .collect();
    if marked == 0 {
        return None;
    }
    // Pastikan pola dengan '?' tetap berbentuk plat RI yang sah.
    let rule = FormatRule::from_env();
    normalize_plate_pattern_with(&rule, &masked)?;
    Some((masked, marked))
}

/// LUT 256 entri untuk crop plat: invert plat gelap (teks putih di bg hitam)
/// lalu percentile stretch 2%-98% supaya kontras kuning/putih/hitam seragam.
pub fn luma_lut(hist: &[u32; 256]) -> [u8; 256] {
    let total: u64 = hist.iter().map(|&c| c as u64).sum();
    let mut lut = [0u8; 256];

    if total == 0 {
        for (v, out) in lut.iter_mut().enumerate() {
            *out = v as u8;
        }
        return lut;
    }

    let lo_pct = crate::config::u64_var("PLATE_STRETCH_LO_PCT", 2).min(49);
    let hi_pct = crate::config::u64_var("PLATE_STRETCH_HI_PCT", 98)
        .max(lo_pct + 1)
        .min(100);
    let t_lo = total * lo_pct / 100;
    let t_med = total / 2;
    let t_hi = total * hi_pct / 100;

    let (mut lo, mut median, mut hi) = (0u8, 0u8, 255u8);
    let (mut got_lo, mut got_med, mut got_hi) = (false, false, false);
    let mut acc = 0u64;
    for v in 0..256usize {
        acc += hist[v] as u64;
        if !got_lo && acc >= t_lo {
            lo = v as u8;
            got_lo = true;
        }
        if !got_med && acc >= t_med {
            median = v as u8;
            got_med = true;
        }
        if !got_hi && acc >= t_hi {
            hi = v as u8;
            got_hi = true;
        }
    }
    if hi <= lo {
        hi = lo.saturating_add(1);
    }

    // Median ~ warna background (mayoritas piksel crop). Gelap = plat pribadi.
    let invert_median = crate::config::u32_var("PLATE_INVERT_MEDIAN", 128).min(255) as u8;
    let invert = median < invert_median;

    for v in 0..256usize {
        let x = if invert { 255 - v as u8 } else { v as u8 };
        lut[v] = if x <= lo {
            0
        } else if x >= hi {
            255
        } else {
            ((x - lo) as u32 * 255 / (hi - lo) as u32) as u8
        };
    }

    lut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm(raw: &str) -> Option<String> {
        normalize_plate(raw)
    }

    #[test]
    fn wildcard_patterns_accepted() {
        assert_eq!(
            super::normalize_plate_pattern("L 809? UCE").as_deref(),
            Some("L809?UCE")
        );
        assert_eq!(
            super::normalize_plate_pattern("b 299? sgw").as_deref(),
            Some("B299?SGW")
        );
        // tanpa '?' -> jalur normal biasa
        assert_eq!(
            super::normalize_plate_pattern("B 1234 XYZ").as_deref(),
            Some("B1234XYZ")
        );
        // semua '?' atau pola mustahil -> ditolak
        assert!(super::normalize_plate_pattern("??????").is_none());
        assert!(super::normalize_plate_pattern("ABC?DEF").is_none());
        assert!(super::normalize_plate_pattern("??").is_none());
    }

    #[test]
    fn indonesian_layouts() {
        for (raw, want) in [
            ("B 1234 XYZ", "B1234XYZ"),
            ("B1234XYZ", "B1234XYZ"),
            ("B-1234-XYZ", "B1234XYZ"),
            ("b 1234 xyz", "B1234XYZ"),
            ("B1234XYZ ", "B1234XYZ"),
            ("B 1234 XY", "B1234XY"),
            ("B1234XY", "B1234XY"),
            ("AB 1234 CD", "AB1234CD"),
            ("AB1234CD", "AB1234CD"),
            ("D 12 AB", "D12AB"),
            ("D-12-AB", "D12AB"),
            ("F 8891 XY", "F8891XY"),
            ("L 1234 AB", "L1234AB"),
            ("AB 1234 BCD", "AB1234BCD"),
            ("BG 8891 KA", "BG8891KA"),
            ("B 1 A", "B1A"),
        ] {
            assert_eq!(norm(raw).as_deref(), Some(want), "raw={raw}");
        }
    }

    #[test]
    fn masks_uncertain_chars_keeping_length() {
        // raw "L 554 GE" (8 char) skor: L .99, sp, 5 .99, 5 .40, 4 .99, sp, G .80, E .80
        let scores = vec![0.99, 0.99, 0.99, 0.40, 0.99, 0.99, 0.80, 0.80];
        let (masked, n) =
            super::mask_uncertain_chars("L 554 GE", &scores, "L554GE", 0.70).unwrap();
        assert_eq!((masked.as_str(), n), ("L5?4GE", 1));
        // pemetaan panjang beda -> None
        assert!(super::mask_uncertain_chars("L 554 GE", &scores[..4], "L554GE", 0.70).is_none());
        // skor seragam (FastALPR) -> dilewati
        assert!(super::mask_uncertain_chars(
            "L554GE",
            &[0.58; 6],
            "L554GE",
            0.70
        )
        .is_none());
        // semua di bawah ambang -> semua '?' -> pola tidak valid -> None
        assert!(super::mask_uncertain_chars("L554GE", &[0.2; 6], "L554GE", 0.70).is_none());
        // threshold 0 -> None
        assert!(super::mask_uncertain_chars("L554GE", &scores, "L554GE", 0.0).is_none());
    }

    #[test]
    fn plate_distance_treats_unknown_characters_as_wildcards() {
        assert!(plate_distance("H3?35?", "H3635FK") <= 2);
        assert!(plate_distance("?3635FK", "W3635FK") <= 2);
        assert!(plate_distance("W3635FK", "B1234XYZ") > 2);
    }

    #[test]
    fn rejects_leading_zero_in_digits() {
        assert!(norm("W 0135 AK").is_none());
        assert!(norm("B 0123 XY").is_none());
        assert!(norm("D 0 A").is_none());
        assert_eq!(norm("W 8135 AK").as_deref(), Some("W8135AK"));
        assert_eq!(norm("B 1034 XY").as_deref(), Some("B1034XY"));
    }

    #[test]
    fn ocr_confusions_are_repaired() {
        // "BI234XYZ" sengaja tidak diuji: itu bisa sah sebagai "BI 234 XYZ" (0 koreksi),
        // jadi sistem memilih tanpa koreksi. Kasus di bawah tidak punya tafsir bebas koreksi.
        assert_eq!(norm("B1Z34XYZ").as_deref(), Some("B1234XYZ")); // Z -> 2
        assert_eq!(norm("B1234XY2").as_deref(), Some("B1234XYZ")); // 2 -> Z
        assert_eq!(norm("81234XYZ").as_deref(), Some("B1234XYZ")); // 8 -> B
    }

    #[test]
    fn custom_rule_can_be_configured() {
        // Contoh: PLATE_SUFFIX_MAX=2 -> "W 8770 KE" (2 huruf) lolos, 3 huruf tidak
        let rule = FormatRule { suffix_max: 2, ..FormatRule::default() };
        assert_eq!(normalize_plate_with(&rule, "W 8770 KE").as_deref(), Some("W8770KE"));
        assert!(normalize_plate_with(&rule, "B 1234 XYZ").is_none());

        // Contoh: PLATE_REQUIRE_DIGITS=false -> teks tanpa angka ikut lolos
        let lax = FormatRule { require_digits: false, ..FormatRule::default() };
        assert!(normalize_plate_with(&FormatRule::default(), "Trucks").is_none());
        assert_eq!(normalize_plate_with(&lax, "Trucks").as_deref(), Some("TRUCKS"));

        // Contoh: PLATE_MIN_LEN=4 -> plat 3 karakter ditolak
        let min4 = FormatRule { min_len: 4, ..FormatRule::default() };
        assert_eq!(normalize_plate_with(&FormatRule::default(), "B 1 A").as_deref(), Some("B1A"));
        assert!(normalize_plate_with(&min4, "B 1 A").is_none());
    }

    #[test]
    fn rejects_junk() {
        assert!(norm("").is_none());
        assert!(norm("D-I--48").is_none()); // bukan plat RI setelah dinormalisasi
        assert!(norm("TRUCKSCALE").is_none()); // >9 karakter
        assert!(norm("1234567890123").is_none());
        assert!(norm("SELAMAT DATANG").is_none());
        // Teks OSD kamera ("TruckScale 3 IN") sempat terbaca "Trucks" dan lolos
        // normalisasi tanpa angka -> harus ditolak.
        assert!(norm("Trucks").is_none());
        assert!(norm("TruckScale").is_none());
        assert!(norm("TRUCKS").is_none());
    }

    #[test]
    fn lut_inverts_dark_plates() {
        // putih di atas hitam -> teks harus jadi gelap, background terang
        let mut hist = [0u32; 256];
        hist[25] = 900;
        hist[230] = 100;
        let lut = luma_lut(&hist);
        assert!(lut[230] < 128, "teks putih harus jadi gelap");
        assert!(lut[25] > 128, "bg hitam harus jadi terang");

        // hitam di atas kuning / putih -> tidak di-invert
        let mut hist = [0u32; 256];
        hist[200] = 900;
        hist[30] = 100;
        let lut = luma_lut(&hist);
        assert!(lut[200] > 128, "bg terang harus tetap terang");
        assert!(lut[30] < 128, "teks gelap harus tetap gelap");
    }

    #[test]
    fn lut_handles_empty_histogram() {
        let lut = luma_lut(&[0u32; 256]);
        assert_eq!(lut[0], 0);
        assert_eq!(lut[255], 255);
    }
}

/// Terapkan kamus koreksi hasil belajar (bacaan OCR salah -> plat benar).
/// Mengembalikan None bila tidak ada entri atau entri tidak mengubah apa-apa.
pub fn apply_correction(
    corrections: &std::collections::HashMap<String, String>,
    plate: &str,
) -> Option<String> {
    corrections
        .get(plate)
        .filter(|c| c.as_str() != plate)
        .cloned()
}

#[cfg(test)]
mod correction_tests {
    use super::apply_correction;
    use std::collections::HashMap;

    #[test]
    fn applies_learned_correction_only_when_needed() {
        let mut map = HashMap::new();
        map.insert("G7673TCA".to_string(), "B7673TDA".to_string());
        map.insert("W3007CH".to_string(), "W3007CH".to_string());
        assert_eq!(
            apply_correction(&map, "G7673TCA").as_deref(),
            Some("B7673TDA")
        );
        assert_eq!(apply_correction(&map, "W3007CH"), None); // identik -> abaikan
        assert_eq!(apply_correction(&map, "L5255T"), None); // tidak ada di kamus
    }
}
