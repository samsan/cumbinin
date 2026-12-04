//! Dataset serializzato (postcard) prodotto da `cumbinin-data build` e letto dall'app.
//!
//! Scelta chiave: le celle non contengono un prezzo "cotto" ma i pesi delle zone
//! OMI che le coprono. Il prezzo per (tipologia, semestre) si ricava al volo
//! dalle serie storiche delle zone: lo slider temporale non costa spazio.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::hex::Hex;

/// Incrementare quando cambia il formato binario.
pub const FORMAT_VERSION: u32 = 7;

/// Raggi (m) dei livelli di dettaglio, dal più grossolano al più fine.
pub const LEVEL_SIZES: [f64; 4] = [4000.0, 1500.0, 500.0, 200.0];

/// Classi di epoca di costruzione (Censimento 2011, variabili E8–E16), etichette brevi.
pub const AGE_SHORT: [&str; 9] = [
    "<1919", "1919–45", "1946–60", "1961–70", "1971–80", "1981–90", "1991–00", "2001–05", ">2005",
];

/// Soglia sotto cui una cella è considerata disabitata (edifici residenziali equivalenti).
pub const INHABITED_MIN_BUILDINGS: f32 = 0.5;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Dataset {
    pub format: u32,
    pub built_at: String,
    /// Origine comune delle griglie (sistema di lavoro, TM 13°E).
    pub origin: [f64; 2],
    /// Riquadro dell'area coperta dai dati (senza la nebbia attorno): [minx, miny, maxx, maxy].
    pub bbox: [f64; 4],
    /// Semestri disponibili, codificati come anno*10+semestre (20261 = 2026/1), crescenti.
    pub semesters: Vec<u16>,
    pub tipologie: Vec<Tipologia>,
    pub comuni: Vec<Comune>,
    pub zones: Vec<OmiZone>,
    pub places: Vec<Place>,
    pub levels: Vec<Level>,
    pub sources: Vec<SourceInfo>,
    /// Rapporto edifici residenziali 2021 / 2011, per normalizzare la crescita.
    pub growth_ref: f32,
    /// Ultimo semestre OMI pubblicato dall'Agenzia secondo l'ultimo `check` (0 = sconosciuto).
    pub omi_published: u16,
    /// Anni dei volumi di compravendita (NTN), crescenti: indici di `Comune::ntn`.
    pub ntn_years: Vec<u16>,
    /// Terre attorno all'area (Stati, altre regioni, mare): indici di `FogCell::neighbour`.
    pub neighbours: Vec<Neighbour>,
}

/// Terra attorno all'area, nella fascia di nebbia: ne vengono i confini e il nome sulla mappa.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Neighbour {
    /// Codice stabile: ISO 3166-1 alpha-3 per gli Stati ("AUT"), "IT" e il codice ISTAT per le
    /// regioni italiane ("IT05"), "SEA" per il mare.
    pub code: String,
    /// Nome italiano dalla fonte; l'app traduce i codici che conosce.
    pub name: String,
    pub realm: Realm,
    /// Dove scrivere il nome, dal posto principale agli altri lungo la fascia.
    pub labels: Vec<LabelAnchor>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Realm {
    Nation,
    Region,
    Sea,
}

/// Posto per il nome di una terra: punto (sistema di lavoro) e direzione unitaria che si
/// allontana dall'area, per spostare il nome finché non copre l'area.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct LabelAnchor {
    pub x: f64,
    pub y: f64,
    pub dx: f32,
    pub dy: f32,
}

/// `FogCell::neighbour` di una cella di nebbia di nessuno (fuori dalle fonti).
pub const NO_NEIGHBOUR: u8 = u8::MAX;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Tipologia {
    pub code: u8,
    pub name: String,
}

