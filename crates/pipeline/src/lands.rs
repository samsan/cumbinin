//! Terre attorno all'area (Stati vicini, altre regioni italiane, mare), per i confini e i nomi
//! nella fascia di nebbia.
//!
//! Un raster a passo fisso nel sistema di lavoro dice di chi è ogni punto: prima gli Stati di
//! Natural Earth (scala 1:10 milioni), poi, sopra, le regioni ISTAT (confini generalizzati).
//! Il confine dell'Italia è così quello ISTAT, coerente con le sezioni; Natural Earth separa
//! solo gli Stati vicini tra loro, dove sbaglia di qualche centinaio di metri. L'acqua che
//! non è di nessuno è il mare. Le due fonti sono facoltative: senza, la nebbia resta senza
//! confini né nomi.

use std::collections::HashMap;

use anyhow::Result;
use cumbinin_core::hex::{Hex, Layout};
use cumbinin_core::model::{FogCell, LabelAnchor, Level, Neighbour, Realm, NO_NEIGHBOUR};
use cumbinin_core::proj::{utm32_to_work, wgs84_to_work, work_to_wgs84};
use shapefile::dbase::{FieldValue, Record};

use crate::geom::Poly;
use crate::istat::{num, read_shapefile};
use crate::project::Project;

/// Lato del pixel del raster, in metri.
const STEP: f64 = 100.0;
/// Stato dell'area nei codici Natural Earth: lì valgono i confini ISTAT.
const HOME: &str = "ITA";
/// Valori del raster: di nessuno (mare, fuori dalle fonti) e l'area stessa; da 2 in su la
/// terra `list[v - 2]`.
const NONE: u8 = 0;
const AREA: u8 = 1;
/// Passo tra i posti per il nome della stessa terra lungo la sua fascia, e distanza minima
/// dei posti dalle estremità della fascia (lì c'è il confine con un'altra terra).
const LABEL_SPACING: f64 = 18_000.0;
const LABEL_END_GAP: f64 = 6_000.0;

pub struct Lands {
    /// Terre trovate; la prima è il mare, che non ha poligoni.
    pub list: Vec<Neighbour>,
    x0: f64,
    y0: f64,
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl Lands {
    /// Raster sul riquadro `bbox` (sistema di lavoro). Se mancano le fonti, `None` e un avviso.
    pub fn load(p: &Project, bbox: [f64; 4], warnings: &mut Vec<String>) -> Option<Lands> {
        match Lands::read(p, bbox) {
            Ok(l) => Some(l),
            Err(e) => {
                warnings.push(format!(
                    "terre vicine non disponibili (fonti facoltative istat_confini e natural_earth): niente confini né nomi nella nebbia ({e:#})"
                ));
                None
            }
        }
    }

    fn read(p: &Project, bbox: [f64; 4]) -> Result<Lands> {
        let (w, h) = (((bbox[2] - bbox[0]) / STEP).ceil() as usize, ((bbox[3] - bbox[1]) / STEP).ceil() as usize);
        let sea = Neighbour { code: "SEA".into(), name: "Mare".into(), realm: Realm::Sea, labels: Vec::new() };
        let mut lands = Lands { list: vec![sea], x0: bbox[0], y0: bbox[1], w, h, data: vec![NONE; w * h] };
        let overlaps = |b: [f64; 4], o: [f64; 4]| b[0] < o[2] && o[0] < b[2] && b[1] < o[3] && o[1] < b[3];

        // Stati (Natural Earth), tranne l'Italia. Si scartano prima di proiettarli quelli lontani:
        // la proiezione di lavoro vale solo attorno a 13°E.
        let corners = [(bbox[0], bbox[1]), (bbox[2], bbox[1]), (bbox[0], bbox[3]), (bbox[2], bbox[3])].map(|(x, y)| work_to_wgs84(x, y));
        let geo = corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, &(lon, lat)| {
            [b[0].min(lon) - 0.1, b[1].min(lat) - 0.1, b[2].max(lon) + 0.1, b[3].max(lat) + 0.1]
        });
        let ne = p.raw_file("natural_earth", "ne_10m_admin_0_countries.zip");
        let states = read_shapefile(&ne, |n| n.ends_with("admin_0_countries"), wgs84_to_work, |r, b| {
            overlaps(b, geo) && text(r, "ADM0_A3") != HOME
        })?;
        for (poly, r) in states {
            let name = Some(text(&r, "NAME_IT")).filter(|n| !n.is_empty()).unwrap_or_else(|| text(&r, "NAME"));
            let v = lands.add(text(&r, "ADM0_A3"), name, Realm::Nation);
            lands.fill(&poly, v);
        }

        // Regioni italiane (ISTAT), sopra: correggono gli Stati lungo il confine.
        let istat = p.raw_file("istat_confini", "limiti_generalizzati.zip");
        let region = p.cfg.area.region_istat;
        let regions = read_shapefile(&istat, |n| n.rsplit('/').next().is_some_and(|f| f.starts_with("Reg")), utm32_to_work, |_, _| true)?;
        for (poly, r) in regions.iter().filter(|(poly, _)| overlaps(poly.bbox, bbox)) {
            let cod = num(r, "COD_REG") as u32;
            let v = if cod == region { AREA } else { lands.add(format!("IT{cod:02}"), text(r, "DEN_REG"), Realm::Region) };
            lands.fill(poly, v);
        }
        Ok(lands)
    }

