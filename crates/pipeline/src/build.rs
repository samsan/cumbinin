//! `build`: dalle fonti normalizzate al dataset esagonale per l'app.
//!
//! Metodo ("ripartizione per campionamento"): copriamo l'area con una griglia
//! di punti ogni `step` metri. Ogni punto sa in quale sezione 2021, sezione 2011 e
//! zona OMI cade. Il valore di una sezione (es. edifici per epoca) è diviso in parti
//! uguali tra i suoi punti; ogni esagono somma i punti che contiene. I totali si
//! conservano esattamente (le sezioni senza punti vanno sul loro baricentro) e non
//! serve alcuna intersezione poligonale, fragile su geometrie reali.
//!
//! Il peso di una zona OMI in un esagono è proporzionale agli edifici residenziali
//! 2021 che vi ricadono: la zona "extraurbana" non prevale dove la gente abita.
//!
//! Attorno all'area c'è una fascia di "nebbia di guerra" (terre vicine e mare) con il
//! solo terreno, campionato su pochi punti per esagono, e la terra a cui appartiene ogni
//! esagono (Stato, regione o mare: vedi `lands`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;

use anyhow::{bail, Context, Result};
use cumbinin_core::hex::{hex_area, Hex, Layout};
use cumbinin_core::model::*;
use cumbinin_core::proj::wgs84_to_work;
use rayon::prelude::*;
use rstar::primitives::GeomWithData;
use rstar::RTree;
use serde::{Deserialize, Serialize};

use crate::geom::{Poly, PolyIndex};
use crate::istat::{self, Loc, Sez21};
use crate::lands::{self, Lands};
use crate::ntn;
use crate::omi::{self, RESIDENTIAL};
use crate::project::{now_rfc3339, write_atomic, Lock, Project};
use crate::terrain::{flat_shade, PointGround, Terrain};

/// Nome del dataset in `web/assets/`.
pub const DATASET_FILE: &str = "fvg.bin";

/// Peso d'area minimo per punto, per assegnare una zona OMI anche dove non ci sono edifici.
const AREA_EPS: f64 = 1e-4;
/// Larghezza della nebbia attorno all'area, in metri.
const FOG_M: f64 = 8000.0;

struct Sample {
    x: f64,
    y: f64,
    s21: Option<u32>,
    s11: Option<u32>,
    zone: Option<u16>,
    /// Punto della griglia (true) o baricentro di una sezione minuscola (false).
    area: bool,
}

#[derive(Default, Clone)]
struct Acc {
    land: f64,
    votes: Vec<(u16, f64)>,
    zones: Vec<(u16, f64)>,
    pop: f64,
    abi: f64,
    edi21: f64,
    edi11: f64,
    age: [f64; 9],
    cons: [f64; 4],
    /// Baricentro degli edifici residenziali.
    homes: Centroid,
    ground: GroundAcc,
}

/// Baricentro pesato.
#[derive(Default, Clone, Copy)]
struct Centroid {
    x: f64,
    y: f64,
    w: f64,
}

impl Centroid {
    fn add(&mut self, x: f64, y: f64, w: f64) {
        self.x += w * x;
        self.y += w * y;
        self.w += w;
    }

    fn get(&self) -> Option<(f64, f64)> {
        (self.w > 0.0).then(|| (self.x / self.w, self.y / self.w))
    }
}

/// Somme del terreno sui punti di una cella.
#[derive(Default, Clone)]
struct GroundAcc {
    n: f64,
    elev: f64,
    slope: f64,
    shade: f64,
    water: f64,
}

impl GroundAcc {
    fn add(&mut self, g: &PointGround) {
        self.n += 1.0;
        self.elev += g.elev as f64;
        self.slope += g.slope as f64;
        self.shade += g.shade as f64;
        self.water += g.water as u8 as f64;
    }

    /// Medie, con quota a 10 m e luce a passi del 10% (quanto usa la mappa): il file si comprime meglio.
    fn mean(&self) -> Ground {
        let n = self.n.max(1.0);
        Ground {
            elev: ((self.elev / n / 10.0).round() * 10.0).clamp(-100.0, 5000.0) as i16,
            slope: (self.slope / n).round().clamp(0.0, 90.0) as u8,
            light: ((self.shade / n / flat_shade() as f64 - 1.0) * 10.0).round().clamp(-10.0, 10.0) as i8 * 10,
            water: (self.water / n * 100.0).round() as u8,
        }
    }
}