impl Tipologia {
    /// Pertinenze della casa (box, posti auto coperti e scoperti), non abitazioni.
    pub fn is_parking(&self) -> bool {
        matches!(self.code, 13..=15)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Comune {
    pub istat: u32,
    /// Nome ufficiale (italiano, ISTAT).
    pub name: String,
    /// Nome in friulano (OpenStreetMap `name:fur`), se esiste.
    pub name_fur: Option<String>,
    /// Posizione del "banner" (capoluogo), sistema di lavoro.
    pub label: [f64; 2],
    pub pop21: u32,
    /// Abitazioni 2021 (censimento): denominatore delle compravendite.
    pub abi21: u32,
    /// Compravendite di abitazioni (NTN) per anno di `Dataset::ntn_years`. `None` dove l'OMI
    /// non le conta: i comuni del catasto tavolare (TS, GO, parte di UD).
    pub ntn: Vec<Option<f32>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct OmiZone {
    /// Indice in `Dataset::comuni`.
    pub comune: u16,
    pub code: String,
    pub fascia: String,
    pub descr: String,
    /// Quotazioni: `quotes[tipologia][semestre]`.
    pub quotes: Vec<Vec<Option<Quote>>>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Quote {
    /// Compravendita €/m² min e max.
    pub cmin: f32,
    pub cmax: f32,
    /// Locazione €/m² al mese min e max (0 se assente).
    pub lmin: f32,
    pub lmax: f32,
    /// Stato conservativo: 0 normale, 1 ottimo, 2 scadente.
    pub stato: u8,
}

impl Quote {
    pub fn mid(&self) -> f32 {
        (self.cmin + self.cmax) / 2.0
    }

    /// Valori (min, max) del mercato: compravendita €/m², locazione €/m² al mese.
    pub fn band(&self, market: Market) -> Option<(f32, f32)> {
        match market {
            Market::Sale => Some((self.cmin, self.cmax)),
            Market::Rent => (self.lmax > 0.0).then_some((self.lmin, self.lmax)),
        }
    }
}

/// Le due sezioni dell'app: comprare o affittare casa.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Market {
    #[default]
    Sale,
    Rent,
}

impl Market {
    pub const ALL: [Market; 2] = [Market::Sale, Market::Rent];

    /// Nome nei link (`#mercato=rent`) e negli attributi `data-market`.
    pub fn code(self) -> &'static str {
        ["sale", "rent"][self as usize]
    }

    pub fn from_code(s: &str) -> Option<Market> {
        Market::ALL.into_iter().find(|m| m.code() == s)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Place {
    pub name: String,
    /// Nome in friulano (OpenStreetMap `name:fur`), se esiste.
    pub name_fur: Option<String>,
    /// 0 città, 1 paese, 2 quartiere, 3 frazione, 4 borgo/rione.
    pub kind: u8,
    pub x: f64,
    pub y: f64,
    pub comune: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(from = "LevelWire", into = "LevelWire")]
pub struct Level {
    pub size: f64,
    /// Celle dell'area, ordinate per (r, q).
    pub cells: Vec<Cell>,
    /// "Nebbia di guerra" attorno all'area (terre vicine e mare): solo terreno, ordinate per (r, q).
    pub fog: Vec<FogCell>,
}

/// Sul file le coordinate (q, r) di ogni cella sono la differenza da quelle della precedente:
/// ordinate per riga, sono quasi tutte (1, 0) e si comprimono a poco o nulla (−300 kB).
#[derive(Serialize, Deserialize)]
struct LevelWire {
    size: f64,
    cells: Vec<Cell>,
    fog: Vec<FogCell>,
}

/// Coordinate assolute → differenze dalla cella precedente (`encode`), o il contrario.
fn delta_qr<'a>(cells: impl Iterator<Item = (&'a mut i32, &'a mut i32)>, encode: bool) {
    let mut prev = (0, 0);
    for (q, r) in cells {
        if encode {
            let abs = (*q, *r);
            (*q, *r) = (abs.0 - prev.0, abs.1 - prev.1);
            prev = abs;
        } else {
            (*q, *r) = (*q + prev.0, *r + prev.1);
            prev = (*q, *r);
        }
    }
}

impl From<Level> for LevelWire {
    fn from(mut l: Level) -> Self {
        delta_qr(l.cells.iter_mut().map(|c| (&mut c.q, &mut c.r)), true);
        delta_qr(l.fog.iter_mut().map(|c| (&mut c.q, &mut c.r)), true);
        LevelWire { size: l.size, cells: l.cells, fog: l.fog }
    }
}

impl From<LevelWire> for Level {
    fn from(mut l: LevelWire) -> Self {
        delta_qr(l.cells.iter_mut().map(|c| (&mut c.q, &mut c.r)), false);
        delta_qr(l.fog.iter_mut().map(|c| (&mut c.q, &mut c.r)), false);
        Level { size: l.size, cells: l.cells, fog: l.fog }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct FogCell {
    pub q: i32,
    pub r: i32,
    pub ground: Ground,
    /// Distanza dall'area: 0 vicino, 2 lontano (la nebbia si infittisce).
    pub fade: u8,
    /// Terra della cella: indice in `Dataset::neighbours`, o [`NO_NEIGHBOUR`].
    pub neighbour: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Cell {
    pub q: i32,
    pub r: i32,
    /// Comune prevalente (per area), indice in `Dataset::comuni`.
    pub comune: u16,
    /// Frazione della cella che ricade nella provincia (0..1).
    #[serde(with = "unit_u8")]
    pub land: f32,
    /// Località più vicina al baricentro abitato, indice in `Dataset::places`.
    pub place: Option<u32>,
    /// Zone OMI (indice, peso) — pesate per edifici residenziali, max 3, somma 1.
    #[serde(with = "zone_weights")]
    pub zones: Vec<(u16, f32)>,
    pub stats: Option<CellStats>,
    pub ground: Ground,
}

impl Cell {
    pub fn hex(&self) -> Hex {
        Hex::new(self.q, self.r)
    }

    pub fn inhabited(&self) -> bool {
        self.stats
            .as_ref()
            .map(|s| s.edi21.max(s.edi11) >= INHABITED_MIN_BUILDINGS)
            .unwrap_or(false)
    }

    pub fn dominant_zone(&self) -> Option<u16> {
        self.zones.first().map(|z| z.0)
    }

    /// Prezzo (min, medio, max) di compravendita per tipologia e semestre.
    pub fn price(&self, ds: &Dataset, tip: usize, sem: usize) -> Option<PriceView> {
        self.value(ds, Market::Sale, tip, sem)
    }

    /// Valore (min, medio, max) del mercato per tipologia e semestre,
    /// media pesata delle zone che hanno una quotazione per quel mercato.
    pub fn value(&self, ds: &Dataset, market: Market, tip: usize, sem: usize) -> Option<PriceView> {
        let mut w = 0.0f32;
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        let mut stato = None;
        for &(z, wz) in &self.zones {
            let Some(q) = ds.quote(z, tip, sem) else { continue };
            let Some((a, b)) = q.band(market) else { continue };
            // Le zone sono in ordine di peso: lo stato è quello della zona prevalente.
            stato.get_or_insert(q.stato);
            w += wz;
            lo += wz * a;
            hi += wz * b;
        }
        if w <= 0.0 {
            return None;
        }
        Some(PriceView {
            min: lo / w,
            mid: (lo + hi) / 2.0 / w,
            max: hi / w,
            coverage: w,
            stato: stato.unwrap_or(0),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PriceView {
    pub min: f32,
    pub mid: f32,
    pub max: f32,
    /// Quota del peso della cella coperta da zone con quotazione.
    pub coverage: f32,
    /// Stato conservativo della quotazione della zona prevalente (0 normale, 1 ottimo, 2 scadente).
    pub stato: u8,
}

/// Conteggi ripartiti sugli esagoni (frazionari). Sul file viaggiano in centesimi
/// interi: con la codifica varint di postcard il dataset si dimezza.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(from = "StatsWire", into = "StatsWire")]
pub struct CellStats {
    pub pop21: f32,
    pub abi21: f32,
    /// Edifici residenziali 2021.
    pub edi21: f32,
    /// Edifici residenziali 2011 (E3).
    pub edi11: f32,
    /// Edifici residenziali per epoca di costruzione (E8–E16).
    pub age: [f32; 9],
    /// Edifici residenziali per stato di conservazione (E28–E31: ottimo, buono, mediocre, pessimo).
    pub cons: [f32; 4],
}

impl CellStats {
    pub fn age_total(&self) -> f32 {
        self.age.iter().sum()
    }

    /// Classe d'epoca mediana (indice in [`AGE_SHORT`]).
    pub fn median_age_class(&self) -> Option<usize> {
        median_class(&self.age)
    }

    /// Quota di edifici costruiti dopo il 2000 (E15+E16).
    pub fn share_recent(&self) -> Option<f32> {
        let t = self.age_total();
        (t >= INHABITED_MIN_BUILDINGS).then(|| (self.age[7] + self.age[8]) / t)
    }

    /// Quota di edifici costruiti prima del 1971.
    pub fn share_pre1971(&self) -> Option<f32> {
        let t = self.age_total();
        (t >= INHABITED_MIN_BUILDINGS).then(|| self.age[..4].iter().sum::<f32>() / t)
    }

    /// Crescita 2011→2021 relativa alla media provinciale (1 = come la media).
    /// Stima: le definizioni dei due censimenti differiscono.
    pub fn growth_index(&self, growth_ref: f32) -> Option<f32> {
        (self.edi11 >= 5.0 && growth_ref > 0.0).then(|| (self.edi21 / self.edi11) / growth_ref)
    }
}

#[derive(Serialize, Deserialize)]
struct StatsWire {
    pop21: u32,
    abi21: u32,
    edi21: u32,
    edi11: u32,
    age: [u32; 9],
    cons: [u32; 4],
}

fn centi(v: f32) -> u32 {
    (v.max(0.0) * 100.0).round() as u32
}

impl From<CellStats> for StatsWire {
    fn from(s: CellStats) -> Self {
        StatsWire {
            pop21: centi(s.pop21),
            abi21: centi(s.abi21),
            edi21: centi(s.edi21),
            edi11: centi(s.edi11),
            age: s.age.map(centi),
            cons: s.cons.map(centi),
        }
    }
}

impl From<StatsWire> for CellStats {
    fn from(w: StatsWire) -> Self {
        let f = |v: u32| v as f32 / 100.0;
        CellStats { pop21: f(w.pop21), abi21: f(w.abi21), edi21: f(w.edi21), edi11: f(w.edi11), age: w.age.map(f), cons: w.cons.map(f) }
    }
}

/// Frazione 0..1 salvata come u8.
mod unit_u8 {
    use super::*;
    pub fn serialize<S: Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8((v.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
        Ok(u8::deserialize(d)? as f32 / 255.0)
    }
}

/// Pesi delle zone salvati come u8.
mod zone_weights {
    use super::*;
    pub fn serialize<S: Serializer>(v: &[(u16, f32)], s: S) -> Result<S::Ok, S::Error> {
        let q: Vec<(u16, u8)> = v.iter().map(|&(z, w)| (z, (w.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        q.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u16, f32)>, D::Error> {
        let q = Vec::<(u16, u8)>::deserialize(d)?;
        Ok(q.into_iter().map(|(z, w)| (z, w as f32 / 255.0)).collect())
    }
}

/// Terreno medio della cella (Copernicus DEM GLO-90, ESA WorldCover 2021).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    /// Quota media, m s.l.m.
    pub elev: i16,
    /// Pendenza media, gradi.
    pub slope: u8,
    /// Illuminazione del versante rispetto al piano, in % (sole da nord-ovest).
    pub light: i8,
    /// Quota della cella coperta d'acqua, in %.
    pub water: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relief {
    Plain,
    Hills,
    Mountains,
    Peaks,
    Water,
}

impl Ground {
    pub fn relief(&self) -> Relief {
        if self.water >= 50 {
            Relief::Water
        } else if self.elev >= 1800 {
            Relief::Peaks
        } else if self.elev >= 500 && self.slope >= 10 {
            Relief::Mountains
        } else if self.slope >= 4 || self.elev >= 250 {
            Relief::Hills
        } else {
            Relief::Plain
        }
    }
}

pub fn median_class(dist: &[f32]) -> Option<usize> {
    let t: f32 = dist.iter().sum();
    if t < INHABITED_MIN_BUILDINGS {
        return None;
    }
    let mut acc = 0.0;
    for (i, v) in dist.iter().enumerate() {
        acc += v;
        if acc >= t / 2.0 {
            return Some(i);
        }
    }
    Some(dist.len() - 1)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub license: String,
    pub attribution: String,
    pub version: String,
    pub url: String,
}

impl Dataset {
    pub fn quote(&self, zone: u16, tip: usize, sem: usize) -> Option<Quote> {
        self.zones
            .get(zone as usize)?
            .quotes
            .get(tip)?
            .get(sem)
            .copied()
            .flatten()
    }

    /// Ultimo semestre in cui la zona ha una quotazione del mercato per la tipologia.
    pub fn last_quoted_semester(&self, zone: u16, market: Market, tip: usize) -> Option<usize> {
        let z = self.zones.get(zone as usize)?;
        let series = z.quotes.get(tip)?;
        series.iter().rposition(|q| q.is_some_and(|q| q.band(market).is_some()))
    }

    /// postcard compresso zlib: il file pesa meno della metà e non dipende
    /// dalla compressione (spesso assente per i binari) del server web.
    pub fn to_bytes(&self) -> Result<Vec<u8>, postcard::Error> {
        Ok(miniz_oxide::deflate::compress_to_vec_zlib(&postcard::to_allocvec(self)?, 9))
    }

    pub fn from_bytes(b: &[u8]) -> Result<Dataset, String> {
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(b).map_err(|e| format!("decompressione: {e:?}"))?;
        postcard::from_bytes(&raw).map_err(|e| e.to_string())
    }
}

pub fn format_semester(s: u16) -> String {
    format!("{}/{}", s / 10, s % 10)
}

/// "ZONA PERIFERICA - FRAZIONI" → "Zona Periferica - Frazioni" (nomi e descrizioni OMI in maiuscolo).
pub fn titlecase(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut up = true;
    for c in s.to_lowercase().chars() {
        if up && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
        if matches!(c, ' ' | '-' | '\'' | '(') {
            up = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds_with_zone(quotes: Vec<Option<Quote>>) -> Dataset {
        Dataset {
            format: FORMAT_VERSION,
            semesters: vec![20251, 20252],
            tipologie: vec![Tipologia { code: 20, name: "Abitazioni civili".into() }],
            zones: vec![
                OmiZone {
                    comune: 0,
                    code: "B1".into(),
                    fascia: "B".into(),
                    descr: "CENTRO".into(),
                    quotes: vec![quotes],
                },
                OmiZone {
                    comune: 0,
                    code: "D1".into(),
                    fascia: "D".into(),
                    descr: "PERIFERIA".into(),
                    quotes: vec![vec![
                        None,
                        Some(Quote { cmin: 500.0, cmax: 700.0, lmin: 0.0, lmax: 0.0, stato: 0 }),
                    ]],
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn weighted_price_ignores_zones_without_quotes() {
        let q = Quote { cmin: 1000.0, cmax: 1200.0, lmin: 4.0, lmax: 6.0, stato: 0 };
        let ds = ds_with_zone(vec![Some(q), Some(q)]);
        let cell = Cell {
            q: 0,
            r: 0,
            comune: 0,
            land: 1.0,
            place: None,
            zones: vec![(0, 0.75), (1, 0.25)],
            stats: None,
            ground: Ground::default(),
        };
        // Semestre 0: solo B1 quotata → prezzo pieno di B1.
        let p0 = cell.price(&ds, 0, 0).unwrap();
        assert_eq!(p0.mid, 1100.0);
        assert!((p0.coverage - 0.75).abs() < 1e-6);
        // Semestre 1: 0.75*1100 + 0.25*600 = 975.
        let p1 = cell.price(&ds, 0, 1).unwrap();
        assert!((p1.mid - 975.0).abs() < 1e-3);
        // Affitto: D1 non ha canoni, resta solo B1 (4–6 €/m² al mese) sul 75% della cella.
        let r1 = cell.value(&ds, Market::Rent, 0, 1).unwrap();
        assert_eq!((r1.min, r1.mid, r1.max), (4.0, 5.0, 6.0));
        assert!((r1.coverage - 0.75).abs() < 1e-6);
        assert_eq!(ds.last_quoted_semester(1, Market::Sale, 0), Some(1));
        assert_eq!(ds.last_quoted_semester(1, Market::Rent, 0), None);
    }

    #[test]
    fn median_and_shares() {
        let s = CellStats {
            age: [10.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 5.0, 15.0],
            ..Default::default()
        };
        assert_eq!(s.median_age_class(), Some(3));
        assert!((s.share_recent().unwrap() - 0.5).abs() < 1e-6);
        assert!((s.share_pre1971().unwrap() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn quantized_fields_round_trip() {
        let stats = CellStats { pop21: 12.344, edi21: 0.004, age: [1.5; 9], ..Default::default() };
        let cell = Cell { q: -3, r: 7, comune: 1, land: 0.5, place: None, zones: vec![(4, 0.7), (9, 0.3)], stats: Some(stats), ground: Ground::default() };
        let back: Cell = postcard::from_bytes(&postcard::to_allocvec(&cell).unwrap()).unwrap();
        let s = back.stats.unwrap();
        assert!((s.pop21 - 12.34).abs() < 1e-4 && s.edi21 == 0.0 && s.age[3] == 1.5);
        assert!((back.land - 0.5).abs() < 0.003);
        assert!((back.zones[0].1 - 0.7).abs() < 0.003 && back.zones[1].0 == 9);
    }

    #[test]
    fn titlecase_names() {
        assert_eq!(titlecase("ZONA PERIFERICA - FRAZIONI"), "Zona Periferica - Frazioni");
        assert_eq!(titlecase("SAN GIORGIO DELL'ISTRIA"), "San Giorgio Dell'Istria");
    }

    #[test]
    fn relief_classes() {
        let g = |elev, slope, water| Ground { elev, slope, light: 0, water }.relief();
        assert_eq!(g(30, 1, 0), Relief::Plain);
        assert_eq!(g(180, 6, 0), Relief::Hills);
        assert_eq!(g(1100, 25, 0), Relief::Mountains);
        assert_eq!(g(2100, 30, 0), Relief::Peaks);
        assert_eq!(g(0, 0, 80), Relief::Water);
    }

    #[test]
    fn level_coordinates_round_trip_as_deltas() {
        let cell = |q, r| Cell { q, r, comune: 0, land: 1.0, place: None, zones: vec![], stats: None, ground: Ground::default() };
        let fog = |q, r| FogCell { q, r, ground: Ground::default(), fade: 0, neighbour: NO_NEIGHBOUR };
        let l = Level { size: 200.0, cells: vec![cell(-3, -2), cell(-2, -2), cell(5, -1)], fog: vec![fog(-7, 4), fog(9, 4)] };
        let back: Level = postcard::from_bytes(&postcard::to_allocvec(&l).unwrap()).unwrap();
        let qr = |l: &Level| (l.cells.iter().map(|c| (c.q, c.r)).collect::<Vec<_>>(), l.fog.iter().map(|c| (c.q, c.r)).collect::<Vec<_>>());
        assert_eq!(qr(&back), qr(&l));
    }

    #[test]
    fn postcard_round_trip() {
        let q = Quote { cmin: 1.0, cmax: 2.0, lmin: 0.0, lmax: 0.0, stato: 1 };
        let ds = ds_with_zone(vec![Some(q), None]);
        let b = ds.to_bytes().unwrap();
        let back = Dataset::from_bytes(&b).unwrap();
        assert_eq!(back.zones.len(), 2);
        assert_eq!(back.quote(0, 0, 0), Some(q));
        assert_eq!(back.quote(0, 0, 1), None);
    }
}
