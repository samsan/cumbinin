//! Volumi di compravendita OMI: NTN, numero di transazioni normalizzate (ogni vendita conta per
//! la quota di proprietà ceduta). File annuali scaricati a mano dall'area riservata in
//! `data/inbox/ntn/`, normalizzati in `data/normalized/ntn_res.csv` (versionato).
//!
//! Di ogni archivio serve solo `VCN_*_<anno>_VALORI-RES.csv` (abitazioni): una riga per comune con
//! il codice catastale (`2025_CodCom`, `COD_COM`), le classi di superficie e il totale. Le intestazioni
//! cambiano negli anni (`NTN 2016_TOTALE`, `NTN 2020`, `NTN_2025`) e nel 2017 i campi sono tra
//! virgolette. Nel catasto tavolare (province di
//! Trieste e Gorizia, parte di quella di Udine) l'OMI non conta le compravendite: quei comuni mancano.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{Cursor, Read};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::omi::{read_csv, write_csv};
use crate::project::{list_files, Project};
use crate::text::{decode, norm_header, parse_num};

/// Comuni fusi dal 2016: codice catastale soppresso → comune di oggi. Le compravendite si sommano.
const MERGED: [(&str, &str); 2] = [
    ("E586", "M399"), // Ligosullo → Treppo Ligosullo (2018)
    ("L381", "M399"), // Treppo Carnico → Treppo Ligosullo (2018)
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NtnRow {
    pub year: u16,
    /// Codice catastale del comune di oggi.
    pub cat: String,
    /// Compravendite di abitazioni nell'anno.
    pub ntn: f32,
}

/// Un anno letto da un file: compravendite per comune dell'area, già riportate ai comuni di oggi.
struct YearTable {
    year: u16,
    ntn: BTreeMap<String, f32>,
}

pub fn ingest(p: &Project) -> Result<()> {
    let area = &p.cfg.area;
    let cats: HashSet<String> =
        crate::istat::load_comuni(p)?.into_iter().filter(|c| area.has_province(c.pro_com / 1000)).map(|c| c.cat).collect();

    // Come per l'OMI: si parte dal già normalizzato, gli anni letti dai file lo sostituiscono.
    let mut rows: BTreeMap<(u16, String), f32> =
        load_normalized(p)?.into_iter().filter(|r| cats.contains(&r.cat)).map(|r| ((r.year, r.cat), r.ntn)).collect();
    let files = list_files(&p.ntn_inbox_dir());
    let mut fresh: Vec<YearTable> = Vec::new();
    let mut warnings = Vec::new();
    for f in &files {
        let bytes = fs::read(f).with_context(|| format!("lettura di un file in {}", p.ntn_inbox_dir().display()))?;
        for t in read_file(&bytes, &cats, &mut warnings) {
            if fresh.iter().any(|y| y.year == t.year) {
                warnings.push(format!("anno {} presente in più file: tengo il primo", t.year));
            } else {
                fresh.push(t);
            }
        }
    }
    let years: BTreeSet<u16> = fresh.iter().map(|t| t.year).collect();
    rows.retain(|(y, _), _| !years.contains(y));
    for t in fresh {
        rows.extend(t.ntn.into_iter().map(|(cat, v)| ((t.year, cat), v)));
    }

    let out: Vec<NtnRow> = rows.into_iter().map(|((year, cat), ntn)| NtnRow { year, cat, ntn }).collect();
    write_csv(&p.normalized("ntn_res.csv"), &out)?;
    // Niente nomi di file nei messaggi: quelli dell'area riservata possono contenere il codice fiscale.
    let all: BTreeSet<u16> = out.iter().map(|r| r.year).collect();
    let span = |s: &BTreeSet<u16>| match (s.first(), s.last()) {
        (Some(a), Some(b)) => format!("{a}–{b}"),
        _ => "nessuno".into(),
    };
    let last = all.last().copied();
    eprintln!(
        "  compravendite NTN: {} file in inbox (anni {}) → normalizzate {} righe, anni {}, {} comuni con dati nel {}",
        files.len(),
        span(&years),
        out.len(),
        span(&all),
        out.iter().filter(|r| Some(r.year) == last).count(),
        last.map(|y| y.to_string()).unwrap_or_else(|| "—".into())
    );
    for w in warnings.iter().take(20) {
        eprintln!("  ⚠ {w}");
    }
    Ok(())
}

pub fn load_normalized(p: &Project) -> Result<Vec<NtnRow>> {
    read_csv(&p.normalized("ntn_res.csv"))
}

/// Tabelle annuali di un file: un CSV `VALORI-RES`, o un archivio ZIP che ne contiene.
fn read_file(bytes: &[u8], cats: &HashSet<String>, warnings: &mut Vec<String>) -> Vec<YearTable> {
    if !bytes.starts_with(b"PK") {
        return parse_res(&decode(bytes), cats, warnings).into_iter().collect();
    }
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        warnings.push("archivio ZIP non leggibile in data/inbox/ntn".into());
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else { continue };
        // Le altre tabelle (COM, PER, LISTA) riguardano negozi, uffici, box e l'elenco dei comuni.
        if !entry.name().to_ascii_uppercase().ends_with("VALORI-RES.CSV") {
            continue;
        }
        let mut buf = Vec::new();
        if entry.read_to_end(&mut buf).is_ok() {
            out.extend(parse_res(&decode(&buf), cats, warnings));
        }
    }
    out
}

