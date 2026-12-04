//! Quotazioni e perimetri OMI: lettura dei file originali (ZIP/CSV/KML/KMZ),
//! normalizzazione e scrittura in `data/normalized/`.
//!
//! Formati supportati, riconosciuti dai nomi di colonna:
//! - dal 2016: `QI_*_VALORI.csv` / `QI_*_ZONE.csv`, separatore `;`, riga di titolo
//!   "Quotazioni Immobiliari : ... - Semestre 2018/2 ...";
//! - ante 2016: tabelle `COMPLESSO`/`ZONE` separate da `|` (VALMIN, VALMAX, ...).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result};
use cumbinin_core::model::format_semester;
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::project::{list_files, write_atomic, Area, Lock, Project};
use crate::text::{clean, decode, norm_header, parse_num};

/// Tipologie residenziali OMI (codice, nome), nell'ordine mostrato dall'app.
pub const RESIDENTIAL: [(u8, &str); 5] = [
    (20, "Abitazioni civili"),
    (21, "Abitazioni di tipo economico"),
    (1, "Ville e villini"),
    (19, "Abitazioni signorili"),
    (22, "Abitazioni tipiche dei luoghi"),
];

/// Pertinenze della casa (codice, nome), dopo le abitazioni: le autorimesse commerciali (16) no.
pub const PARKING: [(u8, &str); 3] = [(13, "Box"), (14, "Posti auto coperti"), (15, "Posti auto scoperti")];

/// Tipologie tenute, nell'ordine dell'app: prima le abitazioni (gli indici dei link restano), poi le pertinenze.
pub fn kept_types() -> impl Iterator<Item = (u8, &'static str)> {
    RESIDENTIAL.into_iter().chain(PARKING)
}

#[derive(Serialize, Deserialize)]
pub struct ValueRow {
    pub sem: u16,
    pub pro_com: u32,
    pub cat: String,
    pub zona: String,
    pub cod_tip: u8,
    pub tipologia: String,
    pub stato: String,
    pub prevalente: bool,
    pub compr_min: f32,
    pub compr_max: f32,
    pub loc_min: f32,
    pub loc_max: f32,
    pub fonte: u8,
}

#[derive(Serialize, Deserialize)]
pub struct ZoneRow {
    pub sem: u16,
    pub pro_com: u32,
    pub cat: String,
    pub comune: String,
    pub fascia: String,
    pub zona: String,
    pub descrizione: String,
    pub fonte: u8,
}

#[derive(Serialize, Deserialize)]
pub struct Perimeter {
    pub sem: u16,
    /// Codice catastale del comune.
    pub cat: String,
    pub zona: String,
    /// Anelli in lon/lat (WGS84), arrotondati a 6 decimali (~10 cm).
    pub rings: Vec<Vec<[f64; 2]>>,
    pub fonte: u8,
}

#[derive(Default)]
pub struct OmiData {
    pub values: Vec<ValueRow>,
    pub zones: Vec<ZoneRow>,
    pub perimeters: Vec<Perimeter>,
}

/// Lettura di un file: filtro dell'area, priorità della fonte e avvisi.
struct Ctx<'a> {
    area: &'a Area,
    /// Codici catastali dei comuni dell'area: i perimetri si possono scaricare per tutta Italia.
    cats: &'a HashSet<String>,
    fonte: u8,
    warnings: Vec<String>,
    /// File GML incontrati (cartografia catastale, non perimetri OMI).
    gml: usize,
}

impl Ctx<'_> {
    fn in_area(&self, sigla: &str, pro_com: u32) -> bool {
        self.area.provinces.iter().any(|p| p.sigla.eq_ignore_ascii_case(sigla) || p.istat == pro_com / 1000)
    }
}

/// Semestre codificato come anno*10+semestre (20261 = 2026/1).
pub fn semester(year: &str, half: &str) -> u16 {
    year.parse::<u16>().unwrap_or(0) * 10 + half.parse::<u16>().unwrap_or(0)
}