/// Nebbia attorno alle celle `inside`, fino a circa [`FOG_M`]: anelli di esagoni con il solo
/// terreno e la terra di appartenenza, campionati su una griglia di punti interna a ogni esagono.
fn fog_cells(layout: &Layout, inside: &HashSet<Hex>, terrain: &Terrain, lands: Option<&Lands>) -> Vec<FogCell> {
    let rings = (FOG_M / (3f64.sqrt() * layout.size)).round().max(1.0) as u32;
    let mut dist: HashMap<Hex, u32> = HashMap::new();
    let mut frontier: Vec<Hex> = inside.iter().copied().collect();
    for d in 1..=rings {
        let mut next = Vec::new();
        for h in &frontier {
            for e in 0..6 {
                let n = h.edge_neighbor(e);
                if !inside.contains(&n) && !dist.contains_key(&n) {
                    dist.insert(n, d);
                    next.push(n);
                }
            }
        }
        frontier = next;
    }
    let mut hexes: Vec<(Hex, u32)> = dist.into_iter().collect();
    hexes.sort_by_key(|(h, _)| (h.r, h.q));

    let step = layout.size / 3.0;
    let (mut pts, mut owner) = (Vec::new(), Vec::new());
    for (i, (h, _)) in hexes.iter().enumerate() {
        let (cx, cy) = layout.center(*h);
        for a in -3..=3 {
            for b in -3..=3 {
                let (x, y) = (cx + a as f64 * step, cy + b as f64 * step);
                if layout.hex_at(x, y) == *h {
                    pts.push((x, y));
                    owner.push(i);
                }
            }
        }
    }
    let mut acc = vec![GroundAcc::default(); hexes.len()];
    for (g, &i) in terrain.sample(&pts).iter().zip(&owner) {
        acc[i].add(g);
    }
    let mut fog: Vec<FogCell> = hexes
        .iter()
        .zip(&acc)
        .map(|(&(h, d), a)| FogCell {
            q: h.q,
            r: h.r,
            ground: a.mean(),
            fade: ((d - 1) * 3 / rings).min(2) as u8,
            neighbour: NO_NEIGHBOUR,
        })
        .collect();
    if let Some(lands) = lands {
        // I punti di ogni esagono sono contigui in `pts`.
        let mut start = 0;
        for (i, f) in fog.iter_mut().enumerate() {
            let end = start + owner[start..].iter().take_while(|&&o| o == i).count();
            f.neighbour = lands.classify(pts[start..end].iter().copied(), f.ground.relief() == Relief::Water);
            start = end;
        }
        lands::settle(&mut fog);
    }
    fog
}