/// Tabella `VALORI-RES`. Il totale è la colonna `NTN<anno>` o `NTN<anno>TOTALE` (intestazioni
/// normalizzate; le classi di superficie hanno un seguito, es. `NTN2025FINOA50MQ`): dà anche l'anno.
fn parse_res(text: &str, cats: &HashSet<String>, warnings: &mut Vec<String>) -> Option<YearTable> {
    let mut lines = text.lines();
    let header: Vec<String> = lines.next()?.split(';').map(norm_header).collect();
    let i_cat = header.iter().position(|h| h.ends_with("CODCOM"))?;
    let i_reg = header.iter().position(|h| h == "REGIONE");
    let total = |h: &str| -> Option<u16> {
        let y = h.strip_prefix("NTN")?;
        let y = y.strip_suffix("TOTALE").unwrap_or(y);
        if y.len() == 4 { y.parse().ok() } else { None }
    };
    let Some((i_tot, year)) = header.iter().enumerate().find_map(|(i, h)| Some((i, total(h)?))) else {
        warnings.push("tabella VALORI-RES senza colonna del totale NTN: saltata".into());
        return None;
    };
    let mut ntn: BTreeMap<String, f32> = BTreeMap::new();
    let mut unknown = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(';').map(|c| c.trim().trim_matches('"')).collect();
        // Nel 2017 ci sono righe a zero dei comuni non ancora nati (codice "non nati").
        let Some(&code) = f.get(i_cat).filter(|c| c.len() == 4) else { continue };
        let cat = MERGED.iter().find(|(old, _)| *old == code).map_or(code, |(_, new)| *new);
        if cats.contains(cat) {
            *ntn.entry(cat.to_string()).or_default() += parse_num(f.get(i_tot).copied().unwrap_or(""));
        } else if i_reg.and_then(|i| f.get(i)).is_some_and(|r| norm_header(r).starts_with("FRIULI")) {
            unknown.push(code.to_string());
        }
    }
    if !unknown.is_empty() {
        // Un comune FVG che non c'è più nell'elenco ISTAT: una fusione da aggiungere a MERGED.
        warnings.push(format!("{year}: codici catastali FVG non riconosciuti (fusioni?): {}", unknown.join(", ")));
    }
    Some(YearTable { year, ntn })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cats() -> HashSet<String> {
        ["H657", "M399", "I421"].into_iter().map(String::from).collect()
    }

    #[test]
    fn reads_totals_and_sums_merged_comuni() {
        let csv = "AREA;Regione;prov;2016_CodCom;NTN 2016 fino a 50_mq;NTN 2016 50 -| 85 mq;NTN 2016_TOTALE\n\
                   Nord Est;Friuli- Venezia Giulia;PN;H657;1;2,5;10,25\n\
                   Nord Est;Friuli- Venezia Giulia;UD;E586;0;1;2\n\
                   Nord Est;Friuli- Venezia Giulia;UD;L381;0;1;3,5\n\
                   Nord Est;Friuli- Venezia Giulia;UD;non nati;0;0;0\n\
                   Nord Est;Veneto;BL;I421;0;0;4\n\
                   Nord Est;Veneto;PD;A001;5;5;301,77\n\
                   Nord Est;Friuli- Venezia Giulia;UD;Z999;0;0;1\n";
        let mut w = Vec::new();
        let t = parse_res(csv, &cats(), &mut w).unwrap();
        assert_eq!(t.year, 2016);
        // Sacile; Ligosullo + Treppo Carnico = Treppo Ligosullo; Sappada quando era in Veneto.
        assert_eq!(t.ntn.get("H657"), Some(&10.25));
        assert_eq!(t.ntn.get("M399"), Some(&5.5));
        assert_eq!(t.ntn.get("I421"), Some(&4.0));
        assert_eq!(t.ntn.len(), 3, "fuori area: scartato");
        assert!(w.len() == 1 && w[0].contains("Z999"), "codice FVG sconosciuto segnalato: {w:?}");
    }

    #[test]
    fn total_header_variants() {
        for (h, row, year) in [
            ("2020_CodCom;NTN  2020 oltre 145 mq;NTN 2020", "H657;1;7", 2020),
            ("2025_CodCom;NTN_2025", "H657;7", 2025),
            ("\"Regione\";COD_COM;NTN   2017 oltre 145 mq;NTN 2017", "\"Friuli- Venezia Giulia\";\"H657\";1,000000;7,000000", 2017),
        ] {
            let t = parse_res(&format!("{h}\n{row}\n"), &cats(), &mut Vec::new()).unwrap();
            assert_eq!((t.year, t.ntn.get("H657").copied()), (year, Some(7.0)), "{h}");
        }
    }
}