pub fn sha256(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

// ---------------------------------------------------------------- ingest

pub fn ingest(p: &Project, lock: &mut Lock) -> Result<()> {
    let area = &p.cfg.area;
    let in_area = |pro_com: u32| area.has_province(pro_com / 1000);
    let cats: HashSet<String> = crate::istat::load_comuni(p)?
        .into_iter()
        .filter(|c| in_area(c.pro_com))
        .map(|c| c.cat)
        .collect();

    // Punto di partenza: i dati già normalizzati (versionati). I file letti qui sotto li
    // aggiornano, così chi non ha nella inbox i file originali non perde i semestri importati.
    let mut base = load_normalized(p)?;
    base.values.retain(|v| in_area(v.pro_com));
    base.zones.retain(|z| in_area(z.pro_com));
    base.perimeters.retain(|pm| cats.contains(&pm.cat));
    eprintln!(
        "  data/normalized (import precedente) → {} quotazioni, {} zone, {} perimetri",
        base.values.len(),
        base.zones.len(),
        base.perimeters.len()
    );

    // Cartelle in ordine di priorità crescente: a parità di chiave vince la fonte più autorevole.
    let mut inputs: Vec<_> = p
        .cfg
        .sources
        .iter()
        .filter(|s| s.id.starts_with("omi_"))
        .map(|s| (if s.kind == "manual" { p.inbox_dir() } else { p.raw_dir(&s.id) }, s.priority))
        .collect();
    inputs.sort_by_key(|(_, pr)| *pr);

    let mut data = OmiData::default();
    let mut warnings = Vec::new();
    for (dir, fonte) in &inputs {
        for f in list_files(dir) {
            let bytes = fs::read(&f).with_context(|| format!("lettura {}", f.display()))?;
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            let mut ctx = Ctx { area, cats: &cats, fonte: *fonte, warnings: Vec::new(), gml: 0 };
            let before = (data.values.len(), data.zones.len(), data.perimeters.len());
            process(&name, &bytes, &mut ctx, &mut data, 0);
            eprintln!(
                "  {} → {} quotazioni, {} zone, {} perimetri",
                f.strip_prefix(&p.root).unwrap_or(&f).display(),
                data.values.len() - before.0,
                data.zones.len() - before.1,
                data.perimeters.len() - before.2
            );
            if ctx.gml > 0 {
                ctx.warnings.push(format!(
                    "{name}: {} file GML ignorati (cartografia catastale, non perimetri OMI): per le zone servono i KML/KMZ",
                    ctx.gml
                ));
            }
            warnings.append(&mut ctx.warnings);
            if f.starts_with(p.inbox_dir()) {
                lock.inbox_ingested.insert(sha256(&bytes));
            }
        }
    }

    let data = dedupe(base, data);
    write_csv(&p.normalized("omi_values.csv"), &data.values)?;
    write_csv(&p.normalized("omi_zones.csv"), &data.zones)?;
    // Un perimetro per riga: git mostra bene che cosa cambia.
    let lines: Vec<String> = data.perimeters.iter().map(serde_json::to_string).collect::<Result<_, _>>()?;
    write_atomic(&p.normalized("omi_perimeters.json"), format!("[\n{}\n]\n", lines.join(",\n")).as_bytes())?;
    p.save_lock(lock)?;

    let span = |mut v: Vec<u16>| {
        v.sort();
        v.dedup();
        match (v.first(), v.last()) {
            (Some(a), Some(b)) => format!("{} → {} ({} semestri)", format_semester(*a), format_semester(*b), v.len()),
            _ => "nessuno".into(),
        }
    };
    eprintln!(
        "  normalizzati: {} quotazioni (abitazioni e pertinenze), {} zone, {} perimetri\n  semestri quotazioni: {}\n  semestri perimetri:  {}",
        data.values.len(),
        data.zones.len(),
        data.perimeters.len(),
        span(data.values.iter().map(|v| v.sem).collect()),
        span(data.perimeters.iter().map(|v| v.sem).collect())
    );
    for w in warnings.iter().take(20) {
        eprintln!("  ⚠ {w}");
    }
    Ok(())
}

fn process(name: &str, bytes: &[u8], ctx: &mut Ctx, out: &mut OmiData, depth: u8) {
    let lower = name.to_ascii_lowercase();
    if bytes.starts_with(b"PK") {
        if depth > 3 {
            return;
        }
        let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
            ctx.warnings.push(format!("{name}: archivio ZIP non leggibile"));
            return;
        };
        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else { continue };
            if entry.is_dir() {
                continue;
            }
            if entry.name().to_ascii_lowercase().ends_with(".gml") {
                ctx.gml += 1; // non serve decomprimerlo
                continue;
            }
            let ename = entry.name().to_string();
            let mut buf = Vec::with_capacity(entry.size() as usize);
            if entry.read_to_end(&mut buf).is_err() {
                ctx.warnings.push(format!("{name}/{ename}: lettura fallita"));
                continue;
            }
            process(&format!("{name}/{ename}"), &buf, ctx, out, depth + 1);
        }
        return;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).to_ascii_lowercase();
    if lower.ends_with(".kml") || head.contains("<kml") {
        let perimeters = parse_kml(&decode(bytes), name, ctx);
        out.perimeters.extend(perimeters.into_iter().filter(|pm| ctx.cats.contains(&pm.cat)));
    } else if lower.ends_with(".csv") || lower.ends_with(".txt") {
        parse_table(&decode(bytes), name, ctx, out);
    }
}

