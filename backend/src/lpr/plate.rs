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
    let valid = !rule.require_digits
        || output.chars().enumerate().all(|(i, c)| {
            let kind = if i < prefix || i >= prefix + digits {
                Kind::Letter
            } else {
                Kind::Digit
            };
            fits(c, kind)
        });

    if valid {
        Some(output)
    } else {
        None
    }
}


/// Pecah plat ternormalisasi menjadi (prefix_len, digits_len) memakai aturan yang
/// sama dengan normalize_plate_with (split valid pertama). None bila bukan plat RI.
fn layout_split(rule: &FormatRule, plate: &str) -> Option<(usize, usize)> {
    let chars: Vec<char> = plate.chars().collect();
    let n = chars.len();
    if n < rule.min_len || n > rule.max_len {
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
            let fits_all = chars.iter().enumerate().all(|(i, &c)| {
                let kind = if i < prefix || i >= prefix + digits {
                    Kind::Letter
                } else {
                    Kind::Digit
                };
                fits(c, kind)
            });
            if fits_all {
                return Some((prefix, digits));
            }
        }
    }
    None
}

fn class_key(kind: Kind) -> char {
    match kind {
        Kind::Letter => 'L',
        Kind::Digit => 'D',
    }
}

fn class_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Letter => "letter",
        Kind::Digit => "digit",
    }
}

/// Ekstrak pasangan substitusi karakter dari (plat OCR salah -> plat benar):
/// (pos_class 'letter'|'digit', char_salah, char_benar). Hanya posisi yang
/// sejajar setelah alignment Levenshtein; insert/delete diabaikan.
pub fn extract_char_corrections(
    rule: &FormatRule,
    raw_plate: &str,
    corrected_plate: &str,
) -> Vec<(String, char, char)> {
    let Some((cp, cd)) = layout_split(rule, corrected_plate) else {
        return Vec::new();
    };
    let raw: Vec<char> = raw_plate.chars().collect();
    let cor: Vec<char> = corrected_plate.chars().collect();
    let (n, m) = (raw.len(), cor.len());
    if n == 0 || m == 0 {
        return Vec::new();
    }

    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=m {
        dp[0][j] = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = if raw[i - 1] == cor[j - 1] { 0 } else { 1 };
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }

    let (mut i, mut j) = (n, m);
    let mut out: Vec<(String, char, char)> = Vec::new();
    while i > 0 && j > 0 {
        let cost = if raw[i - 1] == cor[j - 1] { 0 } else { 1 };
        if dp[i][j] == dp[i - 1][j - 1] + cost {
            if cost == 1 {
                let rc = raw[i - 1];
                let cc = cor[j - 1];
                let kind = if j - 1 < cp || j - 1 >= cp + cd {
                    Kind::Letter
                } else {
                    Kind::Digit
                };
                if fits(rc, kind) && fits(cc, kind) && rc != cc {
                    out.push((class_name(kind).to_string(), rc, cc));
                }
            }
            i -= 1;
            j -= 1;
        } else if dp[i][j] == dp[i - 1][j] + 1 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out.reverse();
    out
}

/// Terapkan aturan karakter hasil belajar ke plat ternormalisasi.
/// Key: (class 'L'/'D', char salah) -> char benar. Hasil tetap harus cocok kelas
/// posisinya; kalau tidak, char dibiarkan.
pub fn apply_char_rules(
    rule: &FormatRule,
    plate: &str,
    rules: &std::collections::HashMap<(char, char), char>,
) -> String {
    if rules.is_empty() {
        return plate.to_string();
    }
    let Some((cp, cd)) = layout_split(rule, plate) else {
        return plate.to_string();
    };
    let chars: Vec<char> = plate.chars().collect();
    let mut changed = false;
    let out: String = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let kind = if i < cp || i >= cp + cd {
                Kind::Letter
            } else {
                Kind::Digit
            };
            let key = (class_key(kind), c);
            match rules.get(&key) {
                Some(&to) if to != c && fits(to, kind) => {
                    changed = true;
                    to
                }
                _ => c,
            }
        })
        .collect();
    if changed {
        out
    } else {
        plate.to_string()
    }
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
    use super::{apply_char_rules, apply_correction, extract_char_corrections, FormatRule};
    use std::collections::HashMap;

    #[test]
    fn extracts_character_pairs_from_alignment() {
        let r = FormatRule::default();
        // H->W di prefix huruf; 0->9 di blok angka
        let pairs = extract_char_corrections(&r, "H1600DN", "W1609DN");
        assert!(pairs.contains(&("letter".to_string(), 'H', 'W')), "{pairs:?}");
        assert!(pairs.contains(&("digit".to_string(), '0', '9')), "{pairs:?}");
        // B->U di suffix huruf
        let pairs = extract_char_corrections(&r, "L8556BCE", "L8556UCE");
        assert_eq!(pairs, vec![("letter".to_string(), 'B', 'U')]);
        // beda panjang (insert) -> tidak menghasilkan pasangan palsu untuk sisipan
        let pairs = extract_char_corrections(&r, "L126DBR", "L1264DBR");
        assert!(pairs.iter().all(|(_, a, b)| a != b), "{pairs:?}");
    }

    #[test]
    fn applies_char_rules_by_position_class() {
        let r = FormatRule::default();
        let mut rules = HashMap::new();
        rules.insert(('L', 'H'), 'W');
        rules.insert(('D', '0'), '9');
        // posisi huruf: H->W; posisi angka: 0->9
        assert_eq!(apply_char_rules(&r, "H1600DN", &rules), "W1699DN");
        // aturan digit tidak boleh mengubah huruf di suffix (D -> '9' tidak valid)
        let mut rules2 = HashMap::new();
        rules2.insert(('D', 'D'), '9');
        rules2.insert(('L', 'D'), 'K');
        assert_eq!(apply_char_rules(&r, "L1234D", &rules2), "L1234K");
        // aturan huruf tidak mengubah angka yang kebetulan sama
        let mut rules3 = HashMap::new();
        rules3.insert(('L', '1'), 'I');
        assert_eq!(apply_char_rules(&r, "L1234AB", &rules3), "L1234AB");
    }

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
