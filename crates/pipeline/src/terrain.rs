//! Terreno della "base" della mappa: rilievo da Copernicus DEM GLO-90 e acque
//! (laguna, laghi, fiumi) da ESA WorldCover 2021. Entrambe le fonti sono
//! facoltative: senza, la mappa resta piatta e senza acque.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use cumbinin_core::proj::work_to_wgs84;
use rayon::prelude::*;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

use crate::project::Project;

/// Classe "acqua permanente" di WorldCover.
const WC_WATER: u8 = 80;
/// Livello di overview di WorldCover usato (1 = 20 m): basta per punti ogni 50 m.
const WC_OVERVIEW: usize = 1;
/// Sole da nord-ovest, 45° sull'orizzonte (convenzione cartografica).
const SUN_AZ: f64 = 315.0;
const SUN_ALT: f64 = 45.0;

/// Raster geografico a passo costante in gradi; la riga 0 è a nord.
struct Raster<T> {
    /// Longitudine e latitudine del centro del pixel (0, 0).
    lon0: f64,
    lat0: f64,
    step: f64,
    w: usize,
    h: usize,
    data: Vec<T>,
}

impl<T: Copy> Raster<T> {
    fn pixel(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        let fx = (lon - self.lon0) / self.step;
        let fy = (self.lat0 - lat) / self.step;
        (fx >= 0.0 && fy >= 0.0 && fx <= (self.w - 1) as f64 && fy <= (self.h - 1) as f64).then_some((fx, fy))
    }

    fn nearest(&self, lon: f64, lat: f64) -> Option<T> {
        let (fx, fy) = self.pixel(lon, lat)?;
        Some(self.data[fy.round() as usize * self.w + fx.round() as usize])
    }
}

impl Raster<f32> {
    fn bilinear(&self, lon: f64, lat: f64) -> Option<f32> {
        let (fx, fy) = self.pixel(lon, lat)?;
        let (x0, y0) = ((fx as usize).min(self.w - 2), (fy as usize).min(self.h - 2));
        let (tx, ty) = ((fx - x0 as f64) as f32, (fy - y0 as f64) as f32);
        let at = |x: usize, y: usize| self.data[y * self.w + x];
        let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
        let bot = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
        Some(top * (1.0 - ty) + bot * ty)
    }
}

/// Terreno di un punto di campionamento.
#[derive(Clone, Copy, Default)]
pub struct PointGround {
    pub elev: f32,
    /// Pendenza in gradi.
    pub slope: f32,
    /// Illuminazione del versante, 0..1 (piano = sin 45° ≈ 0,707).
    pub shade: f32,
    pub water: bool,
}

pub struct Terrain {
    dem: Option<(Raster<f32>, Raster<f32>, Raster<f32>)>,
    cover: Option<Raster<u8>>,
}

/// Ombreggiatura di un terreno piano con il sole a [`SUN_ALT`].
pub fn flat_shade() -> f32 {
    SUN_ALT.to_radians().sin() as f32
}

impl Terrain {
    /// Carica le fonti presenti; `bbox` è il riquadro da coprire nel sistema di lavoro.
    pub fn load(p: &Project, bbox: [f64; 4], warnings: &mut Vec<String>) -> Terrain {
        let corners = [(bbox[0], bbox[1]), (bbox[0], bbox[3]), (bbox[2], bbox[1]), (bbox[2], bbox[3])].map(|(x, y)| work_to_wgs84(x, y));
        let m = 0.02;
        let win = [
            corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) - m,
            corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min) - m,
            corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max) + m,
            corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max) + m,
        ];
        let dem = match load_dem(p, win) {
            Ok(d) => {
                let (slope, shade) = slope_shade(&d);
                Some((d, slope, shade))
            }
            Err(e) => {
                warnings.push(format!("rilievo non disponibile (fonte facoltativa copernicus_dem): {e:#}"));
                None
            }
        };
        let cover = match load_cover(p, win) {
            Ok(c) => Some(c),
            Err(e) => {
                warnings.push(format!("acque non disponibili (fonte facoltativa esa_worldcover): {e:#}"));
                None
            }
        };
        Terrain { dem, cover }
    }

    /// Terreno per ogni punto (coordinate di lavoro), in parallelo.
    pub fn sample(&self, pts: &[(f64, f64)]) -> Vec<PointGround> {
        pts.par_iter()
            .map(|&(x, y)| {
                let (lon, lat) = work_to_wgs84(x, y);
                let mut g = PointGround { shade: flat_shade(), ..Default::default() };
                if let Some((dem, slope, shade)) = &self.dem {
                    g.elev = dem.bilinear(lon, lat).unwrap_or(0.0);
                    g.slope = slope.nearest(lon, lat).unwrap_or(0.0);
                    g.shade = shade.nearest(lon, lat).unwrap_or(g.shade);
                }
                if let Some(c) = &self.cover {
                    g.water = c.nearest(lon, lat) == Some(WC_WATER);
                }
                g
            })
            .collect()
    }
}