// ---------------------------------------------------------------- tabelle

fn semester_from_title(t: &str) -> Option<u16> {
    let re = Regex::new(r"(?i)semestre\s*(20\d\d|19\d\d)\s*/\s*([12])").unwrap();
    re.captures(t).map(|c| semester(&c[1], &c[2]))
}

/// Semestre dal nome file: `QI_294577_1_20182_VALORI.csv`, `2018-2.zip`, `UD 2015_1.txt`…
fn semester_from_name(n: &str) -> Option<u16> {
    let re = Regex::new(r"(?:^|\D)(20\d\d|19\d\d)[-_/ ]?([12])(?:\D|$)").unwrap();
    // Preferiamo l'ultima occorrenza (nome del file interno rispetto all'archivio).
    re.captures_iter(n).last().map(|c| semester(&c[1], &c[2]))
}

fn col(map: &HashMap<String, usize>, keys: &[&str]) -> Option<usize> {
    keys.iter().find_map(|k| map.get(*k).copied())
}

fn parse_table(text: &str, name: &str, ctx: &mut Ctx, out: &mut OmiData) {
    let lines: Vec<&str> = text.lines().collect();
    let Some(hidx) = lines.iter().take(6).position(|l| {
        let first = l.split([';', '|', ',', '\t']).next().unwrap_or("");
        matches!(norm_header(first).as_str(), "AREATERRITORIALE" | "AREATERR")
    }) else {
        return; // non è una tabella OMI
    };
    let title = lines[..hidx].join(" ");
    let header = lines[hidx];
    let delim = [b';', b'|', b'\t', b',']
        .into_iter()
        .max_by_key(|d| header.bytes().filter(|b| b == d).count())
        .unwrap();
    let file_name = name.rsplit('/').next().unwrap_or(name);
    let Some(sem) = semester_from_title(&title)
        .or_else(|| semester_from_name(file_name))
        .or_else(|| semester_from_name(name))
    else {
        ctx.warnings.push(format!(
            "{name}: semestre non riconosciuto (rinomina il file includendo AAAA-S, es. 2014-2)"
        ));
        return;
    };

    let body = lines[hidx..].join("\n");
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(body.as_bytes());
    let headers: HashMap<String, usize> = match rdr.headers() {
        Ok(h) => h.iter().enumerate().map(|(i, h)| (norm_header(h), i)).collect(),
        Err(_) => return,
    };

    let c_prov = col(&headers, &["PROV"]);
    let c_istat = col(&headers, &["COMUNEISTAT", "CODISTAT"]);
    let c_cat = col(&headers, &["COMUNEAMM", "COMUNE"]);
    let c_nome = col(&headers, &["COMUNEDESCRIZIONE", "DESCCOMUNE"]);
    let c_fascia = col(&headers, &["FASCIA"]);
    let c_zona = col(&headers, &["ZONA"]);
    let c_zdescr = col(&headers, &["ZONADESCR", "DESCRIZIONEZONA"]);
    let c_tip = col(&headers, &["CODTIP", "TIPOLOGIA"]);
    let c_tipd = col(&headers, &["DESCRTIPOLOGIA"]);
    let c_stato = col(&headers, &["STATO"]);
    let c_prev = col(&headers, &["STATOPREV", "STATOPREVALENTE"]);
    let c_cmin = col(&headers, &["COMPRMIN", "VALMIN"]);
    let c_cmax = col(&headers, &["COMPRMAX", "VALMAX"]);
    let c_lmin = col(&headers, &["LOCMIN"]);
    let c_lmax = col(&headers, &["LOCMAX"]);

    let (Some(c_zona), Some(c_istat)) = (c_zona, c_istat) else {
        ctx.warnings.push(format!("{name}: colonne ZONA/codice ISTAT mancanti"));
        return;
    };
    let is_values = c_cmin.is_some() && c_cmax.is_some() && c_tip.is_some();
    let get = |r: &csv::StringRecord, c: Option<usize>| c.and_then(|i| r.get(i)).map(clean).unwrap_or_default();

    for rec in rdr.records().flatten() {
        let prov = get(&rec, c_prov);
        let istat_digits: String = get(&rec, Some(c_istat)).chars().filter(|c| c.is_ascii_digit()).collect();
        let pro_com = istat_digits.parse::<u64>().map(|v| (v % 1_000_000) as u32).unwrap_or(0);
        if !ctx.in_area(&prov, pro_com) {
            continue;
        }
        let zona = get(&rec, Some(c_zona)).to_ascii_uppercase();
        if zona.is_empty() {
            continue;
        }
        let cat = get(&rec, c_cat).to_ascii_uppercase();
        if c_zdescr.is_some() {
            out.zones.push(ZoneRow {
                sem,
                pro_com,
                cat: cat.clone(),
                comune: get(&rec, c_nome),
                fascia: get(&rec, c_fascia).to_ascii_uppercase(),
                zona: zona.clone(),
                descrizione: get(&rec, c_zdescr),
                fonte: ctx.fonte,
            });
        }
        if is_values {
            let cod_tip: u8 = get(&rec, c_tip).parse().unwrap_or(0);
            let Some((_, tip_name)) = kept_types().find(|(c, _)| *c == cod_tip) else {
                continue; // solo abitazioni e pertinenze
            };
            let descr = get(&rec, c_tipd);
            let cmin = parse_num(&get(&rec, c_cmin));
            let cmax = parse_num(&get(&rec, c_cmax));
            if cmin <= 0.0 && cmax <= 0.0 {
                continue;
            }
            out.values.push(ValueRow {
                sem,
                pro_com,
                cat,
                zona,
                cod_tip,
                tipologia: if descr.is_empty() { tip_name.to_string() } else { descr },
                stato: get(&rec, c_stato).to_ascii_uppercase(),
                prevalente: get(&rec, c_prev).eq_ignore_ascii_case("P"),
                compr_min: cmin,
                compr_max: cmax,
                loc_min: parse_num(&get(&rec, c_lmin)),
                loc_max: parse_num(&get(&rec, c_lmax)),
                fonte: ctx.fonte,
            });
        }
    }
}

