//! Griglia esagonale "pointy-top" (come in Civilization) in coordinate assiali.
//!
//! Le coordinate "mondo" sono metri nel sistema di lavoro (TM 13°E) con l'asse y verso nord.
//! Riferimento: <https://www.redblobgames.com/grids/hexagons/>.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

const SQRT3: f64 = 1.732_050_807_568_877_2;

/// Mappa con chiave esagono. L'hash predefinito (SipHash, contro gli attacchi) costa: qui le
/// chiavi sono due interi e basta moltiplicarli e ripiegarli.
pub type HexMap<V> = HashMap<Hex, V, BuildHasherDefault<HexHasher>>;

#[derive(Default)]
pub struct HexHasher(u64);

impl Hasher for HexHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ b as u64;
        }
    }

    fn write_i32(&mut self, v: i32) {
        self.0 = (self.0 << 32) | v as u32 as u64;
    }

    fn finish(&self) -> u64 {
        let h = self.0.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^ (h >> 29)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hex {
    pub q: i32,
    pub r: i32,
}

impl Hex {
    pub const fn new(q: i32, r: i32) -> Self {
        Hex { q, r }
    }

    /// Vicino che condivide il lato `i` (tra il vertice `i` e `i+1`).
    pub fn edge_neighbor(self, i: usize) -> Hex {
        let (dq, dr) = EDGE_DIRS[i % 6];
        Hex::new(self.q + dq, self.r + dr)
    }
}

/// Direzione del vicino affacciato sul lato `i` (vertici `i`, `i+1`), con i
/// vertici numerati in senso antiorario a partire da -30° (y verso nord).
const EDGE_DIRS: [(i32, i32); 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Raggio circoscritto (centro → vertice) in metri.
    pub size: f64,
    pub origin: [f64; 2],
}

impl Layout {
    pub fn new(size: f64, origin: [f64; 2]) -> Self {
        Layout { size, origin }
    }

    pub fn center(&self, h: Hex) -> (f64, f64) {
        let q = h.q as f64;
        let r = h.r as f64;
        (
            self.origin[0] + self.size * (SQRT3 * q + SQRT3 / 2.0 * r),
            self.origin[1] + self.size * (1.5 * r),
        )
    }

    pub fn hex_at(&self, x: f64, y: f64) -> Hex {
        let px = (x - self.origin[0]) / self.size;
        let py = (y - self.origin[1]) / self.size;
        let q = SQRT3 / 3.0 * px - py / 3.0;
        let r = 2.0 / 3.0 * py;
        cube_round(q, r)
    }
}

/// Area di un esagono di raggio `size`, in m².
pub fn hex_area(size: f64) -> f64 {
    3.0 * SQRT3 / 2.0 * size * size
}

/// Vertici di un esagono unitario: angoli -30°, 30°, 90°, 150°, 210°, 270°.
pub const CORNER_UNIT: [(f64, f64); 6] = [
    (SQRT3 / 2.0, -0.5),
    (SQRT3 / 2.0, 0.5),
    (0.0, 1.0),
    (-SQRT3 / 2.0, 0.5),
    (-SQRT3 / 2.0, -0.5),
    (0.0, -1.0),
];

fn cube_round(qf: f64, rf: f64) -> Hex {
    let sf = -qf - rf;
    let mut q = qf.round();
    let mut r = rf.round();
    let s = sf.round();
    let dq = (q - qf).abs();
    let dr = (r - rf).abs();
    let ds = (s - sf).abs();
    if dq > dr && dq > ds {
        q = -r - s;
    } else if dr > ds {
        r = -q - s;
    }
    Hex::new(q as i32, r as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vertice `i` (0..6) dell'esagono, in coordinate mondo.
    fn corner(l: &Layout, h: Hex, i: usize) -> (f64, f64) {
        let (cx, cy) = l.center(h);
        let (dx, dy) = CORNER_UNIT[i % 6];
        (cx + l.size * dx, cy + l.size * dy)
    }

    #[test]
    fn round_trip_center() {
        let l = Layout::new(500.0, [800_000.0, 5_100_000.0]);
        for q in -30..30 {
            for r in -30..30 {
                let h = Hex::new(q, r);
                let (x, y) = l.center(h);
                assert_eq!(l.hex_at(x, y), h);
            }
        }
    }

    #[test]
    fn points_near_corners_stay_inside() {
        let l = Layout::new(200.0, [0.0, 0.0]);
        let h = Hex::new(3, -7);
        let (cx, cy) = l.center(h);
        for i in 0..6 {
            let (x, y) = corner(&l, h, i);
            // 95% della strada dal centro al vertice: ancora nell'esagono.
            let px = cx + (x - cx) * 0.95;
            let py = cy + (y - cy) * 0.95;
            assert_eq!(l.hex_at(px, py), h);
        }
    }

    #[test]
    fn edge_neighbors_share_corners() {
        let l = Layout::new(1.0, [0.0, 0.0]);
        let h = Hex::new(0, 0);
        for i in 0..6 {
            let n = h.edge_neighbor(i);
            let a = corner(&l, h, i);
            let b = corner(&l, h, (i + 1) % 6);
            let has = |p: (f64, f64)| {
                (0..6).map(|k| corner(&l, n, k)).any(|c| (c.0 - p.0).abs() < 1e-9 && (c.1 - p.1).abs() < 1e-9)
            };
            assert!(has(a) && has(b), "lato {i} non condiviso con {n:?}");
        }
    }

    #[test]
    fn tiling_conserves_area() {
        // Campionando fittamente un rettangolo, ogni punto cade in un solo
        // esagono e l'area media per esagono interno è quella teorica.
        let l = Layout::new(10.0, [0.0, 0.0]);
        let mut counts = std::collections::HashMap::new();
        let step = 0.25;
        let n = 800;
        for i in 0..n {
            for j in 0..n {
                let h = l.hex_at(i as f64 * step, j as f64 * step);
                *counts.entry(h).or_insert(0usize) += 1;
            }
        }
        let interior = l.hex_at(100.0, 100.0);
        let area = counts[&interior] as f64 * step * step;
        let rel = (area - hex_area(l.size)).abs() / hex_area(l.size);
        assert!(rel < 0.02, "area campionata {area} vs {}", hex_area(l.size));
    }
}