    /// Valore del raster per la terra `code`, aggiunta se nuova.
    fn add(&mut self, code: String, name: String, realm: Realm) -> u8 {
        let i = match self.list.iter().position(|n| n.code == code) {
            Some(i) => i,
            None => {
                self.list.push(Neighbour { code, name, realm, labels: Vec::new() });
                self.list.len() - 1
            }
        };
        (i + 2).min(u8::MAX as usize - 1) as u8
    }

    /// Dipinge il poligono a scansione di righe, con la regola pari-dispari di [`Poly::contains`]:
    /// un pixel è dentro se lo è il suo centro.
    fn fill(&mut self, poly: &Poly, v: u8) {
        let mut rows: Vec<Vec<f64>> = vec![Vec::new(); self.h];
        for ring in &poly.rings {
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let (lo, hi) = if a[1] < b[1] { (*a, b) } else { (b, *a) };
                // Righe col centro in [lo.y, hi.y).
                let j0 = ((lo[1] - self.y0) / STEP - 0.5).ceil().max(0.0) as usize;
                let j1 = ((hi[1] - self.y0) / STEP - 0.5).ceil().clamp(0.0, self.h as f64) as usize;
                for (j, row) in rows.iter_mut().enumerate().take(j1).skip(j0) {
                    let y = self.y0 + (j as f64 + 0.5) * STEP;
                    row.push(lo[0] + (hi[0] - lo[0]) * (y - lo[1]) / (hi[1] - lo[1]));
                }
            }
        }
        let col = |x: f64| ((x - self.x0) / STEP - 0.5).ceil().clamp(0.0, self.w as f64) as usize;
        for (j, xs) in rows.iter_mut().enumerate() {
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks_exact(2) {
                self.data[j * self.w..][col(pair[0])..col(pair[1])].fill(v);
            }
        }
    }

    fn at(&self, x: f64, y: f64) -> u8 {
        let (i, j) = (((x - self.x0) / STEP).floor(), ((y - self.y0) / STEP).floor());
        if i < 0.0 || j < 0.0 || i >= self.w as f64 || j >= self.h as f64 {
            return NONE;
        }
        self.data[j as usize * self.w + i as usize]
    }

    /// Terra di una cella di nebbia dai suoi punti di campionamento: quella più presente, se
    /// prevale sui punti di nessuno o se la cella non è acqua; altrimenti, se è acqua, il mare.
    /// I punti che cadono nell'area (bordi generalizzati) non votano.
    pub fn classify(&self, pts: impl Iterator<Item = (f64, f64)>, water: bool) -> u8 {
        let mut votes = vec![0u32; self.list.len() + 2];
        for (x, y) in pts {
            votes[self.at(x, y) as usize] += 1;
        }
        let best = (2..votes.len()).max_by_key(|&v| (votes[v], std::cmp::Reverse(v)));
        match best {
            Some(v) if votes[v] > 0 && (votes[v] >= votes[NONE as usize] || !water) => (v - 2) as u8,
            _ if water => 0,
            _ => NO_NEIGHBOUR,
        }
    }
}

fn text(r: &Record, field: &str) -> String {
    match r.get(field) {
        Some(FieldValue::Character(Some(s))) => s.trim().to_string(),
        _ => String::new(),
    }
}

