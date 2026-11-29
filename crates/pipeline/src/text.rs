//! Decodifica dei file di testo delle fonti (UTF-8, UTF-16 con BOM, Windows-1252).

use encoding_rs::{Encoding, UTF_16LE, WINDOWS_1252};

pub fn decode(bytes: &[u8]) -> String {
    if let Some((enc, bom_len)) = Encoding::for_bom(bytes) {
        return enc.decode_without_bom_handling(&bytes[bom_len..]).0.into_owned();
    }
    // UTF-16LE senza BOM: molti zeri nei byte dispari.
    if bytes.len() > 16 && bytes.iter().skip(1).step_by(2).take(64).filter(|b| **b == 0).count() > 24 {
        return UTF_16LE.decode_without_bom_handling(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// Nome di colonna normalizzato: maiuscolo, solo lettere e cifre.
pub fn norm_header(h: &str) -> String {
    h.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Numero in formato italiano ("5,1", ",7", "1.100" non usato dall'OMI) o vuoto → 0.
pub fn parse_num(s: &str) -> f32 {
    let t = s.trim().trim_matches(['"', '\'']).replace(',', ".");
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f32>().unwrap_or(0.0)
}

/// Rimuove apici e spazi esterni (le descrizioni di zona OMI sono tra apici singoli).
pub fn clean(s: &str) -> String {
    s.trim().trim_matches(['\'', '"']).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_cp1252_and_utf16() {
        assert_eq!(decode(b"citt\xe0"), "città");
        let mut u16 = vec![0xFF, 0xFE];
        for c in "Cavolano\tSacile".encode_utf16() {
            u16.extend_from_slice(&c.to_le_bytes());
        }
        assert_eq!(decode(&u16), "Cavolano\tSacile");
    }

    #[test]
    fn italian_numbers() {
        assert_eq!(parse_num("5,1"), 5.1);
        assert_eq!(parse_num(",7"), 0.7);
        assert_eq!(parse_num("1100"), 1100.0);
        assert_eq!(parse_num(""), 0.0);
        assert_eq!(parse_num("\"4,4\""), 4.4);
    }

    #[test]
    fn headers() {
        assert_eq!(norm_header("Comune_ISTAT"), "COMUNEISTAT");
        assert_eq!(norm_header("DESCRIZIONE  ZONA"), "DESCRIZIONEZONA");
    }
}