fn open_tiff(path: &Path) -> Result<Decoder<BufReader<File>>> {
    let f = File::open(path).with_context(|| format!("{} mancante: esegui `fetch`", path.display()))?;
    Decoder::new(BufReader::new(f)).with_context(|| format!("{}: GeoTIFF non leggibile", path.display()))
}

/// Angolo nord-ovest (lon, lat) e passo in gradi dai tag GeoTIFF dell'immagine principale.
fn geo_origin(dec: &mut Decoder<BufReader<File>>) -> Result<(f64, f64, f64)> {
    let tie = dec.get_tag_f64_vec(Tag::ModelTiepointTag).context("ModelTiepoint assente")?;
    let scale = dec.get_tag_f64_vec(Tag::ModelPixelScaleTag).context("ModelPixelScale assente")?;
    if tie.len() < 6 || scale.len() < 2 || (scale[0] - scale[1]).abs() > 1e-12 {
        bail!("georeferenziazione inattesa");
    }
    Ok((tie[3], tie[4], scale[0]))
}

/// Mosaico delle tessere DEM che coprono `win` (lon/lat min-max).
fn load_dem(p: &Project, win: [f64; 4]) -> Result<Raster<f32>> {
    let src = p.source("copernicus_dem").context("fonte copernicus_dem assente da sources.toml")?;
    let mut tiles = Vec::new();
    for (i, url) in src.urls.iter().enumerate() {
        let path = p.raw_file(&src.id, &src.file_name(i, url));
        let mut dec = open_tiff(&path)?;
        let (lon, lat, step) = geo_origin(&mut dec)?;
        let (w, h) = dec.dimensions()?;
        let DecodingResult::F32(data) = dec.read_image()? else { bail!("{}: DEM non in virgola mobile", path.display()) };
        tiles.push(Raster { lon0: lon + step / 2.0, lat0: lat - step / 2.0, step, w: w as usize, h: h as usize, data });
    }
    let Some(step) = tiles.first().map(|t| t.step) else { bail!("nessuna tessera DEM nel registro") };
    let lon0 = ((win[0] - tiles[0].lon0) / step).floor() * step + tiles[0].lon0;
    let lat0 = tiles[0].lat0 - ((tiles[0].lat0 - win[3]) / step).floor() * step;
    let w = ((win[2] - lon0) / step).ceil() as usize + 1;
    let h = ((lat0 - win[1]) / step).ceil() as usize + 1;
    let mut out = Raster { lon0, lat0, step, w, h, data: vec![f32::NAN; w * h] };
    for t in &tiles {
        for (j, row) in out.data.chunks_mut(w).enumerate() {
            let lat = lat0 - j as f64 * step;
            let ty = ((t.lat0 - lat) / step).round();
            if ty < 0.0 || ty >= t.h as f64 {
                continue;
            }
            for (i, v) in row.iter_mut().enumerate() {
                let tx = ((lon0 + i as f64 * step - t.lon0) / step).round();
                if tx >= 0.0 && tx < t.w as f64 {
                    *v = t.data[ty as usize * t.w + tx as usize];
                }
            }
        }
    }
    let missing = out.data.iter().filter(|v| v.is_nan()).count();
    if missing > 0 {
        bail!("le tessere DEM non coprono l'area ({missing} pixel scoperti)");
    }
    Ok(out)
}

/// Pendenza (gradi) e ombreggiatura (0..1) per pixel, con differenze centrali.
fn slope_shade(dem: &Raster<f32>) -> (Raster<f32>, Raster<f32>) {
    let (w, h) = (dem.w, dem.h);
    let (az, alt) = (SUN_AZ.to_radians(), SUN_ALT.to_radians());
    let light = [az.sin() * alt.cos(), az.cos() * alt.cos(), alt.sin()];
    let mut slope = vec![0f32; w * h];
    let mut shade = vec![flat_shade(); w * h];
    for j in 1..h - 1 {
        let lat = dem.lat0 - j as f64 * dem.step;
        let dy = dem.step * 110_574.0;
        let dx = dem.step * 111_320.0 * lat.to_radians().cos();
        for i in 1..w - 1 {
            let z = |x: usize, y: usize| dem.data[y * w + x] as f64;
            let gx = (z(i + 1, j) - z(i - 1, j)) / (2.0 * dx);
            let gy = (z(i, j - 1) - z(i, j + 1)) / (2.0 * dy); // verso nord
            let n = (gx * gx + gy * gy + 1.0).sqrt();
            slope[j * w + i] = (gx * gx + gy * gy).sqrt().atan().to_degrees() as f32;
            shade[j * w + i] = ((-gx * light[0] - gy * light[1] + light[2]) / n).max(0.0) as f32;
        }
    }
    let like = |data| Raster { lon0: dem.lon0, lat0: dem.lat0, step: dem.step, w, h, data };
    (like(slope), like(shade))
}

