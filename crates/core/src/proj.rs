//! Trasversa di Mercatore su ellissoide WGS84 (serie di Krüger, 3° ordine in n),
//! accurata al millimetro entro qualche grado dal meridiano centrale.
//!
//! Le basi territoriali ISTAT sono in EPSG:32632 (UTM 32N, meridiano 9°E). La provincia
//! di Udine sta a ~13°E: in UTM 32N risulterebbe ruotata di ~3° rispetto al nord. Per
//! questo il sistema "di lavoro" della mappa è una trasversa di Mercatore con meridiano
//! centrale a 13°E (stessi parametri UTM): nord in alto e distanze praticamente reali.

const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;
const K0: f64 = 0.9996;
const FALSE_EASTING: f64 = 500_000.0;

/// Meridiano centrale del fuso UTM 32.
const UTM32_LON0: f64 = 9.0;
/// Meridiano centrale del sistema di lavoro (centro del Friuli Venezia Giulia).
const WORK_LON0: f64 = 13.0;

struct Series {
    a_hat: f64,
    e: f64,
    alpha: [f64; 3],
    beta: [f64; 3],
    delta: [f64; 3],
}

fn series() -> Series {
    let n = F / (2.0 - F);
    let n2 = n * n;
    let n3 = n2 * n;
    Series {
        a_hat: A / (1.0 + n) * (1.0 + n2 / 4.0 + n2 * n2 / 64.0),
        e: (F * (2.0 - F)).sqrt(),
        alpha: [
            n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0,
            13.0 * n2 / 48.0 - 3.0 * n3 / 5.0,
            61.0 * n3 / 240.0,
        ],
        beta: [
            n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0,
            n2 / 48.0 + n3 / 15.0,
            17.0 * n3 / 480.0,
        ],
        delta: [
            2.0 * n - 2.0 * n2 / 3.0 - 2.0 * n3,
            7.0 * n2 / 3.0 - 8.0 * n3 / 5.0,
            56.0 * n3 / 15.0,
        ],
    }
}

/// Proiezione diretta: (lon, lat) in gradi → (est, nord) in metri.
fn tm_forward(lon: f64, lat: f64, lon0: f64) -> (f64, f64) {
    let s = series();
    let phi = lat.to_radians();
    let lam = (lon - lon0).to_radians();
    let t = (phi.sin().atanh() - s.e * (s.e * phi.sin()).atanh()).sinh();
    let xi_p = t.atan2(lam.cos());
    let eta_p = (lam.sin() / (1.0 + t * t).sqrt()).atanh();
    let mut xi = xi_p;
    let mut eta = eta_p;
    for (j, a) in s.alpha.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        xi += a * (k * xi_p).sin() * (k * eta_p).cosh();
        eta += a * (k * xi_p).cos() * (k * eta_p).sinh();
    }
    (FALSE_EASTING + K0 * s.a_hat * eta, K0 * s.a_hat * xi)
}

/// Proiezione inversa: (est, nord) in metri → (lon, lat) in gradi.
fn tm_inverse(x: f64, y: f64, lon0: f64) -> (f64, f64) {
    let s = series();
    let xi = y / (K0 * s.a_hat);
    let eta = (x - FALSE_EASTING) / (K0 * s.a_hat);
    let mut xi_p = xi;
    let mut eta_p = eta;
    for (j, b) in s.beta.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        xi_p -= b * (k * xi).sin() * (k * eta).cosh();
        eta_p -= b * (k * xi).cos() * (k * eta).sinh();
    }
    let chi = (xi_p.sin() / eta_p.cosh()).asin();
    let mut phi = chi;
    for (j, d) in s.delta.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        phi += d * (k * chi).sin();
    }
    let lam = eta_p.sinh().atan2(xi_p.cos());
    (lon0 + lam.to_degrees(), phi.to_degrees())
}

/// WGS84 (gradi) → sistema di lavoro (metri).
pub fn wgs84_to_work(lon: f64, lat: f64) -> (f64, f64) {
    tm_forward(lon, lat, WORK_LON0)
}

