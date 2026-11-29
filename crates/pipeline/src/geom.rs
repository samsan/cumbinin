//! Poligoni (regola pari-dispari su tutti gli anelli) e indice spaziale.

use rstar::primitives::{GeomWithData, Rectangle};
use rstar::{RTree, AABB};

pub struct Poly {
    pub rings: Vec<Vec<[f64; 2]>>,
    pub bbox: [f64; 4],
}

impl Poly {
    pub fn new(rings: Vec<Vec<[f64; 2]>>) -> Option<Poly> {
        let rings: Vec<Vec<[f64; 2]>> = rings.into_iter().filter(|r| r.len() >= 3).collect();
        if rings.is_empty() {
            return None;
        }
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for r in &rings {
            for p in r {
                b[0] = b[0].min(p[0]);
                b[1] = b[1].min(p[1]);
                b[2] = b[2].max(p[0]);
                b[3] = b[3].max(p[1]);
            }
        }
        Some(Poly { rings, bbox: b })
    }

    /// Punto interno secondo la regola pari-dispari: gestisce buchi e multipoligoni.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        if x < self.bbox[0] || x > self.bbox[2] || y < self.bbox[1] || y > self.bbox[3] {
            return false;
        }
        let mut inside = false;
        for ring in &self.rings {
            let n = ring.len();
            let mut j = n - 1;
            for i in 0..n {
                let (xi, yi) = (ring[i][0], ring[i][1]);
                let (xj, yj) = (ring[j][0], ring[j][1]);
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                    inside = !inside;
                }
                j = i;
            }
        }
        inside
    }

    /// Baricentro dell'anello più esteso (per sezioni troppo piccole per il campionamento).
    pub fn centroid(&self) -> [f64; 2] {
        let mut best = (0.0f64, [
            (self.bbox[0] + self.bbox[2]) / 2.0,
            (self.bbox[1] + self.bbox[3]) / 2.0,
        ]);
        for r in &self.rings {
            let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
            let n = r.len();
            for i in 0..n {
                let p = r[i];
                let q = r[(i + 1) % n];
                let c = p[0] * q[1] - q[0] * p[1];
                a += c;
                cx += (p[0] + q[0]) * c;
                cy += (p[1] + q[1]) * c;
            }
            if a.abs() > best.0 && a != 0.0 {
                best = (a.abs(), [cx / (3.0 * a), cy / (3.0 * a)]);
            }
        }
        best.1
    }
}

/// Poligoni con un R-tree dei loro riquadri: trova quale contiene un punto.
pub struct PolyIndex<'a> {
    polys: Vec<&'a Poly>,
    tree: RTree<GeomWithData<Rectangle<[f64; 2]>, usize>>,
}

impl<'a> PolyIndex<'a> {
    pub fn new(polys: impl IntoIterator<Item = &'a Poly>) -> PolyIndex<'a> {
        let polys: Vec<&Poly> = polys.into_iter().collect();
        let boxes = polys
            .iter()
            .enumerate()
            .map(|(i, p)| GeomWithData::new(Rectangle::from_corners([p.bbox[0], p.bbox[1]], [p.bbox[2], p.bbox[3]]), i))
            .collect();
        PolyIndex { tree: RTree::bulk_load(boxes), polys }
    }

    /// Indice del primo poligono che contiene il punto.
    pub fn locate(&self, x: f64, y: f64) -> Option<usize> {
        self.tree
            .locate_in_envelope_intersecting(&AABB::from_point([x, y]))
            .map(|g| g.data)
            .find(|&i| self.polys[i].contains(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, s: f64) -> Vec<[f64; 2]> {
        vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s], [x0, y0]]
    }

    #[test]
    fn even_odd_with_hole() {
        let p = Poly::new(vec![square(0.0, 0.0, 10.0), square(4.0, 4.0, 2.0)]).unwrap();
        assert!(p.contains(1.0, 1.0));
        assert!(!p.contains(5.0, 5.0));
        assert!(!p.contains(11.0, 5.0));
        let c = p.centroid();
        assert!((c[0] - 5.0).abs() < 1e-9 && (c[1] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn index_locates() {
        let a = Poly::new(vec![square(0.0, 0.0, 10.0)]).unwrap();
        let b = Poly::new(vec![square(10.0, 0.0, 10.0)]).unwrap();
        let idx = PolyIndex::new([&a, &b]);
        assert_eq!(idx.locate(5.0, 5.0), Some(0));
        assert_eq!(idx.locate(15.0, 5.0), Some(1));
        assert_eq!(idx.locate(25.0, 5.0), None);
    }
}