/// Copertura del suolo WorldCover (overview a 20 m) ritagliata su `win`.
fn load_cover(p: &Project, win: [f64; 4]) -> Result<Raster<u8>> {
    let src = p.source("esa_worldcover").context("fonte esa_worldcover assente da sources.toml")?;
    let url = src.urls.first().context("nessun URL WorldCover nel registro")?;
    let path = p.raw_file(&src.id, &src.file_name(0, url));
    let mut dec = open_tiff(&path)?;
    let (lon_nw, lat_nw, step_full) = geo_origin(&mut dec)?;
    let (full_w, _) = dec.dimensions()?;
    dec.seek_to_image(WC_OVERVIEW)?;
    let (ow, oh) = dec.dimensions()?;
    let step = step_full * full_w as f64 / ow as f64;
    let (tw, th) = dec.chunk_dimensions();
    let (tw, th) = (tw as usize, th as usize);
    let x0 = (((win[0] - lon_nw) / step).floor().max(0.0) as usize).min(ow as usize - 1);
    let x1 = (((win[2] - lon_nw) / step).ceil().max(0.0) as usize).min(ow as usize);
    let y0 = (((lat_nw - win[3]) / step).floor().max(0.0) as usize).min(oh as usize - 1);
    let y1 = (((lat_nw - win[1]) / step).ceil().max(0.0) as usize).min(oh as usize);
    if x1 <= x0 || y1 <= y0 {
        bail!("la tessera WorldCover non copre l'area");
    }
    // `tiff` non decodifica le immagini a tavolozza (Photometric = Palette): le tessere
    // sono però semplici u8 compressi Deflate senza predittore, li decomprimiamo a mano.
    if dec.get_tag_u32(Tag::Compression)? != 8 || dec.get_tag_u32(Tag::BitsPerSample)? != 8 {
        bail!("WorldCover: compressione o profondità inattese");
    }
    let offsets = dec.get_tag_u64_vec(Tag::TileOffsets)?;
    let counts = dec.get_tag_u64_vec(Tag::TileByteCounts)?;
    let mut file = File::open(&path)?;
    let (w, h) = (x1 - x0, y1 - y0);
    let mut data = vec![0u8; w * h];
    let tiles_across = (ow as usize).div_ceil(tw);
    let mut raw = Vec::new();
    for ty in y0 / th..=(y1 - 1) / th {
        for tx in x0 / tw..=(x1 - 1) / tw {
            let idx = ty * tiles_across + tx;
            let (Some(&off), Some(&len)) = (offsets.get(idx), counts.get(idx)) else { bail!("WorldCover: tessera {idx} assente") };
            file.seek(SeekFrom::Start(off))?;
            raw.resize(len as usize, 0);
            file.read_exact(&mut raw)?;
            let tile = miniz_oxide::inflate::decompress_to_vec_zlib(&raw).map_err(|e| anyhow!("WorldCover: tessera {idx}: {e:?}"))?;
            if tile.len() < tw * th {
                bail!("WorldCover: tessera {idx} troncata");
            }
            for r in 0..th {
                let gy = ty * th + r;
                if gy < y0 || gy >= y1 {
                    continue;
                }
                for c in 0..tw {
                    let gx = tx * tw + c;
                    if gx >= x0 && gx < x1 {
                        data[(gy - y0) * w + (gx - x0)] = tile[r * tw + c];
                    }
                }
            }
        }
    }
    Ok(Raster {
        lon0: lon_nw + (x0 as f64 + 0.5) * step,
        lat0: lat_nw - (y0 as f64 + 0.5) * step,
        step,
        w,
        h,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_lookup() {
        let r = Raster { lon0: 13.0, lat0: 46.0, step: 0.5, w: 2, h: 2, data: vec![0.0f32, 10.0, 20.0, 30.0] };
        assert_eq!(r.nearest(13.4, 45.9), Some(10.0));
        assert_eq!(r.bilinear(13.25, 45.75), Some(15.0));
        assert_eq!(r.nearest(12.9, 46.0), None);
    }

    #[test]
    fn shade_faces_the_sun() {
        // Piano che sale verso est: il versante guarda a ovest, verso il sole (da nord-ovest),
        // quindi è più illuminato del piano.
        let w = 3;
        let data: Vec<f32> = (0..9).map(|k| (k % w) as f32 * 50.0).collect();
        let dem = Raster { lon0: 13.0, lat0: 46.0, step: 0.001, w, h: 3, data };
        let (slope, shade) = slope_shade(&dem);
        assert!(slope.data[4] > 10.0);
        assert!(shade.data[4] > flat_shade());
    }
}
