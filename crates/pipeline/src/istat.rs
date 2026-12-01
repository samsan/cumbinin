//! Lettura delle basi territoriali e delle variabili censuarie ISTAT.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use cumbinin_core::proj::utm32_to_work;
use shapefile::dbase::{FieldValue, Record};
use shapefile::{Shape, ShapeReader};

use crate::geom::Poly;
use crate::project::Project;
use crate::text::{decode, norm_header};

pub struct Sez21 {
    pub poly: Poly,
    pub pro_com: u32,
    pub loc_id: u64,
    pub pop: f64,
    pub abi: f64,
    pub edi: f64,
}

pub struct Sez11 {
    pub poly: Poly,
    pub e3: f64,
    pub age: [f64; 9],
    pub cons: [f64; 4],
}

pub struct Loc {
    pub pro_com: u32,
    pub name: String,
    /// 1 centro abitato, 2 nucleo, 3 località produttiva, 4 case sparse.
    pub tipo: u8,
    pub capoluogo: bool,
}

pub struct ComuneInfo {
    pub pro_com: u32,
    pub name: String,
    pub cat: String,
}

/// Contenuto della prima voce dello ZIP il cui nome termina con `suffix`.
fn read_zip_entry(zip_path: &Path, suffix: &str) -> Result<Vec<u8>> {
    read_zip_entry_by(zip_path, suffix, |n| n.ends_with(suffix))
}

/// Contenuto della prima voce dello ZIP il cui percorso soddisfa `pick` (`what` per l'errore).
fn read_zip_entry_by(zip_path: &Path, what: &str, pick: impl Fn(&str) -> bool) -> Result<Vec<u8>> {
    let f = File::open(zip_path).with_context(|| format!("{} mancante: esegui prima `cumbinin-data fetch`", zip_path.display()))?;
    let mut zip = zip::ZipArchive::new(f)?;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i)?;
        if pick(e.name()) {
            let mut buf = Vec::new();
            e.read_to_end(&mut buf)?;
            return Ok(buf);
        }
    }
    bail!("{what} non trovato in {}", zip_path.display())
}