// ---------------------------------------------------------------- KML
// ---------------------------------------------------------------- KML

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(close)? + a;
    Some(&s[a..b])
}

fn data_value(chunk: &str, name: &str) -> Option<String> {
    let key = format!("name=\"{name}\"");
    let at = chunk.find(&key)?;
    between(&chunk[at..], "<value>", "</value>").map(clean)
}

/// "lon,lat,alt lon,lat,alt …" → punti arrotondati a 6 decimali (~10 cm).
fn parse_coords(s: &str) -> Vec<[f64; 2]> {
    let round6 = |v: f64| (v * 1e6).round() / 1e6;
    s.split_whitespace()
        .filter_map(|t| {
            let mut it = t.split(',');
            let lon = it.next()?.parse::<f64>().ok()?;
            let lat = it.next()?.parse::<f64>().ok()?;
            Some([round6(lon), round6(lat)])
        })
        .collect()
}

fn parse_kml(text: &str, name: &str, ctx: &mut Ctx) -> Vec<Perimeter> {
    let re_sem = Regex::new(r"(20\d\d)\s*/\s*([12])\b").unwrap();
    let doc_name = between(text, "<name>", "</name>").unwrap_or("");
    let doc_sem = re_sem.captures(doc_name).map(|c| semester(&c[1], &c[2])).or_else(|| semester_from_name(name));
    let re_name_zone = Regex::new(r"(?i)zona\s+omi\s+([A-Z0-9]+)").unwrap();
    let re_desc_cat = Regex::new(r"(?i)Cod\.\s*Naz\.\s*Comune\s*</b>\s*</td>\s*<td>\s*([A-Z]\d{3})").unwrap();
    let re_desc_sem = Regex::new(r"(?i)Anno\s*/\s*Semestre\s*</b>\s*</td>\s*<td>\s*(20\d\d)\s*/\s*([12])").unwrap();

    let mut out = Vec::new();
    for chunk in text.split("<Placemark").skip(1) {
        let chunk = chunk.split("</Placemark>").next().unwrap_or(chunk);
        let pm_name = between(chunk, "<name>", "</name>").unwrap_or("");
        let zona = data_value(chunk, "CODZONA")
            .or_else(|| re_name_zone.captures(pm_name).map(|c| c[1].to_string()))
            .map(|z| z.to_ascii_uppercase());
        let cat = data_value(chunk, "CODCOM").or_else(|| re_desc_cat.captures(chunk).map(|c| c[1].to_string()));
        let sem = re_desc_sem.captures(chunk).map(|c| semester(&c[1], &c[2])).or(doc_sem);
        let rings: Vec<Vec<[f64; 2]>> = chunk
            .split("<coordinates>")
            .skip(1)
            .filter_map(|c| c.split("</coordinates>").next())
            .map(parse_coords)
            .filter(|r| r.len() >= 3)
            .collect();
        match (zona, cat, sem) {
            (Some(zona), Some(cat), Some(sem)) if !rings.is_empty() => {
                out.push(Perimeter { sem, cat: cat.to_ascii_uppercase(), zona, rings, fonte: ctx.fonte })
            }
            (_, _, None) => ctx.warnings.push(format!("{name}: semestre del perimetro non riconosciuto")),
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------- normalizzazione

/// Una riga per chiave: vince la fonte con priorità più alta e, a parità, l'ultima letta.
fn keep_best<K: Ord, T>(rows: impl IntoIterator<Item = T>, key: impl Fn(&T) -> K, fonte: impl Fn(&T) -> u8) -> Vec<T> {
    let mut best: BTreeMap<K, T> = BTreeMap::new();
    for r in rows {
        let k = key(&r);
        if best.get(&k).is_none_or(|old| fonte(old) <= fonte(&r)) {
            best.insert(k, r);
        }
    }
    best.into_values().collect()
}

/// Unisce i dati dell'import precedente (`base`) con quelli appena letti (`fresh`), che
/// arrivano dopo: a parità di fonte vincono loro.
fn dedupe(base: OmiData, fresh: OmiData) -> OmiData {
    let values = keep_best(
        base.values.into_iter().chain(fresh.values),
        |v| (v.sem, v.pro_com, v.zona.clone(), v.cod_tip, v.stato.clone()),
        |v| v.fonte,
    );
    let zones = keep_best(base.zones.into_iter().chain(fresh.zones), |z| (z.sem, z.pro_com, z.zona.clone()), |z| z.fonte);

    // Perimetri: per ogni comune un solo gruppo: il semestre più recente, poi la fonte migliore,
    // poi il dato appena letto. Mai due copie della stessa zona: con la regola pari-dispari
    // gli anelli doppi si annullerebbero.
    let all: Vec<(Perimeter, bool)> =
        base.perimeters.into_iter().map(|pm| (pm, false)).chain(fresh.perimeters.into_iter().map(|pm| (pm, true))).collect();
    let mut best: HashMap<String, (u16, u8, bool)> = HashMap::new();
    for (pm, is_fresh) in &all {
        let k = (pm.sem, pm.fonte, *is_fresh);
        let e = best.entry(pm.cat.clone()).or_insert(k);
        *e = (*e).max(k);
    }
    let mut perims: Vec<Perimeter> = all
        .into_iter()
        .filter(|(pm, is_fresh)| best[&pm.cat] == (pm.sem, pm.fonte, *is_fresh))
        .map(|(pm, _)| pm)
        .collect();
    perims.sort_by(|a, b| (&a.cat, &a.zona).cmp(&(&b.cat, &b.zona)));
    // Stessa zona ripetuta (più placemark): li uniamo.
    let mut perimeters: Vec<Perimeter> = Vec::new();
    for pm in perims {
        match perimeters.last_mut() {
            Some(last) if last.cat == pm.cat && last.zona == pm.zona => last.rings.extend(pm.rings),
            _ => perimeters.push(pm),
        }
    }
    OmiData { values, zones, perimeters }
}

pub(crate) fn write_csv<T: Serialize>(path: &Path, rows: &[T]) -> Result<()> {
    let mut w = csv::Writer::from_writer(Vec::new());
    for r in rows {
        w.serialize(r)?;
    }
    write_atomic(path, &w.into_inner()?)
}

/// Righe di un CSV normalizzato (nessuna se il file non c'è ancora).
pub(crate) fn read_csv<T: DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(csv::Reader::from_path(path)?.deserialize().collect::<Result<_, _>>()?)
}

pub fn load_normalized(p: &Project) -> Result<OmiData> {
    let pp = p.normalized("omi_perimeters.json");
    Ok(OmiData {
        values: read_csv(&p.normalized("omi_values.csv"))?,
        zones: read_csv(&p.normalized("omi_zones.csv"))?,
        perimeters: if pp.exists() { serde_json::from_str(&fs::read_to_string(&pp)?)? } else { Vec::new() },
    })
}

pub fn latest_ingested(p: &Project) -> Result<Option<u16>> {
    Ok(read_csv::<ValueRow>(&p.normalized("omi_values.csv"))?.iter().map(|v| v.sem).max())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Province;

    const VALORI_2018: &str = "Quotazioni Immobiliari : Valori di Mercato - Semestre 2018/2 - elaborazione del 27-APR-19\r\n\
Area_territoriale;Regione;Prov;Comune_ISTAT;Comune_cat;Sez;Comune_amm;Comune_descrizione;Fascia;Zona;LinkZona;Cod_Tip;Descr_Tipologia;Stato;Stato_prev;Compr_min;Compr_max;Sup_NL_compr;Loc_min;Loc_max;Sup_NL_loc;\r\n\
NORD-EST;FRIULI-VENEZIA GIULIA;PN;6093037;F5BL; ;H657;SACILE;B;B1;PN00000491;20;Abitazioni civili;NORMALE;P;800;1000;L;2,9;4,3;L;\r\n\
NORD-EST;FRIULI-VENEZIA GIULIA;PN;6093037;F5BL; ;H657;SACILE;B;B1;PN00000491;13;Box;NORMALE;P;400;500;L;1,7;2,3;L;\r\n\
NORD-EST;FRIULI-VENEZIA GIULIA;PN;6093037;F5BL; ;H657;SACILE;D;D1;PN00000485;8;Capannoni industriali;NORMALE;P;180;230;L;,7;1;L;\r\n\
NORD-EST;FRIULI-VENEZIA GIULIA;UD;6030001;X;;A1;ALTRO;B;B1;UD1;20;Abitazioni civili;NORMALE;P;900;1100;L;3;4;L;\r\n";

    const ZONE_2018: &str = "Quotazioni Immobiliari : Informazioni di Zona OMI - Semestre 2018/2 - elaborazione del 27-APR-19\n\
Area_territoriale;Regione;Prov;Comune_ISTAT;Comune_cat;Sez;Comune_amm;Comune_descrizione;Fascia;Zona_Descr;Zona;LinkZona;Cod_tip_prev;Descr_tip_prev;Stato_prev;Microzona;\n\
NORD-EST;FRIULI-VENEZIA GIULIA;PN;6093037;F5BL; ;H657;SACILE;D;'BORGATE CONURBATE CORNADELLA, RONCHE';D1;PN00000485;20;Abitazioni civili;N;2;\n";

    const COMPLESSO_2010: &str = "AREA TERR|PROV|CODISTAT|COD NAZ|COMUNE|DESC_COMUNE|FASCIA|ZONA|DESCRIZIONE_ZONA|MICROZONA|COD_TIP_PREV|STATO_PREVALENTE|TIPOLOGIA|STATO|VALMIN|VALMAX|SUP_NL_MER|LOCMIN|LOCMAX|SUP_NL_LOCAZ\n\
NORD-EST|PN|093037|H657|H657|SACILE|B|B1|ZONA CENTRALE|1|20|N|20|NORMALE|900|1150|L|3,5|4,6|L\n";

    /// Legge i file (nome, contenuto) come fonte di priorità 3, nell'area PN con il solo comune H657.
    fn read(files: &[(&str, &str)]) -> (OmiData, Vec<String>) {
        let area = Area { region_istat: 6, provinces: vec![Province { sigla: "PN".into(), istat: 93 }] };
        let cats = HashSet::from(["H657".to_string()]);
        let mut ctx = Ctx { area: &area, cats: &cats, fonte: 3, warnings: Vec::new(), gml: 0 };
        let mut d = OmiData::default();
        for (name, text) in files {
            process(name, text.as_bytes(), &mut ctx, &mut d, 0);
        }
        (d, ctx.warnings)
    }

    #[test]
    fn semester_names() {
        assert_eq!(semester_from_name("QI_294577_1_20182_VALORI.csv"), Some(20182));
        assert_eq!(semester_from_name("2016-1.zip"), Some(20161));
        assert_eq!(semester_from_name("UD_2010_2_complesso.txt"), Some(20102));
        assert_eq!(semester_from_name("QI_294577_VALORI.csv"), None);
    }

    #[test]
    fn parses_post2016_values_homes_and_garages_of_the_province() {
        let (d, _) = read(&[("QI_294577_1_20182_VALORI.csv", VALORI_2018)]);
        let tips: Vec<u8> = d.values.iter().map(|v| v.cod_tip).collect();
        assert_eq!(tips, vec![20, 13], "abitazioni e box di PN, niente capannoni");
        let v = &d.values[0];
        assert_eq!((v.sem, v.pro_com, v.cat.as_str(), v.zona.as_str()), (20182, 93037, "H657", "B1"));
        assert_eq!((v.compr_min, v.compr_max, v.loc_min, v.loc_max), (800.0, 1000.0, 2.9, 4.3));
        assert!(v.prevalente);
    }

    #[test]
    fn parses_post2016_zones() {
        let (d, _) = read(&[("x/QI_294577_1_20182_ZONE.csv", ZONE_2018)]);
        assert_eq!(d.zones.len(), 1);
        assert_eq!(d.zones[0].descrizione, "BORGATE CONURBATE CORNADELLA, RONCHE");
        assert_eq!(d.zones[0].fascia, "D");
    }

    #[test]
    fn parses_pre2016_pipe_format() {
        let (d, _) = read(&[("PN_2010-2_COMPLESSO.txt", COMPLESSO_2010)]);
        assert_eq!(d.values.len(), 1);
        assert_eq!(d.zones.len(), 1);
        let v = &d.values[0];
        assert_eq!((v.sem, v.pro_com, v.cat.as_str()), (20102, 93037, "H657"));
        assert_eq!((v.compr_min, v.compr_max, v.loc_max), (900.0, 1150.0, 4.6));
        assert_eq!(v.tipologia, "Abitazioni civili");
    }

    #[test]
    fn parses_kml_placemarks() {
        let kml = r#"<?xml version="1.0"?><kml><Document>
<name>SACILE (PN) Anno/Semestre 2018/2 generato il 04/03/2019</name>
<Placemark><name>SACILE - Zona OMI R1</name>
<ExtendedData><Data name="CODCOM"><value>H657</value></Data><Data name="CODZONA"><value>R1</value></Data></ExtendedData>
<MultiGeometry><Polygon><outerBoundaryIs><LinearRing><coordinates>
12.50,45.95,0 12.51,45.95,0 12.51,45.96,0 12.50,45.95,0
</coordinates></LinearRing></outerBoundaryIs><innerBoundaryIs><LinearRing><coordinates>12.505,45.952,0 12.506,45.952,0 12.506,45.953,0</coordinates></LinearRing></innerBoundaryIs></Polygon></MultiGeometry>
</Placemark></Document></kml>"#;
        let (d, w) = read(&[("Comune di SACILE 2018-2.kml", kml)]);
        assert!(w.is_empty(), "{w:?}");
        let p = d.perimeters;
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].sem, p[0].cat.as_str(), p[0].zona.as_str()), (20182, "H657", "R1"));
        assert_eq!(p[0].rings.len(), 2);
        assert_eq!(p[0].rings[0][1], [12.51, 45.95]);
    }

    #[test]
    fn dedupe_prefers_higher_priority_and_latest_perimeters() {
        let mk = |fonte, cmin| ValueRow {
            sem: 20182,
            pro_com: 93037,
            cat: "H657".into(),
            zona: "B1".into(),
            cod_tip: 20,
            tipologia: "Abitazioni civili".into(),
            stato: "NORMALE".into(),
            prevalente: true,
            compr_min: cmin,
            compr_max: 1.0,
            loc_min: 0.0,
            loc_max: 0.0,
            fonte,
        };
        let pm = |sem, fonte| Perimeter { sem, cat: "H657".into(), zona: "B1".into(), rings: vec![vec![[0.0, 0.0]; 3]], fonte };
        let d = dedupe(
            OmiData::default(),
            OmiData {
                values: vec![mk(3, 900.0), mk(1, 800.0)],
                zones: vec![],
                perimeters: vec![pm(20182, 1), pm(20261, 2), pm(20261, 3)],
            },
        );
        assert_eq!(d.values.len(), 1);
        assert_eq!(d.values[0].compr_min, 900.0);
        assert_eq!(d.perimeters.len(), 1);
        assert_eq!((d.perimeters[0].sem, d.perimeters[0].fonte), (20261, 3));

        // Import precedente: si tengono i semestri che i file attuali non hanno, il perimetro più
        // recente anche se viene da lì, e a parità di fonte vince il dato appena letto.
        let mut old = mk(3, 700.0);
        old.sem = 20191;
        let d = dedupe(
            OmiData { values: vec![old, mk(1, 800.0)], zones: vec![], perimeters: vec![pm(20261, 3)] },
            OmiData { values: vec![mk(1, 810.0)], zones: vec![], perimeters: vec![pm(20182, 1)] },
        );
        let got: Vec<(u16, f32)> = d.values.iter().map(|v| (v.sem, v.compr_min)).collect();
        assert_eq!(got, vec![(20182, 810.0), (20191, 700.0)]);
        assert_eq!(d.perimeters.len(), 1);
        assert_eq!(d.perimeters[0].sem, 20261);

        let d = dedupe(
            OmiData { perimeters: vec![pm(20261, 3)], ..Default::default() },
            OmiData { perimeters: vec![pm(20261, 3)], ..Default::default() },
        );
        assert_eq!(d.perimeters.len(), 1);
        assert_eq!(d.perimeters[0].rings.len(), 1, "nessun anello doppio");
    }

    #[test]
    fn kml_outside_the_area_is_dropped() {
        let kml = |cat: &str| {
            format!(
                r#"<kml><Document><name>X (PD) Anno/Semestre 2026/1</name><Placemark><name>X - Zona OMI B1</name>
<ExtendedData><Data name="CODCOM"><value>{cat}</value></Data><Data name="CODZONA"><value>B1</value></Data></ExtendedData>
<Polygon><outerBoundaryIs><LinearRing><coordinates>13,46 13.1,46 13.1,46.1 13,46</coordinates></LinearRing></outerBoundaryIs></Polygon>
</Placemark></Document></kml>"#
            )
        };
        let (d, _) = read(&[("H657.kml", &kml("H657")), ("G963.kml", &kml("G963"))]);
        assert_eq!(d.perimeters.len(), 1);
        assert_eq!((d.perimeters[0].cat.as_str(), d.perimeters[0].sem), ("H657", 20261));
    }
}