/// Le celle rimaste di nessuno (sulla terraferma, dove le fonti non combaciano) prendono la
/// terra più comune tra le vicine; il mare solo se attorno non c'è terra.
pub fn settle(fog: &mut [FogCell]) -> usize {
    let at: HashMap<Hex, usize> = fog.iter().enumerate().map(|(i, f)| (Hex::new(f.q, f.r), i)).collect();
    loop {
        let mut changes = Vec::new();
        for (i, f) in fog.iter().enumerate().filter(|(_, f)| f.neighbour == NO_NEIGHBOUR) {
            let mut votes: Vec<(u8, u32)> = Vec::new();
            for e in 0..6 {
                let Some(&j) = at.get(&Hex::new(f.q, f.r).edge_neighbor(e)) else { continue };
                let k = fog[j].neighbour;
                if k == NO_NEIGHBOUR {
                    continue;
                }
                match votes.iter_mut().find(|v| v.0 == k) {
                    Some(v) => v.1 += 1,
                    None => votes.push((k, 1)),
                }
            }
            // Il mare è la terra 0: conta solo se è l'unico vicino.
            if let Some(&(k, _)) = votes.iter().filter(|v| v.0 != 0).max_by_key(|v| (v.1, std::cmp::Reverse(v.0))).or(votes.first()) {
                changes.push((i, k));
            }
        }
        if changes.is_empty() {
            return fog.iter().filter(|f| f.neighbour == NO_NEIGHBOUR).count();
        }
        for (i, k) in changes {
            fog[i].neighbour = k;
        }
    }
}

/// Posti per i nomi delle terre, dalle celle di nebbia di un livello, nella fascia di mezzo
/// della nebbia: lungo il tratto di fascia della terra (in angolo attorno all'area), il primo a
/// metà, gli altri ogni [`LABEL_SPACING`] verso le estremità, alternando i lati.
pub fn label_anchors(level: &Level, layout: &Layout, n: usize) -> Vec<Vec<LabelAnchor>> {
    let centers: Vec<(f64, f64)> = level.cells.iter().map(|c| layout.center(c.hex())).collect();
    let m = centers.len().max(1) as f64;
    let (ax, ay) = centers.iter().fold((0.0, 0.0), |a, c| (a.0 + c.0 / m, a.1 + c.1 / m));
    (0..n)
        .map(|k| {
            let cells: Vec<(f64, f64, u8)> = level
                .fog
                .iter()
                .filter(|f| f.neighbour as usize == k)
                .map(|f| {
                    let (x, y) = layout.center(Hex::new(f.q, f.r));
                    (x, y, f.fade)
                })
                .collect();
            if cells.is_empty() {
                return Vec::new();
            }
            let mut mid: Vec<(f64, f64)> = match cells.iter().filter(|c| c.2 == 1).map(|c| (c.0, c.1)).collect::<Vec<_>>() {
                v if v.is_empty() => cells.iter().map(|c| (c.0, c.1)).collect(),
                v => v,
            };
            // In ordine di angolo attorno all'area, a partire dal vuoto più ampio: il tratto può
            // scavalcare i ±180°.
            let angle = |p: &(f64, f64)| (p.1 - ay).atan2(p.0 - ax);
            mid.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
            let gap = |i: usize| (angle(&mid[(i + 1) % mid.len()]) - angle(&mid[i])).rem_euclid(std::f64::consts::TAU);
            let start = (0..mid.len()).max_by(|&i, &j| gap(i).total_cmp(&gap(j))).map_or(0, |i| i + 1) % mid.len();
            mid.rotate_left(start);
            let d = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
            // Posizione lungo la fascia come arco di cerchio (angolo per raggio medio): cresce sempre,
            // anche dove la fascia si ripiega attorno alle rientranze dell'area.
            let radius = mid.iter().map(|p| d(*p, (ax, ay))).sum::<f64>() / mid.len() as f64;
            let a0 = angle(&mid[0]);
            let along: Vec<f64> = mid.iter().map(|p| (angle(p) - a0).rem_euclid(std::f64::consts::TAU) * radius).collect();
            let total = along[along.len() - 1];
            let margin = LABEL_END_GAP.min(total / 2.0);
            let at = |s: f64| mid[along.partition_point(|&a| a < s).min(mid.len() - 1)];
            let mut chosen = vec![at(total / 2.0)];
            for k in 1.. {
                let offs = [total / 2.0 - k as f64 * LABEL_SPACING, total / 2.0 + k as f64 * LABEL_SPACING];
                let inside: Vec<f64> = offs.into_iter().filter(|s| (margin..=total - margin).contains(s)).collect();
                if inside.is_empty() {
                    break;
                }
                chosen.extend(inside.into_iter().map(at));
            }
            chosen
                .into_iter()
                .map(|(x, y)| {
                    let near = centers.iter().copied().min_by(|a, b| d(*a, (x, y)).total_cmp(&d(*b, (x, y))));
                    let (dx, dy) = near.map_or((0.0, 0.0), |c| (x - c.0, y - c.1));
                    let len = dx.hypot(dy).max(1e-9);
                    LabelAnchor { x, y, dx: (dx / len) as f32, dy: (dy / len) as f32 }
                })
                .collect()
        })
        .collect()
}