pub fn num(rec: &Record, field: &str) -> f64 {
    match rec.get(field) {
        Some(FieldValue::Numeric(Some(v))) => *v,
        Some(FieldValue::Float(Some(v))) => *v as f64,
        Some(FieldValue::Double(v)) => *v,
        Some(FieldValue::Integer(v)) => *v as f64,
        Some(FieldValue::Character(Some(s))) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Legge dallo ZIP lo shapefile `*_WGS84` delle sezioni (UTM 32N) e lo riproietta nel sistema di lavoro.
fn read_polygons(zip: &Path, mut keep: impl FnMut(&Record) -> bool) -> Result<Vec<(Poly, Record)>> {
    read_shapefile(zip, |n| n.ends_with("_WGS84"), utm32_to_work, |r, _| keep(r))
}

/// Poligoni di uno shapefile dentro uno ZIP: `stem` riconosce il percorso della voce senza
/// estensione (`.shp` e `.dbf`), `to_work` porta le coordinate del file nel sistema di lavoro.
/// `keep` vede attributi e riquadro nelle coordinate del file, prima della proiezione.
pub fn read_shapefile(
    zip: &Path,
    stem: impl Fn(&str) -> bool,
    to_work: impl Fn(f64, f64) -> (f64, f64),
    mut keep: impl FnMut(&Record, [f64; 4]) -> bool,
) -> Result<Vec<(Poly, Record)>> {
    let entry = |ext: &str| read_zip_entry_by(zip, ext, |n| n.strip_suffix(ext).is_some_and(&stem));
    let shp = ShapeReader::new(Cursor::new(entry(".shp")?))?;
    let dbf = shapefile::dbase::Reader::new(Cursor::new(entry(".dbf")?))?;
    let mut reader = shapefile::Reader::new(shp, dbf);
    let mut out = Vec::new();
    for item in reader.iter_shapes_and_records() {
        let (shape, rec) = item?;
        let p = match shape {
            Shape::Polygon(p) => p,
            Shape::NullShape => continue,
            other => bail!("geometria inattesa in {}: {}", zip.display(), other.shapetype()),
        };
        let b = p.bbox();
        if !keep(&rec, [b.min.x, b.min.y, b.max.x, b.max.y]) {
            continue;
        }
        let rings = p
            .rings()
            .iter()
            .map(|r| {
                r.points()
                    .iter()
                    .map(|pt| {
                        let (x, y) = to_work(pt.x, pt.y);
                        [x, y]
                    })
                    .collect()
            })
            .collect();
        if let Some(poly) = Poly::new(rings) {
            out.push((poly, rec));
        }
    }
    Ok(out)
}

/// Sezioni 2021 dell'area (con popolazione, abitazioni, edifici) e località.
pub fn load_sez21(p: &Project) -> Result<(Vec<Sez21>, BTreeMap<u64, Loc>)> {
    let area = &p.cfg.area;
    let zip = p.raw_file("istat_sezioni_2021", "R06_21.zip");
    let polys = read_polygons(&zip, |r| area.has_province(num(r, "COD_UTS") as u32))?;
    let sez: Vec<Sez21> = polys
        .into_iter()
        .map(|(poly, r)| Sez21 {
            poly,
            pro_com: num(&r, "PRO_COM") as u32,
            loc_id: num(&r, "LOC21_ID") as u64,
            pop: num(&r, "POP21"),
            abi: num(&r, "ABI21"),
            edi: num(&r, "EDI21"),
        })
        .collect();
    if sez.is_empty() {
        bail!("nessuna sezione 2021 per le province dell'area");
    }

    // Tabella delle località (UTF-16, tab).
    let loc_bytes = read_zip_entry(&zip, "LOC_R06_21.csv")?;
    let text = decode(&loc_bytes);
    let mut lines = text.lines();
    let header: Vec<String> = lines.next().unwrap_or("").split('\t').map(norm_header).collect();
    let ix = |k: &str| header.iter().position(|h| h == k);
    let (Some(i_pc), Some(i_id), Some(i_tipo), Some(i_nome), Some(i_cl)) =
        (ix("PROCOM"), ix("LOC21ID"), ix("TIPOLOC"), ix("NOME"), ix("CENTROCL"))
    else {
        bail!("intestazione LOC_R06_21.csv inattesa: {header:?}");
    };
    let mut locs = BTreeMap::new();
    for l in lines {
        let f: Vec<&str> = l.split('\t').collect();
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        let pro_com: u32 = get(i_pc).parse().unwrap_or(0);
        if !area.has_province(pro_com / 1000) {
            continue;
        }
        let id: u64 = get(i_id).parse().unwrap_or(0);
        locs.insert(
            id,
            Loc {
                pro_com,
                name: get(i_nome).to_string(),
                tipo: get(i_tipo).parse().unwrap_or(0),
                capoluogo: get(i_cl) == "1",
            },
        );
    }
    Ok((sez, locs))
}

/// Sezioni 2011 dell'area con edifici per epoca (E8–E16) e stato (E28–E31).
pub fn load_sez11(p: &Project) -> Result<Vec<Sez11>> {
    let area = &p.cfg.area;
    let reg = format!("R{:02}", area.region_istat);
    let zip = p.raw_file("istat_sezioni_2011", &format!("{reg}_11_WGS84.zip"));
    let polys = read_polygons(&zip, |r| area.has_province(num(r, "PRO_COM") as u32 / 1000))?;

    // Variabili censuarie.
    let var_zip = p.raw_file("istat_variabili_2011", "dati-cpa_2011.zip");
    let bytes = read_zip_entry(&var_zip, &format!("{reg}_indicatori_2011_sezioni.csv"))?;
    let text = decode(&bytes);
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = rdr.headers()?.iter().map(norm_header).collect();
    let ix = |k: &str| headers.iter().position(|h| h == k).ok_or_else(|| anyhow!("colonna {k} mancante"));
    let i_sez = ix("SEZ2011")?;
    let i_e3 = ix("E3")?;
    let i_age: Vec<usize> = (8..=16).map(|n| ix(&format!("E{n}"))).collect::<Result<_>>()?;
    let i_cons: Vec<usize> = (28..=31).map(|n| ix(&format!("E{n}"))).collect::<Result<_>>()?;
    let mut vars: HashMap<u64, (f64, [f64; 9], [f64; 4])> = HashMap::new();
    for rec in rdr.records() {
        let rec = rec?;
        let g = |i: usize| rec.get(i).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let sez: u64 = rec.get(i_sez).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let age = std::array::from_fn(|k| g(i_age[k]));
        let cons = std::array::from_fn(|k| g(i_cons[k]));
        vars.insert(sez, (g(i_e3), age, cons));
    }

    let mut missing = 0;
    let out: Vec<Sez11> = polys
        .into_iter()
        .map(|(poly, r)| {
            let sez = num(&r, "SEZ2011") as u64;
            let (e3, age, cons) = vars.get(&sez).copied().unwrap_or_else(|| {
                missing += 1;
                (0.0, [0.0; 9], [0.0; 4])
            });
            Sez11 { poly, e3, age, cons }
        })
        .collect();
    if missing > 0 {
        eprintln!("  {missing} sezioni 2011 assenti dal file indicatori (sezioni senza edifici né residenti)");
    }
    Ok(out)
}

/// Elenco comuni ISTAT (nome, codice catastale, sigla).
pub fn load_comuni(p: &Project) -> Result<Vec<ComuneInfo>> {
    let path = p.raw_file("istat_comuni", "Elenco-comuni-italiani.csv");
    let bytes = fs::read(&path).with_context(|| format!("{} mancante: esegui `fetch`", path.display()))?;
    let text = decode(&bytes);
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(b';')
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = rdr.headers()?.iter().map(|h| h.to_lowercase()).collect();
    let find = |pred: &dyn Fn(&str) -> bool| headers.iter().position(|h| pred(h));
    let i_num = find(&|h| h.contains("codice comune formato numerico"))
        .ok_or_else(|| anyhow!("colonna 'Codice Comune formato numerico' mancante"))?;
    let i_name = find(&|h| h.starts_with("denominazione in italiano"))
        .ok_or_else(|| anyhow!("colonna 'Denominazione in italiano' mancante"))?;
    let i_cat = find(&|h| h.contains("catastale")).ok_or_else(|| anyhow!("colonna catastale mancante"))?;
    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = rec?;
        let pro_com: u32 = rec.get(i_num).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if pro_com == 0 {
            continue;
        }
        out.push(ComuneInfo {
            pro_com,
            name: rec.get(i_name).unwrap_or("").trim().to_string(),
            cat: rec.get(i_cat).unwrap_or("").trim().to_ascii_uppercase(),
        });
    }
    Ok(out)
}