fn bump<K: PartialEq + Copy>(v: &mut Vec<(K, f64)>, k: K, w: f64) {
    if let Some(e) = v.iter_mut().find(|e| e.0 == k) {
        e.1 += w;
    } else {
        v.push((k, w));
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct BuildSummary {
    pub built_at: String,
    pub latest_semester: Option<u16>,
    pub semesters: Vec<u16>,
    pub cells_per_level: Vec<usize>,
    /// Totali di controllo: edifici residenziali 2021 da sezioni e ripartiti per livello.
    pub edi21_sections: f64,
    pub edi21_levels: Vec<f64>,
    pub edi11_sections: f64,
    pub edi11_levels: Vec<f64>,
    /// Prezzo medio €/m² (abitazioni civili, ultimo semestre) per zona "PROCOM:ZONA".
    pub zone_price: BTreeMap<String, f32>,
    /// Prezzo medio €/m² per comune (media delle zone pesata per edifici residenziali).
    pub comune_price: BTreeMap<String, f32>,
    pub comuni_without_quotes: Vec<String>,
    pub zones_without_geometry: Vec<String>,
    pub warnings: Vec<String>,
}

/// Costruisce il dataset e scrive dataset, manifest e riepilogo.
pub fn run(p: &Project, lock: &Lock, step: f64) -> Result<()> {
    let t0 = std::time::Instant::now();
    let mut warnings: Vec<String> = Vec::new();

    eprintln!("• Carico le fonti");
    let comuni_all = istat::load_comuni(p)?;
    let (sez21, locs) = istat::load_sez21(p)?;
    let sez11 = istat::load_sez11(p)?;
    let omi_data = omi::load_normalized(p)?;
    let ntn_rows = ntn::load_normalized(p)?;
    eprintln!(
        "  sezioni 2021: {}, sezioni 2011: {}, località: {}, quotazioni OMI: {}, perimetri OMI: {}",
        sez21.len(),
        sez11.len(),
        locs.len(),
        omi_data.values.len(),
        omi_data.perimeters.len()
    );

    // ---------------------------------------------------------------- comuni
    let procoms: BTreeSet<u32> = sez21.iter().map(|s| s.pro_com).collect();
    let info: HashMap<u32, &istat::ComuneInfo> = comuni_all.iter().map(|c| (c.pro_com, c)).collect();
    let cat_to_procom: HashMap<String, u32> = comuni_all.iter().map(|c| (c.cat.clone(), c.pro_com)).collect();
    let osm = load_osm(p);
    let fur_names = osm_comune_names_fur(osm.as_deref().unwrap_or_default());
    let mut comuni: Vec<Comune> = Vec::new();
    let mut comune_idx: HashMap<u32, u16> = HashMap::new();
    for &pc in &procoms {
        let name = match info.get(&pc) {
            Some(c) => c.name.clone(),
            None => {
                let from_omi = omi_data.zones.iter().find(|z| z.pro_com == pc).map(|z| titlecase(&z.comune));
                warnings.push(format!("comune {pc} assente dall'elenco ISTAT"));
                from_omi.unwrap_or_else(|| format!("Comune {pc}"))
            }
        };
        comune_idx.insert(pc, comuni.len() as u16);
        let name_fur = fur_names.get(&pc).filter(|f| **f != name).map(|f| f.to_string());
        comuni.push(Comune { istat: pc, name, name_fur, label: [0.0, 0.0], pop21: 0, abi21: 0, ntn: Vec::new() });
    }

    // ---------------------------------------------------------------- compravendite (NTN)
    let ntn_years: Vec<u16> = ntn_rows.iter().map(|r| r.year).collect::<BTreeSet<_>>().into_iter().collect();
    for c in &mut comuni {
        c.ntn = vec![None; ntn_years.len()];
    }
    for r in &ntn_rows {
        let (Some(pc), Ok(yi)) = (cat_to_procom.get(&r.cat), ntn_years.binary_search(&r.year)) else { continue };
        if let Some(&ci) = comune_idx.get(pc) {
            comuni[ci as usize].ntn[yi] = Some(r.ntn);
        }
    }

    // ---------------------------------------------------------------- zone OMI
    let mut semesters: Vec<u16> = omi_data.values.iter().map(|v| v.sem).collect();
    semesters.sort();
    semesters.dedup();
    let sem_idx: HashMap<u16, usize> = semesters.iter().enumerate().map(|(i, s)| (*s, i)).collect();
    let tip_codes: Vec<(u8, &str)> = RESIDENTIAL
        .iter()
        .copied()
        .filter(|(c, _)| omi_data.values.iter().any(|v| v.cod_tip == *c))
        .collect();
    let tip_idx: HashMap<u8, usize> = tip_codes.iter().enumerate().map(|(i, (c, _))| (*c, i)).collect();

    #[derive(Default)]
    struct ZB {
        fascia: String,
        descr: String,
        descr_sem: u16,
        rows: Vec<(usize, usize, Quote, u8)>, // (tip, sem, quote, rank)
        rings: Vec<Vec<[f64; 2]>>,
    }
    let mut zb: BTreeMap<(u32, String), ZB> = BTreeMap::new();
    for z in &omi_data.zones {
        if !comune_idx.contains_key(&z.pro_com) {
            continue;
        }
        let e = zb.entry((z.pro_com, z.zona.clone())).or_default();
        if z.sem >= e.descr_sem {
            e.descr_sem = z.sem;
            e.fascia = z.fascia.clone();
            e.descr = z.descrizione.clone();
        }
    }
    for v in &omi_data.values {
        if !comune_idx.contains_key(&v.pro_com) {
            continue;
        }
        let (Some(&ti), Some(&si)) = (tip_idx.get(&v.cod_tip), sem_idx.get(&v.sem)) else { continue };
        let stato = match v.stato.as_str() {
            "OTTIMO" => 1,
            "SCADENTE" => 2,
            _ => 0,
        };
        // Preferenza: stato NORMALE, poi lo stato prevalente, poi qualsiasi.
        let rank = if stato == 0 { 0 } else if v.prevalente { 1 } else { 2 };
        let q = Quote { cmin: v.compr_min, cmax: v.compr_max, lmin: v.loc_min, lmax: v.loc_max, stato };
        zb.entry((v.pro_com, v.zona.clone())).or_default().rows.push((ti, si, q, rank));
    }
    for pm in &omi_data.perimeters {
        let Some(&pc) = cat_to_procom.get(&pm.cat) else { continue };
        if !comune_idx.contains_key(&pc) {
            continue;
        }
        zb.entry((pc, pm.zona.clone())).or_default().rings.extend(pm.rings.iter().cloned());
    }

    let mut zones: Vec<OmiZone> = Vec::new();
    // Perimetri con la zona a cui appartengono.
    let mut zone_polys: Vec<(Poly, u16)> = Vec::new();
    let mut zones_without_geometry = Vec::new();
    for ((pc, code), z) in zb {
        let mut quotes = vec![vec![None; semesters.len()]; tip_codes.len()];
        let mut ranks = vec![vec![u8::MAX; semesters.len()]; tip_codes.len()];
        for (ti, si, q, rank) in z.rows {
            if rank < ranks[ti][si] {
                ranks[ti][si] = rank;
                quotes[ti][si] = Some(q);
            }
        }
        let zi = zones.len() as u16;
        let fascia = if z.fascia.is_empty() { code.chars().next().map(String::from).unwrap_or_default() } else { z.fascia };
        if z.rings.is_empty() {
            zones_without_geometry.push(format!("{pc}:{code}"));
        } else {
            let project = |&[lon, lat]: &[f64; 2]| {
                let (x, y) = wgs84_to_work(lon, lat);
                [x, y]
            };
            if let Some(poly) = Poly::new(z.rings.iter().map(|r| r.iter().map(project).collect()).collect()) {
                zone_polys.push((poly, zi));
            }
        }
        zones.push(OmiZone {
            comune: comune_idx[&pc],
            code,
            fascia,
            descr: z.descr,
            quotes,
        });
    }
    eprintln!("  zone OMI: {} ({} con perimetro)", zones.len(), zone_polys.len());

    // ---------------------------------------------------------------- campionamento
    let idx21 = PolyIndex::new(sez21.iter().map(|s| &s.poly));
    let idx11 = PolyIndex::new(sez11.iter().map(|s| &s.poly));
    let idxz = PolyIndex::new(zone_polys.iter().map(|(poly, _)| poly));
    let zone_at = |x: f64, y: f64| idxz.locate(x, y).map(|i| zone_polys[i].1);

    let mut bbox = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for s in &sez21 {
        bbox[0] = bbox[0].min(s.poly.bbox[0]);
        bbox[1] = bbox[1].min(s.poly.bbox[1]);
        bbox[2] = bbox[2].max(s.poly.bbox[2]);
        bbox[3] = bbox[3].max(s.poly.bbox[3]);
    }
    let nx = ((bbox[2] - bbox[0]) / step).ceil() as usize;
    let ny = ((bbox[3] - bbox[1]) / step).ceil() as usize;
    eprintln!("• Campiono {}×{} punti ogni {step} m…", nx, ny);
    let mut samples: Vec<Sample> = (0..ny)
        .into_par_iter()
        .flat_map_iter(|j| {
            let y = bbox[1] + (j as f64 + 0.5) * step;
            let mut row = Vec::new();
            for i in 0..nx {
                let x = bbox[0] + (i as f64 + 0.5) * step;
                let Some(s21) = idx21.locate(x, y) else { continue };
                row.push(Sample {
                    x,
                    y,
                    s21: Some(s21 as u32),
                    s11: idx11.locate(x, y).map(|v| v as u32),
                    zone: zone_at(x, y),
                    area: true,
                });
            }
            row
        })
        .collect();
    eprintln!("  {} punti nell'area ({:.0} km²)", samples.len(), samples.len() as f64 * step * step / 1e6);

    let mut n21 = vec![0u32; sez21.len()];
    let mut n11 = vec![0u32; sez11.len()];
    for s in &samples {
        n21[s.s21.unwrap() as usize] += 1;
        if let Some(i) = s.s11 {
            n11[i as usize] += 1;
        }
    }
    let n_grid = samples.len();
    for (i, s) in sez21.iter().enumerate().filter(|(i, _)| n21[*i] == 0) {
        let [x, y] = s.poly.centroid();
        samples.push(Sample { x, y, s21: Some(i as u32), s11: None, zone: zone_at(x, y), area: false });
    }
    let orphans21 = samples.len() - n_grid;
    for (i, s) in sez11.iter().enumerate().filter(|(i, _)| n11[*i] == 0) {
        let [x, y] = s.poly.centroid();
        samples.push(Sample { x, y, s21: None, s11: Some(i as u32), zone: None, area: false });
    }
    eprintln!(
        "  sezioni troppo piccole assegnate al baricentro: {orphans21} (2021), {} (2011)",
        samples.len() - n_grid - orphans21
    );

    // Il terreno serve anche per la nebbia: riquadro allargato.
    let m = 2.0 * FOG_M;
    let around = [bbox[0] - m, bbox[1] - m, bbox[2] + m, bbox[3] + m];
    let terrain = Terrain::load(p, around, &mut warnings);
    let lands = Lands::load(p, around, &mut warnings);
    let ground = terrain.sample(&samples.iter().map(|s| (s.x, s.y)).collect::<Vec<_>>());

    // Valori per punto: valore della sezione / numero di punti.
    let per21: Vec<[f64; 3]> = sez21
        .iter()
        .zip(&n21)
        .map(|(s, &n)| {
            let d = n.max(1) as f64;
            [s.pop / d, s.abi / d, s.edi / d]
        })
        .collect();
    let per11: Vec<(f64, [f64; 9], [f64; 4])> = sez11
        .iter()
        .zip(&n11)
        .map(|(s, &n)| {
            let d = n.max(1) as f64;
            (s.e3 / d, s.age.map(|v| v / d), s.cons.map(|v| v / d))
        })
        .collect();

    // ---------------------------------------------------------------- località
    if let Err(w) = &osm {
        warnings.push(w.clone());
    }
    let places = build_places(osm.as_deref().unwrap_or_default(), &samples, &sez21, &per21, &locs, &comune_idx, &idx21);
    let place_tree: RTree<GeomWithData<[f64; 2], usize>> =
        RTree::bulk_load(places.iter().enumerate().map(|(i, pl)| GeomWithData::new([pl.x, pl.y], i)).collect());

    // Etichette dei comuni: baricentro abitato del capoluogo.
    let mut lab: HashMap<u16, (Centroid, Centroid)> = HashMap::new();
    for s in &samples {
        let Some(i) = s.s21 else { continue };
        let sz = &sez21[i as usize];
        let w = per21[i as usize][2] + 1e-6;
        let (capo, all) = lab.entry(comune_idx[&sz.pro_com]).or_default();
        if locs.get(&sz.loc_id).is_some_and(|l| l.capoluogo) {
            capo.add(s.x, s.y, w);
        }
        all.add(s.x, s.y, w);
    }
    for (ci, (capo, all)) in lab {
        let (x, y) = capo.get().or(all.get()).unwrap_or_default();
        comuni[ci as usize].label = [x, y];
    }
    for sz in &sez21 {
        let c = &mut comuni[comune_idx[&sz.pro_com] as usize];
        c.pop21 += sz.pop as u32;
        c.abi21 += sz.abi as u32;
    }

    // ---------------------------------------------------------------- livelli
    let origin = [(bbox[0] / 1000.0).floor() * 1000.0, (bbox[1] / 1000.0).floor() * 1000.0];
    let mut levels = Vec::new();
    let mut edi21_levels = Vec::new();
    let mut edi11_levels = Vec::new();
    for &size in LEVEL_SIZES.iter() {
        let layout = Layout::new(size, origin);
        let mut acc: HashMap<Hex, Acc> = HashMap::new();
        for (s, g) in samples.iter().zip(&ground) {
            let h = layout.hex_at(s.x, s.y);
            let a = acc.entry(h).or_default();
            let mut edi_ps = 0.0;
            if let Some(i) = s.s21 {
                let [pop, abi, edi] = per21[i as usize];
                edi_ps = edi;
                a.pop += pop;
                a.abi += abi;
                a.edi21 += edi;
                bump(&mut a.votes, comune_idx[&sez21[i as usize].pro_com], if s.area { 1.0 } else { 1e-6 });
            }
            if let Some(i) = s.s11 {
                let (e3, age, cons) = &per11[i as usize];
                a.edi11 += e3;
                a.age.iter_mut().zip(age).for_each(|(a, v)| *a += v);
                a.cons.iter_mut().zip(cons).for_each(|(a, v)| *a += v);
            }
            if s.area {
                a.land += 1.0;
                a.ground.add(g);
            }
            if let Some(z) = s.zone {
                bump(&mut a.zones, z, edi_ps + if s.area { AREA_EPS } else { 0.0 });
            }
            a.homes.add(s.x, s.y, edi_ps);
        }

        let cell_area = hex_area(size);
        let fine = size <= 1500.0;
        let mut cells: Vec<Cell> = acc
            .into_iter()
            .filter(|(_, a)| !a.votes.is_empty())
            .map(|(h, mut a)| {
                a.votes.sort_by(|x, y| y.1.total_cmp(&x.1));
                a.zones.sort_by(|x, y| y.1.total_cmp(&x.1));
                a.zones.truncate(3);
                let zt: f64 = a.zones.iter().map(|z| z.1).sum();
                let zones = a
                    .zones
                    .iter()
                    .filter(|z| zt > 0.0 && z.1 / zt >= 0.02)
                    .map(|z| (z.0, (z.1 / zt) as f32))
                    .collect::<Vec<_>>();
                let zsum: f32 = zones.iter().map(|z| z.1).sum();
                let zones = zones.into_iter().map(|(z, w)| (z, w / zsum)).collect();
                let stats = (a.edi21 + a.edi11 > 0.01).then(|| CellStats {
                    pop21: a.pop as f32,
                    abi21: a.abi as f32,
                    edi21: a.edi21 as f32,
                    edi11: a.edi11 as f32,
                    age: a.age.map(|v| v as f32),
                    cons: a.cons.map(|v| v as f32),
                });
                let ground = a.ground.mean();
                // Località più vicina al baricentro abitato (solo livelli fini).
                let (cx, cy) = a.homes.get().unwrap_or_else(|| layout.center(h));
                let max_d = (size * 1.25).max(800.0);
                let place = place_tree
                    .nearest_neighbor(&[cx, cy])
                    .filter(|g| fine && ((g.geom()[0] - cx).powi(2) + (g.geom()[1] - cy).powi(2)).sqrt() <= max_d)
                    .map(|g| g.data as u32);
                Cell {
                    q: h.q,
                    r: h.r,
                    comune: a.votes[0].0,
                    land: ((a.land * step * step) / cell_area).min(1.0) as f32,
                    place,
                    zones,
                    stats,
                    ground,
                }
            })
            .collect();
        cells.sort_by_key(|c| (c.r, c.q));
        let inside: HashSet<Hex> = cells.iter().map(|c| c.hex()).collect();
        let fog = fog_cells(&layout, &inside, &terrain, lands.as_ref());
        let e21: f64 = cells.iter().filter_map(|c| c.stats.as_ref()).map(|s| s.edi21 as f64).sum();
        let e11: f64 = cells.iter().filter_map(|c| c.stats.as_ref()).map(|s| s.edi11 as f64).sum();
        let mut relief = [0usize; 5];
        for g in cells.iter().map(|c| c.ground).chain(fog.iter().map(|f| f.ground)) {
            relief[g.relief() as usize] += 1;
        }
        eprintln!(
            "  livello {:>4} m: {:>6} celle, {:>6} abitate, {:>6} di nebbia ({} di nessuno) · pianura {}, collina {}, montagna {}, alta montagna {}, acqua {}",
            size,
            cells.len(),
            cells.iter().filter(|c| c.inhabited()).count(),
            fog.len(),
            fog.iter().filter(|f| f.neighbour == NO_NEIGHBOUR).count(),
            relief[0],
            relief[1],
            relief[2],
            relief[3],
            relief[4]
        );
        edi21_levels.push(e21);
        edi11_levels.push(e11);
        levels.push(Level { size, cells, fog });
    }

    // Terre attorno all'area: i posti per i nomi vengono dal livello da 1,5 km (la fascia di
    // nebbia è di tre anelli, quello di mezzo tiene il nome lontano dai bordi).
    let neighbours = match (lands, levels.get(1)) {
        (Some(l), Some(mid)) => {
            let mut list = l.list;
            let anchors = lands::label_anchors(mid, &Layout::new(mid.size, origin), list.len());
            for (n, a) in list.iter_mut().zip(anchors) {
                n.labels = a;
            }
            let list = lands::prune(list, &mut levels);
            let names: Vec<String> = list.iter().map(|n| format!("{} ({} posti per il nome)", n.name, n.labels.len())).collect();
            eprintln!("  terre attorno all'area: {}", names.join(", "));
            list
        }
        _ => Vec::new(),
    };

    let edi21_sections: f64 = sez21.iter().map(|s| s.edi).sum();
    let edi11_sections: f64 = sez11.iter().map(|s| s.e3).sum();
    let growth_ref = if edi11_sections > 0.0 { (edi21_sections / edi11_sections) as f32 } else { 0.0 };

    // ---------------------------------------------------------------- metadati
    let tipologie = tip_codes.iter().map(|(c, n)| Tipologia { code: *c, name: n.to_string() }).collect();
    let sources = source_infos(p, lock, &omi_data, &ntn_years);
    let omi_published = lock.omi_latest_published.unwrap_or(0);

    let ds = Dataset {
        format: FORMAT_VERSION,
        built_at: now_rfc3339(),
        origin,
        bbox,
        semesters: semesters.clone(),
        tipologie,
        comuni,
        zones,
        places,
        levels,
        sources,
        growth_ref,
        omi_published,
        ntn_years,
        neighbours,
    };

    // ---------------------------------------------------------------- riepilogo
    let mut summary = BuildSummary {
        built_at: ds.built_at.clone(),
        latest_semester: semesters.last().copied(),
        semesters,
        cells_per_level: ds.levels.iter().map(|l| l.cells.len()).collect(),
        edi21_sections,
        edi21_levels,
        edi11_sections,
        edi11_levels,
        zones_without_geometry,
        warnings,
        ..Default::default()
    };
    fill_prices(&ds, &mut summary);
    eprintln!("  completato in {:.1} s", t0.elapsed().as_secs_f64());
    write_outputs(p, &ds, &summary)
}

/// Prezzi di riepilogo (ultimo semestre, abitazioni civili) per `diff` e `validate`.
fn fill_prices(ds: &Dataset, s: &mut BuildSummary) {
    let Some(last) = ds.semesters.len().checked_sub(1) else { return };
    let tip = 0;
    for (zi, z) in ds.zones.iter().enumerate() {
        if let Some(q) = ds.quote(zi as u16, tip, last) {
            let c = &ds.comuni[z.comune as usize];
            s.zone_price.insert(format!("{} {}:{}", c.name, c.istat, z.code), q.mid());
        }
    }
    // Prezzo comunale: media pesata per edifici dal livello più fine.
    let mut acc: HashMap<u16, (f64, f64)> = HashMap::new();
    if let Some(level) = ds.levels.last() {
        for cell in &level.cells {
            let w = cell.stats.as_ref().map(|s| s.edi21 as f64).unwrap_or(0.0);
            if w <= 0.0 {
                continue;
            }
            if let Some(pv) = cell.price(ds, tip, last) {
                let e = acc.entry(cell.comune).or_insert((0.0, 0.0));
                e.0 += w * pv.mid as f64;
                e.1 += w;
            }
        }
    }
    for (ci, c) in ds.comuni.iter().enumerate() {
        match acc.get(&(ci as u16)) {
            Some((v, w)) if *w > 0.0 => {
                s.comune_price.insert(format!("{} ({})", c.name, c.istat), (v / w) as f32);
            }
            _ => s.comuni_without_quotes.push(format!("{} ({})", c.name, c.istat)),
        }
    }
}

/// Elementi di `places.json` (OpenStreetMap, fonte facoltativa): località (nodi) e confini
/// comunali (relazioni, solo tag). L'errore è l'avviso da riportare.
fn load_osm(p: &Project) -> Result<Vec<serde_json::Value>, String> {
    let Ok(text) = fs::read_to_string(p.raw_file("osm_places", "places.json")) else {
        return Err("località OSM non disponibili (fonte opzionale osm_places): uso solo le località ISTAT".into());
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(mut v) => Ok(match v["elements"].take() {
            serde_json::Value::Array(a) => a,
            _ => Vec::new(),
        }),
        Err(e) => Err(format!("places.json OSM non valido: {e}")),
    }
}

/// Nomi friulani dei comuni (codice ISTAT → `name:fur`) dai confini comunali OpenStreetMap.
/// Senza, i comuni restano col solo nome italiano.
fn osm_comune_names_fur(osm: &[serde_json::Value]) -> HashMap<u32, &str> {
    osm.iter()
        .filter_map(|e| {
            let tags = &e["tags"];
            let pc = tags["ref:ISTAT"].as_str()?.parse().ok()?;
            Some((pc, tags["name:fur"].as_str().filter(|f| !f.is_empty())?))
        })
        .collect()
}

fn build_places(
    osm: &[serde_json::Value],
    samples: &[Sample],
    sez21: &[Sez21],
    per21: &[[f64; 3]],
    locs: &BTreeMap<u64, Loc>,
    comune_idx: &HashMap<u32, u16>,
    idx21: &PolyIndex,
) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();

    // 1) OpenStreetMap: nomi fini (frazioni e borghi come Cavolano di Sacile).
    for e in osm {
        let tags = &e["tags"];
        let (Some(lat), Some(lon), Some(name)) = (e["lat"].as_f64(), e["lon"].as_f64(), tags["name"].as_str()) else { continue };
        let kind = match tags["place"].as_str().unwrap_or("") {
            "city" | "town" => 0,
            "village" => 1,
            "suburb" | "quarter" => 2,
            "hamlet" => 3,
            "neighbourhood" => 4,
            _ => continue,
        };
        if name.is_empty() {
            continue;
        }
        let name_fur = tags["name:fur"].as_str().filter(|f| !f.is_empty() && *f != name).map(String::from);
        let (x, y) = wgs84_to_work(lon, lat);
        let Some(si) = idx21.locate(x, y) else { continue };
        places.push(Place { name: name.to_string(), name_fur, kind, x, y, comune: comune_idx[&sez21[si].pro_com] });
    }
    let n_osm = places.len();

    // 2) Località ISTAT 2021 (centri e nuclei), baricentro abitato delle loro sezioni.
    let mut acc: HashMap<u64, (Centroid, Centroid)> = HashMap::new();
    for s in samples {
        let Some(i) = s.s21 else { continue };
        let (homes, all) = acc.entry(sez21[i as usize].loc_id).or_default();
        homes.add(s.x, s.y, per21[i as usize][2]);
        all.add(s.x, s.y, 1.0);
    }
    for (id, l) in locs {
        if !(l.tipo == 1 || l.tipo == 2) || l.name.is_empty() {
            continue;
        }
        let Some((homes, all)) = acc.get(id) else { continue };
        let (x, y) = homes.get().or(all.get()).unwrap_or_default();
        let dup = places[..n_osm].iter().any(|o| {
            o.name.eq_ignore_ascii_case(&l.name) && ((o.x - x).powi(2) + (o.y - y).powi(2)).sqrt() < 2500.0
        });
        if dup {
            continue;
        }
        let Some(&ci) = comune_idx.get(&l.pro_com) else { continue };
        let kind = if l.capoluogo { 1 } else if l.tipo == 1 { 3 } else { 4 };
        places.push(Place { name: l.name.clone(), name_fur: None, kind, x, y, comune: ci });
    }
    eprintln!("  località: {} da OSM, {} da ISTAT", n_osm, places.len() - n_osm);
    places
}

fn source_infos(p: &Project, lock: &Lock, omi: &omi::OmiData, ntn_years: &[u16]) -> Vec<SourceInfo> {
    p.cfg
        .sources
        .iter()
        .filter_map(|s| {
            let version = if s.id == "ntn_inbox" {
                format!("anni {}–{}", ntn_years.first()?, ntn_years.last()?)
            } else if s.id.starts_with("omi_") {
                let sems: BTreeSet<u16> = omi.values.iter().filter(|v| v.fonte == s.priority).map(|v| v.sem).collect();
                let psems: BTreeSet<u16> = omi.perimeters.iter().filter(|pm| pm.fonte == s.priority).map(|pm| pm.sem).collect();
                let mut parts = Vec::new();
                if let (Some(a), Some(b)) = (sems.first(), sems.last()) {
                    parts.push(format!("quotazioni {}–{}", format_semester(*a), format_semester(*b)));
                }
                if let Some(ps) = psems.last() {
                    parts.push(format!("perimetri {}", format_semester(*ps)));
                }
                if parts.is_empty() {
                    return None;
                }
                parts.join("; ")
            } else {
                let fl = lock.sources.get(&s.id)?.values().next()?;
                fl.last_modified.clone().unwrap_or_else(|| format!("scaricato {}", &fl.fetched_at[..10]))
            };
            Some(SourceInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                license: s.license.clone(),
                attribution: s.attribution.clone(),
                version,
                url: s.homepage.clone(),
            })
        })
        .collect()
}