/// Sistema di lavoro (metri) → WGS84 (gradi).
pub fn work_to_wgs84(x: f64, y: f64) -> (f64, f64) {
    tm_inverse(x, y, WORK_LON0)
}

/// UTM 32N (metri, ISTAT) → sistema di lavoro (metri).
pub fn utm32_to_work(x: f64, y: f64) -> (f64, f64) {
    let (lon, lat) = tm_inverse(x, y, UTM32_LON0);
    wgs84_to_work(lon, lat)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wgs84_to_utm32(lon: f64, lat: f64) -> (f64, f64) {
        tm_forward(lon, lat, UTM32_LON0)
    }

    #[test]
    fn central_meridian_equator_is_false_origin() {
        let (x, y) = wgs84_to_utm32(9.0, 0.0);
        assert!((x - 500_000.0).abs() < 1e-6);
        assert!(y.abs() < 1e-6);
    }

    #[test]
    fn meridian_arc_matches_reference() {
        // Lunghezza dell'arco di meridiano WGS84 a 45°N: 4 984 944,378 m (× k0).
        let (_, y) = wgs84_to_utm32(9.0, 45.0);
        assert!((y - 4_984_944.378 * K0).abs() < 0.01, "y = {y}");
    }

    #[test]
    fn symmetric_about_central_meridian() {
        let (xe, ye) = wgs84_to_utm32(13.0, 46.0);
        let (xw, yw) = wgs84_to_utm32(5.0, 46.0);
        assert!(((xe - 500_000.0) + (xw - 500_000.0)).abs() < 1e-6);
        assert!((ye - yw).abs() < 1e-6);
    }

    #[test]
    fn round_trip_udine_area() {
        // Piazza Libertà, Udine; Sacile; Lignano; Tarvisio.
        for &(lon, lat) in &[
            (13.2357, 46.0636),
            (12.5034, 45.9548),
            (13.1360, 45.6640),
            (13.5786, 46.5050),
        ] {
            let (x, y) = wgs84_to_utm32(lon, lat);
            let (lon2, lat2) = tm_inverse(x, y, UTM32_LON0);
            assert!((lon - lon2).abs() < 1e-8, "lon {lon} -> {lon2}");
            assert!((lat - lat2).abs() < 1e-8, "lat {lat} -> {lat2}");
        }
    }

    #[test]
    fn work_crs_is_north_up_over_the_province() {
        // Lungo un meridiano della provincia la x varia di pochi metri su 110 km:
        // convergenza < 0,2°, contro i ~3° di UTM 32N.
        let (x0, y0) = wgs84_to_work(13.6, 45.6);
        let (x1, y1) = wgs84_to_work(13.6, 46.6);
        let conv = ((x1 - x0) / (y1 - y0)).atan().to_degrees().abs();
        assert!(conv < 0.5, "convergenza {conv}°");
        let (u0, v0) = wgs84_to_utm32(13.6, 45.6);
        let (u1, v1) = wgs84_to_utm32(13.6, 46.6);
        assert!(((u1 - u0) / (v1 - v0)).atan().to_degrees().abs() > 2.5);
    }

    #[test]
    fn utm32_to_work_matches_direct_projection() {
        let (lon, lat) = (12.5034, 45.9548);
        let (ux, uy) = wgs84_to_utm32(lon, lat);
        let (a, b) = utm32_to_work(ux, uy);
        let (c, d) = wgs84_to_work(lon, lat);
        assert!((a - c).abs() < 1e-3 && (b - d).abs() < 1e-3);
        let (lon2, lat2) = work_to_wgs84(c, d);
        assert!((lon2 - lon).abs() < 1e-8 && (lat2 - lat).abs() < 1e-8);
    }

    #[test]
    fn udine_lands_in_expected_utm32_window() {
        // Udine in UTM 32N sta a est di ~800 km e nord ~5,1 Mm (fuori fuso, ma valido).
        let (x, y) = wgs84_to_utm32(13.2357, 46.0636);
        assert!((815_000.0..840_000.0).contains(&x), "x = {x}");
        assert!((5_100_000.0..5_125_000.0).contains(&y), "y = {y}");
    }
}