/// Toglie le terre senza celle e rinumera le celle di nebbia.
pub fn prune(mut list: Vec<Neighbour>, levels: &mut [Level]) -> Vec<Neighbour> {
    let mut used = vec![false; list.len()];
    for f in levels.iter().flat_map(|l| &l.fog) {
        if let Some(u) = used.get_mut(f.neighbour as usize) {
            *u = true;
        }
    }
    let mut map = vec![NO_NEIGHBOUR; list.len()];
    let mut k = 0u8;
    for (i, &u) in used.iter().enumerate() {
        if u {
            map[i] = k;
            k += 1;
        }
    }
    for f in levels.iter_mut().flat_map(|l| &mut l.fog) {
        if let Some(&m) = map.get(f.neighbour as usize) {
            f.neighbour = m;
        }
    }
    let mut i = 0;
    list.retain(|_| {
        i += 1;
        used[i - 1]
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raster(w: usize, h: usize) -> Lands {
        Lands { list: vec![Neighbour { code: "SEA".into(), name: "Mare".into(), realm: Realm::Sea, labels: vec![] }], x0: 0.0, y0: 0.0, w, h, data: vec![NONE; w * h] }
    }

    #[test]
    fn scanline_fill_matches_even_odd() {
        let mut l = raster(20, 20);
        let sq = |x0: f64, y0: f64, s: f64| vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s]];
        // Quadrato 1 km con un buco di 400 m: il buco resta di nessuno.
        let poly = Poly::new(vec![sq(200.0, 200.0, 1000.0), sq(500.0, 500.0, 400.0)]).unwrap();
        let v = l.add("AUT".into(), "Austria".into(), Realm::Nation);
        l.fill(&poly, v);
        for j in 0..20 {
            for i in 0..20 {
                let (x, y) = ((i as f64 + 0.5) * STEP, (j as f64 + 0.5) * STEP);
                assert_eq!(l.at(x, y) == v, poly.contains(x, y), "pixel {i},{j}");
            }
        }
        assert_eq!(l.at(-5.0, 50.0), NONE);
    }

    #[test]
    fn classify_land_sea_and_unknown() {
        let mut l = raster(10, 1);
        let v = l.add("SVN".into(), "Slovenia".into(), Realm::Nation);
        l.data[..3].fill(v);
        let pts = |n: usize| (0..n).map(|i| (i as f64 * STEP + 50.0, 50.0));
        // 3 punti su 10 di Slovenia: se è acqua vince il mare, se è terra la Slovenia.
        assert_eq!(l.classify(pts(10), true), 0);
        assert_eq!(l.classify(pts(10), false), 1);
        assert_eq!(l.classify(pts(5).map(|(x, y)| (x + 500.0, y)), false), NO_NEIGHBOUR);
        assert_eq!(l.classify(pts(4), true), 1);
    }

    #[test]
    fn settle_prefers_land_over_sea() {
        let cell = |q, r, neighbour| FogCell { q, r, ground: Default::default(), fade: 0, neighbour };
        let mut fog = vec![cell(0, 0, NO_NEIGHBOUR), cell(1, 0, 0), cell(-1, 0, 0), cell(0, 1, 2), cell(5, 5, NO_NEIGHBOUR)];
        assert_eq!(settle(&mut fog), 1, "la cella isolata resta di nessuno");
        assert_eq!(fog[0].neighbour, 2);
    }
}