/// Scrive dataset, manifest e riepilogo; il riepilogo precedente diventa `summary.prev.json`.
fn write_outputs(p: &Project, ds: &Dataset, summary: &BuildSummary) -> Result<()> {
    let bytes = ds.to_bytes().context("serializzazione dataset")?;
    if bytes.len() > 16 * 1024 * 1024 {
        bail!("dataset troppo grande: {} MB", bytes.len() / 1_000_000);
    }
    write_atomic(&p.assets_dir().join(DATASET_FILE), &bytes)?;
    let manifest = serde_json::json!({
        "format": ds.format,
        "built_at": ds.built_at,
        "bytes": bytes.len(),
        "semesters": ds.semesters.iter().map(|s| format_semester(*s)).collect::<Vec<_>>(),
        "levels": ds.levels.iter().map(|l| serde_json::json!({"size_m": l.size, "cells": l.cells.len()})).collect::<Vec<_>>(),
        "comuni": ds.comuni.len(),
        "ntn_years": ds.ntn_years,
        "zones": ds.zones.len(),
        "places": ds.places.len(),
        "sources": ds.sources,
    });
    write_atomic(&p.assets_dir().join("manifest.json"), serde_json::to_string_pretty(&manifest)?.as_bytes())?;

    let dir = p.build_dir();
    fs::create_dir_all(&dir)?;
    let cur = dir.join("summary.json");
    if cur.exists() {
        fs::copy(&cur, dir.join("summary.prev.json"))?;
    }
    write_atomic(&cur, serde_json::to_string_pretty(summary)?.as_bytes())?;
    eprintln!(
        "• Scritto web/assets/{DATASET_FILE} ({:.2} MB) e manifest.json",
        bytes.len() as f64 / 1e6
    );
    Ok(())
}
