//! Stato dell'app indipendente dal browser (testabile in nativo):
//! camera, livello di dettaglio, lenti, colori, lingua, ricerca.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};
use std::ops::Range;

use cumbinin_core::color::*;
use cumbinin_core::hex::{Hex, HexMap, Layout};
use cumbinin_core::model::*;

use crate::fmt;
use crate::i18n::{fill, Lang, T};
use crate::theme::{MapStyle, Theme};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lens {
    Price,
    /// Quanti m² compra o affitta il budget scelto.
    Budget,
    /// Rendimento lordo dell'affitto: canone annuo ÷ prezzo.
    Yield,
    Age,
    Recent,
    /// Volumi di compravendita: compravendite ogni 100 abitazioni, per comune e anno.
    Sales,
}

impl Lens {
    /// Nell'ordine dei pulsanti e dei tasti 1–6: prima le lenti di compra / affitta.
    pub const ALL: [Lens; 6] = [Lens::Price, Lens::Budget, Lens::Yield, Lens::Age, Lens::Recent, Lens::Sales];

    /// Nome nei link (`#lente=age`) e negli attributi `data-lens`.
    pub fn code(self) -> &'static str {
        ["price", "budget", "yield", "age", "recent", "sales"][self as usize]
    }

    pub fn from_code(s: &str) -> Option<Lens> {
        Lens::ALL.into_iter().find(|l| l.code() == s)
    }

    /// Lenti dei dati OMI: seguono la tipologia e i semestri. Con le altre il menu è disattivato.
    pub fn uses_tip(self) -> bool {
        matches!(self, Lens::Price | Lens::Yield | Lens::Budget)
    }

    /// Seguono anche compra / affitta; il rendimento usa entrambi i mercati.
    pub fn uses_market(self) -> bool {
        matches!(self, Lens::Price | Lens::Budget)
    }
}

/// Anno dei dati delle lenti del censimento (epoca, edilizia recente): una sola data, niente storia.
pub const CENSUS_YEAR: u16 = 2011;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub cx: f64,
    pub cy: f64,
    /// Pixel CSS per metro.
    pub scale: f64,
    pub w: f64,
    pub h: f64,
}

impl Camera {
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.cx) * self.scale + self.w / 2.0, self.h / 2.0 - (y - self.cy) * self.scale)
    }

    pub fn to_world(&self, sx: f64, sy: f64) -> (f64, f64) {
        (self.cx + (sx - self.w / 2.0) / self.scale, self.cy - (sy - self.h / 2.0) / self.scale)
    }

    /// Riquadro visibile in coordinate mondo: [minx, miny, maxx, maxy].
    pub fn view_bbox(&self, margin_px: f64) -> [f64; 4] {
        let (x0, y1) = self.to_world(-margin_px, -margin_px);
        let (x1, y0) = self.to_world(self.w + margin_px, self.h + margin_px);
        [x0, y0, x1, y1]
    }
}

pub struct Anim {
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    t0: f64,
    dur: f64,
}

pub struct LevelIdx {
    pub layout: Layout,
    pub map: HexMap<u32>,
    /// Lati di confine comunale (cella, lato).
    pub borders: Vec<(u32, u8)>,
    /// Lati tra zone OMI dominanti diverse.
    pub zone_edges: Vec<(u32, u8)>,
    /// Lati sul bordo esterno dell'area.
    pub outer: Vec<(u32, u8)>,
    /// Celle di nebbia per esagono.
    pub fog_map: HexMap<u32>,
    /// Confini delle terre attorno all'area (Stati e regioni; il mare non ne ha), come
    /// (cella di nebbia, lato): verso l'area, e tra due terre (una volta sola per lato).
    pub frontiers: Vec<(u32, u8)>,
    pub land_frontiers: Vec<(u32, u8)>,
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub label: String,
    pub sub: String,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

struct SearchEntry {
    /// Testo normalizzato in cui cercare.
    key: String,
    /// L'altro nome (italiano o friulano), normalizzato: si cerca anche con quello.
    alt: String,
    rank: u8,
    hit: SearchHit,
}

pub struct State {
    pub ds: Dataset,
    pub idx: Vec<LevelIdx>,
    pub cam: Camera,
    pub lens: Lens,
    /// Sezione: compravendita o affitto.
    pub market: Market,
    pub tip: usize,
    pub sem: usize,
    /// Anno dei volumi di compravendita: indice in `Dataset::ntn_years`.
    pub year: usize,
    pub lang: Lang,
    /// Tavolozza per daltonici.
    pub cvd: bool,
    /// Stile del sito: scuro "Civ" o mappa antica.
    pub theme: Theme,
    /// Navigazione da tastiera: mirino al centro, l'esagono sotto il mirino è evidenziato.
    pub crosshair: bool,
    pub hover: Option<(usize, u32)>,
    /// Punto selezionato (mondo): la cella si ricalcola a ogni livello. Resta evidenziata anche
    /// a pannello chiuso, finché non se ne sceglie un'altra.
    pub selected: Option<(f64, f64)>,
    /// Pannello dei dettagli della cella selezionata aperto.
    pub panel: bool,
    /// Sorpresa (vedi [`State::egg_check`]): punto scelto e cella mostrata per lui, sillabe
    /// trovate prima di questa scelta e con lei.
    egg_seen: Option<(f64, f64)>,
    egg_cell: Option<(usize, u32)>,
    egg_base: usize,
    egg_step: usize,
    pub comune_color: Vec<Rgb>,
    /// Colore di ogni comune come indice in `Palette::civ`: vicini con indici diversi.
    civ_idx: Vec<u8>,
    /// Nomi dei comuni in maiuscolo, per i banner.
    pub comune_upper: Vec<String>,
    /// Nomi delle terre attorno all'area come si scrivono sulla mappa (Stati e regioni in maiuscolo).
    pub neighbour_names: Vec<String>,
    /// Indice colore per cella, per livello: `base * NSHADE + ombreggiatura` (vedi `palette`).
    pub cell_color: Vec<Vec<u16>>,
    /// Come `cell_color`, per le celle di nebbia attorno all'area.
    pub fog_color: Vec<Vec<u16>>,
    pub palette: Vec<String>,
    /// Cresce a ogni `recolor`: invalida la mappa già disegnata.
    pub color_gen: u32,
    pub comune_value: Vec<Option<f32>>,
    /// Dominio log(valore) per mercato e tipologia: (p3, p97).
    price_dom: [Vec<(f32, f32)>; 2],
    /// Dominio del rendimento per tipologia: (p3, p97).
    yield_dom: Vec<(f32, f32)>,
    /// Budget per mercato: € per comprare, € al mese per affittare.
    pub budget: [f32; 2],
    pub anim: Option<Anim>,
    pub min_scale: f64,
    search: Vec<SearchEntry>,
    /// Località in ordine di importanza (città → borghi), per le etichette.
    pub place_order: Vec<u32>,
    /// Comuni in ordine di popolazione decrescente, per i banner.
    pub comune_order: Vec<u16>,
}

pub const RECENT_MAX: f32 = 0.30;
/// Sillabe della sorpresa, nell'ordine (vedi [`State::egg_check`]).
const EGG: [&str; 3] = ["mi", "st", "er"];
/// Confini (m²) delle classi di superficie della lente budget: le stesse dei volumi di
/// compravendita OMI (fino a 50, 50–85, 85–115, 115–145, oltre 145 m²).
pub const AREA_CLASSES: [f32; 4] = [50.0, 85.0, 115.0, 145.0];
/// Budget iniziale: € per comprare, € al mese per affittare.
pub const DEFAULT_BUDGET: [f32; 2] = [100_000.0, 500.0];
/// Passo dei pulsanti − e + accanto al cursore del budget.
pub const BUDGET_STEP: [f32; 2] = [10_000.0, 50.0];
/// Compravendite in un anno rispetto alle abitazioni: fondo scala, uguale per tutti gli anni
/// (in FVG 2016–2025 la mediana dei comuni va dall'1 al 2%, il massimo è 4,4%).
pub const SALES_MAX: f32 = 0.04;
/// Da quanti semestri un valore OMI deve restare identico perché il pannello lo segnali come non recente.
pub const STALE_SEMESTERS: usize = 4;
/// Zoom massimo, in pixel per metro.
pub const MAX_SCALE: f64 = 0.8;
/// Minimappa: compare quando la vista mostra meno di questa parte della regione sul lato più
/// tagliato, cioè circa 2,5 volte più vicino della vista iniziale, su ogni schermo; sparisce sopra
/// `MINIMAP_HIDE`. Lo scarto tra le due soglie evita che lampeggi sul confine.
pub const MINIMAP_SHOW: f64 = 0.45;
pub const MINIMAP_HIDE: f64 = 0.55;
/// Quanto la nebbia attorno all'area sfuma il terreno verso il mare, per distanza.
const FOG_MIX: [f32; 3] = [0.45, 0.62, 0.78];
const PRICE_BUCKETS: usize = 64;
/// Livelli di ombreggiatura del rilievo per ogni colore della tavolozza.
pub const NSHADE: usize = 9;
const FLAT_SHADE: usize = NSHADE / 2;

/// Fascia di ombreggiatura (0..NSHADE) dall'illuminazione della cella (% rispetto al piano).
fn shade_bucket(light: i8) -> usize {
    (light as i32 + 45).div_euclid(10).clamp(0, NSHADE as i32 - 1) as usize
}

fn shaded(c: Rgb, step: f32, shadow: Rgb) -> Rgb {
    if step < 0.0 {
        c.mix(shadow, -step)
    } else {
        c.lighten(step * 0.7)
    }
}

impl State {
    pub fn new(ds: Dataset, w: f64, h: f64) -> State {
        let idx: Vec<LevelIdx> = ds.levels.iter().map(|l| build_level_idx(l, ds.origin, &ds.neighbours)).collect();
        let mut place_order: Vec<u32> = (0..ds.places.len() as u32).collect();
        place_order.sort_by_key(|&i| ds.places[i as usize].kind);
        let mut comune_order: Vec<u16> = (0..ds.comuni.len() as u16).collect();
        comune_order.sort_by_key(|&i| Reverse(ds.comuni[i as usize].pop21));
        let mut st = State {
            cam: Camera { cx: 0.0, cy: 0.0, scale: 0.01, w, h },
            lens: Lens::Price,
            market: Market::Sale,
            tip: 0,
            sem: ds.semesters.len().saturating_sub(1),
            year: ds.ntn_years.len().saturating_sub(1),
            lang: Lang::It,
            cvd: false,
            theme: Theme::Civ,
            crosshair: false,
            hover: None,
            selected: None,
            panel: false,
            egg_seen: None,
            egg_cell: None,
            egg_base: 0,
            egg_step: 0,
            comune_color: Vec::new(),
            civ_idx: color_comuni(&ds, idx.last()),
            comune_upper: Vec::new(),
            neighbour_names: Vec::new(),
            cell_color: Vec::new(),
            fog_color: Vec::new(),
            palette: Vec::new(),
            color_gen: 0,
            comune_value: Vec::new(),
            price_dom: Market::ALL.map(|m| (0..ds.tipologie.len()).map(|t| price_domain(&ds, m, t)).collect()),
            yield_dom: (0..ds.tipologie.len()).map(|t| yield_domain(&ds, t)).collect(),
            budget: DEFAULT_BUDGET,
            anim: None,
            min_scale: 0.002,
            search: Vec::new(),
            place_order,
            comune_order,
            idx,
            ds,
        };
        st.refresh_names();
        st.fit_home();
        st.recolor();
        st
    }

    pub fn t(&self) -> &'static T {
        self.lang.t()
    }

    pub fn pal(&self) -> &'static Palette {
        match (self.theme, self.cvd) {
            (Theme::Civ, false) => &STANDARD,
            (Theme::Civ, true) => &COLORBLIND,
            (Theme::Antica, false) => &ANTICA,
            (Theme::Antica, true) => &ANTICA_CB,
        }
    }

    pub fn style(&self) -> &'static MapStyle {
        self.theme.style()
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if self.lang != lang {
            self.lang = lang;
            self.refresh_names();
        }
    }

    /// Banner e ricerca nella lingua corrente.
    fn refresh_names(&mut self) {
        self.comune_upper = (0..self.ds.comuni.len()).map(|ci| self.comune_name(ci).to_uppercase()).collect();
        self.neighbour_names = self
            .ds
            .neighbours
            .iter()
            .map(|n| {
                let name = self.lang.land_name(&n.code).unwrap_or(&n.name);
                if n.realm == Realm::Sea { name.to_string() } else { name.to_uppercase() }
            })
            .collect();
        self.search = self.build_search();
    }

    /// Nome del comune nella lingua corrente: in friulano se esiste, altrimenti quello ufficiale.
    pub fn comune_name(&self, ci: usize) -> &str {
        let c = &self.ds.comuni[ci];
        match (self.lang, &c.name_fur) {
            (Lang::Fur, Some(f)) => f,
            _ => &c.name,
        }
    }

    /// Nome della località nella lingua corrente (vedi [`State::comune_name`]).
    pub fn place_name(&self, pi: usize) -> &str {
        let p = &self.ds.places[pi];
        match (self.lang, &p.name_fur) {
            (Lang::Fur, Some(f)) => f,
            _ => &p.name,
        }
    }

    pub fn set_cvd(&mut self, on: bool) {
        if self.cvd != on {
            self.cvd = on;
            self.recolor();
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            self.recolor();
        }
    }

    // ------------------------------------------------------------ camera

    pub fn home_camera(&self) -> (f64, f64, f64) {
        let b = self.ds.bbox;
        let (bw, bh) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
        let scale = ((self.cam.w - 40.0) / bw).min((self.cam.h - 120.0) / bh) * 0.96;
        ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0, scale.max(1e-4))
    }

    pub fn fit_home(&mut self) {
        let (cx, cy, s) = self.home_camera();
        self.min_scale = s * 0.6;
        self.cam.cx = cx;
        self.cam.cy = cy;
        self.cam.scale = s;
    }

    /// Nuove dimensioni della vista; se la camera era sulla vista iniziale la riadatta
    /// (rotazione del telefono prima di toccare la mappa).
    pub fn resize(&mut self, w: f64, h: f64) {
        let (x, y, s) = self.home_camera();
        let at_home = (self.cam.cx - x).abs() < 1.0 && (self.cam.cy - y).abs() < 1.0 && (self.cam.scale / s - 1.0).abs() < 1e-9;
        self.cam.w = w;
        self.cam.h = h;
        if at_home {
            self.fit_home();
        } else {
            self.min_scale = self.home_camera().2 * 0.6;
        }
    }

    pub fn zoom_at(&mut self, sx: f64, sy: f64, factor: f64) {
        self.anim = None;
        let (wx, wy) = self.cam.to_world(sx, sy);
        self.cam.scale = (self.cam.scale * factor).clamp(self.min_scale, MAX_SCALE);
        self.cam.cx = wx - (sx - self.cam.w / 2.0) / self.cam.scale;
        self.cam.cy = wy + (sy - self.cam.h / 2.0) / self.cam.scale;
        self.clamp_center();
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.anim = None;
        self.cam.cx -= dx / self.cam.scale;
        self.cam.cy += dy / self.cam.scale;
        self.clamp_center();
    }

    /// Centra la vista in (`x`, `y`) senza cambiare lo zoom (trascinando sulla minimappa).
    pub fn center_on(&mut self, x: f64, y: f64) {
        self.anim = None;
        self.cam.cx = x;
        self.cam.cy = y;
        self.clamp_center();
    }

    /// Quanta parte della regione sta nella vista, sul lato più tagliato: circa 1 nella vista
    /// iniziale (che la adatta a uno dei due lati), 0,1 quando su quel lato se ne vede un decimo.
    /// Sull'altro lato lo schermo può avere spazio vuoto (largo sul computer, alto sul telefono).
    pub fn view_fraction(&self) -> f64 {
        let (b, v) = (self.ds.bbox, self.cam.view_bbox(0.0));
        ((v[2] - v[0]) / (b[2] - b[0]).max(1.0)).min((v[3] - v[1]) / (b[3] - b[1]).max(1.0))
    }

    /// Se mostrare la minimappa, sapendo se era già mostrata (vedi `MINIMAP_SHOW`).
    pub fn minimap_visible(&self, was: bool) -> bool {
        self.view_fraction() < if was { MINIMAP_HIDE } else { MINIMAP_SHOW }
    }

    fn clamp_center(&mut self) {
        let b = self.ds.bbox;
        self.cam.cx = self.cam.cx.clamp(b[0], b[2]);
        self.cam.cy = self.cam.cy.clamp(b[1], b[3]);
    }

    pub fn fly_to(&mut self, x: f64, y: f64, scale: f64, now: f64) {
        let to = (x, y, scale.clamp(self.min_scale, MAX_SCALE));
        self.anim = Some(Anim { from: (self.cam.cx, self.cam.cy, self.cam.scale), to, t0: now, dur: 750.0 });
    }

    /// Zoom sul centro (tasti e pulsanti): con un volo in corso parte dalla sua meta,
    /// così pressioni ripetute si sommano.
    pub fn zoom_step(&mut self, factor: f64, now: f64) {
        let (x, y, s) = self.anim.as_ref().map_or((self.cam.cx, self.cam.cy, self.cam.scale), |a| a.to);
        self.fly_to(x, y, s * factor, now);
    }

    /// Spostamento da tastiera: un volo in corso non si interrompe, si sposta con la vista.
    pub fn nudge(&mut self, dx: f64, dy: f64) {
        match self.anim.as_mut() {
            Some(a) => {
                let (wx, wy) = (dx / a.to.2, dy / a.to.2);
                for p in [&mut a.from, &mut a.to] {
                    p.0 -= wx;
                    p.1 += wy;
                }
            }
            None => self.pan(dx, dy),
        }
    }

    /// Avanza l'animazione; `true` se è ancora in corso.
    pub fn step_anim(&mut self, now: f64) -> bool {
        let Some(a) = &self.anim else { return false };
        let t = ((now - a.t0) / a.dur).clamp(0.0, 1.0);
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        let ls = a.from.2.ln() + (a.to.2.ln() - a.from.2.ln()) * e;
        self.cam.cx = a.from.0 + (a.to.0 - a.from.0) * e;
        self.cam.cy = a.from.1 + (a.to.1 - a.from.1) * e;
        self.cam.scale = ls.exp();
        if t >= 1.0 {
            self.anim = None;
            false
        } else {
            true
        }
    }

    /// Livello più fine con esagoni di almeno 8 px di raggio.
    pub fn level(&self) -> usize {
        self.ds.levels.iter().rposition(|l| l.size * self.cam.scale >= 8.0).unwrap_or(0)
    }

    /// Cella del livello corrente nel punto `(x, y)` del mondo: (livello, indice).
    pub fn cell_at(&self, x: f64, y: f64) -> Option<(usize, u32)> {
        let l = self.level();
        let li = self.idx.get(l)?;
        li.map.get(&li.layout.hex_at(x, y)).map(|&i| (l, i))
    }

    /// Cella sotto il punto `(sx, sy)` dello schermo.
    pub fn hit(&self, sx: f64, sy: f64) -> Option<(usize, u32)> {
        let (x, y) = self.cam.to_world(sx, sy);
        self.cell_at(x, y)
    }

    /// Seleziona il punto `(x, y)` del mondo e apre il pannello, se cade su una cella;
    /// altrimenti chiude solo il pannello e la selezione precedente resta.
    pub fn select(&mut self, x: f64, y: f64) {
        self.panel = self.cell_at(x, y).is_some();
        if self.panel {
            self.selected = Some((x, y));
        }
    }

    /// Sorpresa: esagoni scelti uno dopo l'altro con i nomi che iniziano, in quest'ordine, per
    /// "mi", "st" ed "er" (mi-st-er). Va chiamata a ogni frame: `true` quando la terza completa
    /// la parola. Conta il nome nel titolo del pannello, nella lingua corrente o quello ufficiale.
    /// Per lo stesso punto scelto la cella mostrata cambia con lo zoom (dopo una ricerca la
    /// camera vola dentro passando per i livelli più radi): ogni volta si rifà il conto da
    /// prima della scelta, così vale il titolo che si vede.
    pub fn egg_check(&mut self) -> bool {
        let sel = self.selected.filter(|_| self.panel);
        if sel != self.egg_seen {
            (self.egg_seen, self.egg_cell, self.egg_base) = (sel, None, self.egg_step);
        }
        let cell = sel.and(self.selected_cell());
        if cell == self.egg_cell {
            return false;
        }
        self.egg_cell = cell;
        let Some((l, i)) = cell else { return false };
        let c = self.cell(l, i);
        let names = match c.place {
            Some(p) => [self.place_name(p as usize), &self.ds.places[p as usize].name],
            None => [self.comune_name(c.comune as usize), &self.ds.comuni[c.comune as usize].name],
        };
        let starts = |k: usize| names.iter().any(|n| n.to_lowercase().starts_with(EGG[k]));
        self.egg_step = if starts(self.egg_base) { self.egg_base + 1 } else { usize::from(starts(0)) };
        if self.egg_step < EGG.len() {
            return false;
        }
        // Fatta: si riparte da zero, anche se lo zoom mostra un'altra cella per lo stesso punto.
        (self.egg_base, self.egg_step) = (0, 0);
        true
    }

    pub fn selected_cell(&self) -> Option<(usize, u32)> {
        self.selected.and_then(|(x, y)| self.cell_at(x, y))
    }

    pub fn cell(&self, level: usize, i: u32) -> &Cell {
        &self.ds.levels[level].cells[i as usize]
    }

    /// Celle e celle di nebbia del livello nelle righe di esagoni che toccano `vb`
    /// (sono ordinate per riga).
    pub fn row_ranges(&self, level: usize, vb: [f64; 4]) -> (Range<usize>, Range<usize>) {
        let lay = self.idx[level].layout;
        let row = |y: f64| ((y - lay.origin[1]) / (1.5 * lay.size)) as i32;
        let (r0, r1) = (row(vb[1]) - 1, row(vb[3]) + 1);
        let l = &self.ds.levels[level];
        (
            l.cells.partition_point(|c| c.r < r0)..l.cells.partition_point(|c| c.r <= r1),
            l.fog.partition_point(|c| c.r < r0)..l.fog.partition_point(|c| c.r <= r1),
        )
    }

    // ------------------------------------------------------------ lenti e colori

    pub fn set_lens(&mut self, lens: Lens) {
        if self.lens != lens {
            self.lens = lens;
            // Quanti m² di box: non ha senso, il budget torna alle abitazioni.
            if !self.tip_allowed(self.tip) {
                self.tip = 0;
            }
            self.recolor();
        }
    }

    /// Tipologia sceglibile con la lente corrente: col budget solo le abitazioni.
    pub fn tip_allowed(&self, tip: usize) -> bool {
        self.ds.tipologie.get(tip).is_some_and(|t| self.lens != Lens::Budget || !t.is_parking())
    }

    pub fn set_market(&mut self, market: Market) {
        if self.market != market {
            self.market = market;
            self.recolor();
        }
    }

    pub fn set_tip(&mut self, tip: usize) {
        if self.tip_allowed(tip) && tip != self.tip {
            self.tip = tip;
            self.recolor();
        }
    }

    pub fn set_sem(&mut self, sem: usize) {
        if sem < self.ds.semesters.len() && sem != self.sem {
            self.sem = sem;
            self.recolor();
        }
    }

    pub fn set_year(&mut self, year: usize) {
        if year < self.ds.ntn_years.len() && year != self.year {
            self.year = year;
            self.recolor();
        }
    }

    /// Passi della linea del tempo per la lente corrente: semestri OMI, anni delle compravendite,
    /// una sola data per il censimento.
    pub fn time_len(&self) -> usize {
        match self.lens {
            Lens::Price | Lens::Yield | Lens::Budget => self.ds.semesters.len(),
            Lens::Sales => self.ds.ntn_years.len(),
            Lens::Age | Lens::Recent => 1,
        }
    }

    pub fn time_index(&self) -> usize {
        match self.lens {
            Lens::Price | Lens::Yield | Lens::Budget => self.sem,
            Lens::Sales => self.year,
            Lens::Age | Lens::Recent => 0,
        }
    }

    pub fn set_time(&mut self, i: usize) {
        match self.lens {
            Lens::Price | Lens::Yield | Lens::Budget => self.set_sem(i),
            Lens::Sales => self.set_year(i),
            Lens::Age | Lens::Recent => {}
        }
    }

    /// Passo precedente (`-1`) o successivo (`+1`) sulla linea del tempo, fermandosi agli estremi.
    pub fn step_time(&mut self, d: i32) {
        let i = (self.time_index() as i32 + d).clamp(0, self.time_len().saturating_sub(1) as i32);
        self.set_time(i as usize);
    }

    /// Tipologia successiva tra quelle sceglibili, ricominciando dalla prima.
    pub fn next_tip(&mut self) {
        let n = self.ds.tipologie.len();
        if let Some(t) = (1..n).map(|d| (self.tip + d) % n).find(|&t| self.tip_allowed(t)) {
            self.set_tip(t);
        }
    }

    /// Budget del mercato corrente (€, o € al mese per l'affitto).
    pub fn set_budget(&mut self, market: Market, v: f32) {
        if v > 0.0 && v.is_finite() && self.budget[market as usize] != v {
            self.budget[market as usize] = v;
            if self.lens == Lens::Budget {
                self.recolor();
            }
        }
    }

    /// Budget del mercato corrente più o meno un passo, dentro la scala del cursore.
    pub fn step_budget(&mut self, dir: f32) {
        let m = self.market;
        let steps = budget_steps(m);
        let v = (self.budget[m as usize] + dir * BUDGET_STEP[m as usize]).clamp(steps[0], steps[steps.len() - 1]);
        self.set_budget(m, v);
    }

    /// Budget come si scrive: "150.000 €" o "700 € al mese".
    pub fn budget_text(&self) -> String {
        fill(self.t().budget_money[self.market as usize], &[&fmt::int(self.budget[self.market as usize] as f64)])
    }

    /// Scala dei valori del mercato e della tipologia correnti: log(€/m²) agli estremi.
    pub fn price_scale(&self) -> (f32, f32) {
        self.price_dom[self.market as usize].get(self.tip).copied().unwrap_or(default_domain(self.market))
    }

    /// Valore €/m² come si scrive: intero per la compravendita, un decimale per l'affitto mensile.
    pub fn fmt_value(&self, v: f32) -> String {
        match self.market {
            Market::Sale => fmt::int(v as f64),
            Market::Rent => fmt::dec1(v as f64),
        }
    }

    /// Valore della cella per il mercato, la tipologia e il semestre correnti.
    pub fn cell_value(&self, c: &Cell) -> Option<PriceView> {
        c.value(&self.ds, self.market, self.tip, self.sem)
    }

    /// Rendimento lordo della cella: affitto di un anno ÷ prezzo, tipologia e semestre correnti.
    pub fn cell_yield(&self, c: &Cell) -> Option<f32> {
        let sale = c.value(&self.ds, Market::Sale, self.tip, self.sem)?;
        let rent = c.value(&self.ds, Market::Rent, self.tip, self.sem)?;
        Some(rent.mid * 12.0 / sale.mid)
    }

    /// m² (minimo, medio, massimo) che il budget compra o affitta nella cella.
    pub fn cell_area(&self, c: &Cell) -> Option<(f32, f32, f32)> {
        let p = self.cell_value(c)?;
        let b = self.budget[self.market as usize];
        Some((b / p.max, b / p.mid, b / p.min))
    }

    pub fn yield_scale(&self) -> (f32, f32) {
        self.yield_dom.get(self.tip).copied().unwrap_or(DEFAULT_YIELD)
    }

    fn yield_t(&self, y: f32) -> f32 {
        let (lo, hi) = self.yield_scale();
        ((y - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0)
    }

    pub fn yield_color(&self, y: f32) -> Rgb {
        ramp(self.pal().rent_yield, self.yield_t(y))
    }

    pub fn area_color(&self, m2: f32) -> Rgb {
        self.pal().budget[area_class(m2)]
    }

    /// Numero da scrivere su un esagono abitato visto da vicino, con il colore su cui sta (per
    /// scegliere l'inchiostro): il €/m², il rendimento, i m² del budget, la quota di compravendite
    /// del comune. Le lenti del censimento non hanno numeri sugli esagoni.
    pub fn cell_number(&self, c: &Cell) -> Option<(String, Rgb)> {
        match self.lens {
            Lens::Price => self.cell_value(c).map(|p| (self.fmt_value(p.mid), self.price_color(p.mid))),
            Lens::Yield => self.cell_yield(c).map(|y| (fmt::pct1(y as f64), self.yield_color(y))),
            Lens::Budget => self.cell_area(c).map(|a| (fmt::int(a.1 as f64), self.area_color(a.1))),
            Lens::Sales => self.sales_rate(c.comune as usize).map(|r| (fmt::pct1(r as f64), ramp(self.pal().sales, (r / SALES_MAX).clamp(0.0, 1.0)))),
            Lens::Age | Lens::Recent => None,
        }
    }

    /// Posizione 0..1 di un valore €/m² nella scala.
    fn price_t(&self, v: f32) -> f32 {
        let (lo, hi) = self.price_scale();
        ((v.max(1.0).ln() - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0)
    }

    pub fn price_color(&self, v: f32) -> Rgb {
        ramp(self.pal().price, self.price_t(v))
    }

    /// Valore normalizzato 0..1 (o categoria per l'età) per una cella.
    fn cell_t(&self, c: &Cell) -> Option<f32> {
        match self.lens {
            Lens::Price => Some(self.price_t(self.cell_value(c)?.mid)),
            Lens::Yield => self.cell_yield(c).map(|y| self.yield_t(y)),
            Lens::Budget => self.cell_area(c).map(|a| area_class(a.1) as f32),
            Lens::Age => c.stats.as_ref()?.median_age_class().map(|k| k as f32),
            Lens::Recent => c.stats.as_ref()?.share_recent().map(|s| (s / RECENT_MAX).clamp(0.0, 1.0)),
            // Dato del comune: lo stesso colore su tutti i suoi esagoni abitati.
            Lens::Sales => self.sales_rate(c.comune as usize).map(|r| (r / SALES_MAX).clamp(0.0, 1.0)),
        }
    }

    /// Compravendite di abitazioni del comune nell'anno scelto, in rapporto alle abitazioni 2021.
    /// `None` nel catasto tavolare, dove l'OMI non le conta.
    pub fn sales_rate(&self, ci: usize) -> Option<f32> {
        let c = self.ds.comuni.get(ci)?;
        let ntn = c.ntn.get(self.year).copied().flatten()?;
        (c.abi21 > 0).then(|| ntn / c.abi21 as f32)
    }

    pub fn recolor(&mut self) {
        let pal = self.pal();
        // Rampe continue in PRICE_BUCKETS tinte; epoca e classi di superficie sono categorie.
        let buckets = |r: &[Rgb]| (0..PRICE_BUCKETS).map(|i| ramp(r, i as f32 / (PRICE_BUCKETS - 1) as f32)).collect();
        let stops: Vec<Rgb> = match self.lens {
            Lens::Price => buckets(pal.price),
            Lens::Yield => buckets(pal.rent_yield),
            Lens::Budget => pal.budget.to_vec(),
            Lens::Age => pal.age.to_vec(),
            Lens::Recent => buckets(pal.recent),
            Lens::Sales => buckets(pal.sales),
        };
        let n = stops.len();
        // Tavolozza: [colori della lente, nessun dato, terreni, terreni nella nebbia × 3] × ombreggiatura.
        // I dati sono piatti (un valore, un colore); il rilievo ombreggia solo il terreno, acqua esclusa.
        let water = Relief::Water as usize;
        let mut base: Vec<(Rgb, f32)> = stops.iter().map(|&c| (c, 0.0)).collect();
        base.push((pal.nodata, 0.0));
        base.extend(pal.terrain.iter().enumerate().map(|(i, &c)| (c, if i == water { 0.0 } else { 1.0 })));
        for mix in FOG_MIX {
            base.extend(pal.terrain.iter().enumerate().map(|(i, &c)| (c.mix(pal.backdrop, mix), if i == water { 0.0 } else { 0.6 })));
        }
        self.palette = base
            .iter()
            .flat_map(|&(c, k)| (0..NSHADE).map(move |b| shaded(c, (b as f32 - FLAT_SHADE as f32) * 0.1 * k, pal.shadow).css()))
            .collect();

        let code = |base: usize, shade: usize| (base * NSHADE + shade) as u16;
        // Terreno: colore (dopo quelli della lente e "nessun dato") e ombreggiatura; l'acqua è piatta.
        let terrain = |g: &Ground| {
            let r = g.relief();
            (n + 1 + r as usize, if r == Relief::Water { FLAT_SHADE } else { shade_bucket(g.light) })
        };
        let cell_color = self
            .ds
            .levels
            .iter()
            .map(|l| {
                l.cells
                    .iter()
                    .map(|c| {
                        if !c.inhabited() {
                            // Nebbia di guerra: si vede solo il terreno.
                            let (b, k) = terrain(&c.ground);
                            return code(b, k);
                        }
                        let b = match self.cell_t(c) {
                            Some(t) if matches!(self.lens, Lens::Age | Lens::Budget) => (t as usize).min(n - 1),
                            Some(t) => ((t * (n - 1) as f32).round() as usize).min(n - 1),
                            None => n,
                        };
                        code(b, shade_bucket(c.ground.light))
                    })
                    .collect()
            })
            .collect();
        let nt = pal.terrain.len();
        self.fog_color = self
            .ds
            .levels
            .iter()
            .map(|l| {
                l.fog
                    .iter()
                    .map(|f| {
                        let (b, k) = terrain(&f.ground);
                        code(b + nt * (1 + f.fade.min(2) as usize), k)
                    })
                    .collect()
            })
            .collect();
        self.cell_color = cell_color;
        self.comune_color = self.civ_idx.iter().map(|&k| pal.civ[k as usize]).collect();
        self.color_gen = self.color_gen.wrapping_add(1);
        self.comune_value = self.compute_comune_values();
    }

    /// Valore del comune per il banner (prezzo medio, rendimento, m² del budget, classe d'epoca
    /// mediana, quota recente, compravendite sulle abitazioni).
    fn compute_comune_values(&self) -> Vec<Option<f32>> {
        let n = self.ds.comuni.len();
        let Some(level) = self.ds.levels.last() else { return vec![None; n] };
        let mut num = vec![0.0f64; n];
        let mut den = vec![0.0f64; n];
        let mut ages = vec![[0.0f32; 9]; n];
        for c in &level.cells {
            let ci = c.comune as usize;
            let Some(s) = &c.stats else { continue };
            let w = s.edi21.max(0.0) as f64;
            match self.lens {
                Lens::Price | Lens::Budget => {
                    if let Some(pv) = self.cell_value(c) {
                        num[ci] += w * pv.mid as f64;
                        den[ci] += w;
                    }
                }
                // Affitto annuo medio ÷ prezzo medio, sulle celle che hanno entrambi.
                Lens::Yield => {
                    if let (Some(sale), Some(rent)) = (c.value(&self.ds, Market::Sale, self.tip, self.sem), c.value(&self.ds, Market::Rent, self.tip, self.sem)) {
                        num[ci] += w * rent.mid as f64 * 12.0;
                        den[ci] += w * sale.mid as f64;
                    }
                }
                Lens::Age | Lens::Recent => ages[ci].iter_mut().zip(&s.age).for_each(|(a, v)| *a += v),
                Lens::Sales => {}
            }
        }
        (0..n)
            .map(|ci| match self.lens {
                Lens::Price | Lens::Yield => (den[ci] > 0.0).then(|| (num[ci] / den[ci]) as f32),
                Lens::Budget => (num[ci] > 0.0).then(|| self.budget[self.market as usize] * (den[ci] / num[ci]) as f32),
                Lens::Age => median_class(&ages[ci]).map(|k| k as f32),
                Lens::Recent => {
                    let t: f32 = ages[ci].iter().sum();
                    (t > 0.0).then(|| (ages[ci][7] + ages[ci][8]) / t)
                }
                Lens::Sales => self.sales_rate(ci),
            })
            .collect()
    }

    pub fn comune_value_text(&self, ci: usize) -> String {
        match (self.lens, self.comune_value.get(ci).copied().flatten()) {
            (_, None) => "—".into(),
            (Lens::Price, Some(v)) => self.fmt_value(v),
            (Lens::Yield, Some(v)) => fmt::pct1(v as f64),
            (Lens::Budget, Some(v)) => format!("{} m²", fmt::int(v as f64)),
            (Lens::Age, Some(v)) => AGE_SHORT[(v as usize).min(8)].to_string(),
            (Lens::Recent, Some(v)) => fmt::pct(v as f64),
            (Lens::Sales, Some(v)) => fmt::pct1(v as f64),
        }
    }

    pub fn comune_value_color(&self, ci: usize) -> Rgb {
        match (self.lens, self.comune_value.get(ci).copied().flatten()) {
            (_, None) => self.pal().nodata,
            (Lens::Price, Some(v)) => self.price_color(v),
            (Lens::Yield, Some(v)) => self.yield_color(v),
            (Lens::Budget, Some(v)) => self.area_color(v),
            (Lens::Age, Some(v)) => self.pal().age[(v as usize).min(8)],
            (Lens::Recent, Some(v)) => ramp(self.pal().recent, v / RECENT_MAX),
            (Lens::Sales, Some(v)) => ramp(self.pal().sales, v / SALES_MAX),
        }
    }

    /// Semestre corrente, "2026/1".
    pub fn sem_label(&self) -> String {
        self.ds.semesters.get(self.sem).map(|s| format_semester(*s)).unwrap_or_else(|| "—".into())
    }

    /// Anno delle compravendite scelto, "2025".
    pub fn year_label(&self) -> String {
        self.ds.ntn_years.get(self.year).map(|y| y.to_string()).unwrap_or_else(|| "—".into())
    }

    /// La linea del tempo si muove solo se la lente corrente ha una storia (semestri OMI, anni NTN).
    pub fn has_history(&self) -> bool {
        self.time_len() > 1
    }

    /// Periodo sulla linea del tempo: semestre, anno delle compravendite o anno del censimento.
    pub fn time_label(&self) -> String {
        match self.lens {
            Lens::Price | Lens::Yield | Lens::Budget => self.sem_label(),
            Lens::Sales => self.year_label(),
            Lens::Age | Lens::Recent => CENSUS_YEAR.to_string(),
        }
    }

    /// Serie storica (min, medio, max) della cella per il mercato e la tipologia correnti.
    pub fn price_series(&self, level: usize, i: u32) -> Vec<Option<(f32, f32, f32)>> {
        let c = self.cell(level, i);
        (0..self.ds.semesters.len())
            .map(|s| c.value(&self.ds, self.market, self.tip, s).map(|p| (p.min, p.mid, p.max)))
            .collect()
    }

    // ------------------------------------------------------------ ricerca

    fn build_search(&self) -> Vec<SearchEntry> {
        let t = self.t();
        let fine = self.ds.levels.last().map(|l| l.size).unwrap_or(200.0);
        let scale_for = |hex_m: f64| 26.0 / hex_m;
        let mut out = Vec::new();
        // Mostrato un nome, si cerca anche con l'altro; se differisce, il nome ufficiale va nel sottotitolo.
        let other = |shown: &str, name: &str, fur: &Option<String>| fold(if shown == name { fur.as_deref().unwrap_or("") } else { name });
        let with_official = |sub: String, shown: &str, name: &str| if shown == name { sub } else { format!("{sub} · {name}") };
        for (ci, c) in self.ds.comuni.iter().enumerate() {
            let name = self.comune_name(ci);
            out.push(SearchEntry {
                key: fold(name),
                alt: other(name, &c.name, &c.name_fur),
                rank: 0,
                hit: SearchHit {
                    label: name.into(),
                    sub: with_official(t.comune.into(), name, &c.name),
                    x: c.label[0],
                    y: c.label[1],
                    scale: scale_for(500.0),
                },
            });
        }
        for (pi, p) in self.ds.places.iter().enumerate() {
            let name = self.place_name(pi);
            let sub = if self.ds.comuni[p.comune as usize].name == p.name {
                t.s_capoluogo.into()
            } else {
                fill(t.s_locality, &[self.comune_name(p.comune as usize)])
            };
            out.push(SearchEntry {
                key: fold(name),
                alt: other(name, &p.name, &p.name_fur),
                rank: 1 + p.kind,
                hit: SearchHit { label: name.into(), sub: with_official(sub, name, &p.name), x: p.x, y: p.y, scale: scale_for(fine) },
            });
        }
        // Zone OMI: al baricentro (pesato per edifici) delle celle fini in cui prevalgono.
        let mut acc = vec![(0.0f64, 0.0f64, 0.0f64); self.ds.zones.len()];
        if let (Some(level), Some(li)) = (self.ds.levels.last(), self.idx.last()) {
            for c in &level.cells {
                if let Some(z) = c.dominant_zone() {
                    let w = c.stats.as_ref().map(|s| s.edi21 as f64).unwrap_or(0.0) + 1e-3;
                    let (x, y) = li.layout.center(c.hex());
                    let e = &mut acc[z as usize];
                    e.0 += w * x;
                    e.1 += w * y;
                    e.2 += w;
                }
            }
        }
        for (z, (x, y, w)) in self.ds.zones.iter().zip(acc) {
            if w <= 0.0 {
                continue;
            }
            let c = &self.ds.comuni[z.comune as usize];
            out.push(SearchEntry {
                key: fold(&format!("{} {} {} {}", z.code, z.descr, c.name, c.name_fur.as_deref().unwrap_or(""))),
                alt: String::new(),
                rank: 9,
                hit: SearchHit {
                    label: fill(t.s_zone, &[self.comune_name(z.comune as usize), &z.code]),
                    sub: titlecase(&z.descr),
                    x: x / w,
                    y: y / w,
                    scale: scale_for(fine * 1.6),
                },
            });
        }
        out
    }

    pub fn search(&self, q: &str, limit: usize) -> Vec<SearchHit> {
        let q = fold(q.trim());
        if q.chars().count() < 2 {
            return Vec::new();
        }
        let mut hits: Vec<(u8, u8, usize, &SearchHit)> = self
            .search
            .iter()
            .filter_map(|e| {
                let label = fold(&e.hit.label);
                let word = |s: &str| s.split([' ', '-', '\'']).any(|w| w.starts_with(&q));
                let m = if label.starts_with(&q) || (!e.alt.is_empty() && e.alt.starts_with(&q)) {
                    0
                } else if word(&label) || word(&e.alt) {
                    1
                } else if e.key.contains(&q) {
                    2
                } else {
                    return None;
                };
                Some((m, e.rank, e.hit.label.len(), &e.hit))
            })
            .collect();
        hits.sort_by_key(|h| (h.0, h.1, h.2));
        let mut seen = HashSet::new();
        hits.into_iter().map(|h| h.3).filter(|h| seen.insert((&h.label, &h.sub))).take(limit).cloned().collect()
    }
}

fn build_level_idx(l: &Level, origin: [f64; 2], neighbours: &[Neighbour]) -> LevelIdx {
    let layout = Layout::new(l.size, origin);
    let map: HexMap<u32> = l.cells.iter().enumerate().map(|(i, c)| (c.hex(), i as u32)).collect();
    let mut borders = Vec::new();
    let mut zone_edges = Vec::new();
    let mut outer = Vec::new();
    for (i, c) in l.cells.iter().enumerate() {
        for e in 0..6u8 {
            match map.get(&c.hex().edge_neighbor(e as usize)) {
                None => {
                    borders.push((i as u32, e));
                    outer.push((i as u32, e));
                }
                Some(&j) => {
                    let o = &l.cells[j as usize];
                    if o.comune != c.comune {
                        borders.push((i as u32, e));
                    } else if (i as u32) < j {
                        if let (Some(a), Some(b)) = (c.dominant_zone(), o.dominant_zone()) {
                            if a != b {
                                zone_edges.push((i as u32, e));
                            }
                        }
                    }
                }
            }
        }
    }
    // Confini nella nebbia: tra uno Stato o una regione e l'area o un'altra terra; non sulla costa.
    let fog_map: HexMap<u32> = l.fog.iter().enumerate().map(|(i, f)| (Hex::new(f.q, f.r), i as u32)).collect();
    let land = |k: u8| neighbours.get(k as usize).is_some_and(|n| n.realm != Realm::Sea);
    let (mut frontiers, mut land_frontiers) = (Vec::new(), Vec::new());
    for (i, f) in l.fog.iter().enumerate().filter(|(_, f)| land(f.neighbour)) {
        for e in 0..6u8 {
            let h = Hex::new(f.q, f.r).edge_neighbor(e as usize);
            if map.contains_key(&h) {
                frontiers.push((i as u32, e));
            } else if let Some(&j) = fog_map.get(&h) {
                let k = l.fog[j as usize].neighbour;
                if (i as u32) < j && k != f.neighbour && land(k) {
                    land_frontiers.push((i as u32, e));
                }
            }
        }
    }
    LevelIdx { layout, map, borders, zone_edges, outer, fog_map, frontiers, land_frontiers }
}

fn default_domain(market: Market) -> (f32, f32) {
    match market {
        Market::Sale => (500f32.ln(), 2500f32.ln()),
        Market::Rent => (2f32.ln(), 12f32.ln()),
    }
}

/// Valori del cursore del budget, più radi salendo: € per comprare, € al mese per affittare.
pub fn budget_steps(market: Market) -> Vec<f32> {
    let spans: [(f32, f32, f32); 3] = match market {
        Market::Sale => [(50_000.0, 200_000.0, 10_000.0), (200_000.0, 500_000.0, 25_000.0), (500_000.0, 1_000_000.0, 50_000.0)],
        Market::Rent => [(300.0, 1000.0, 50.0), (1000.0, 2000.0, 100.0), (2000.0, 3000.0, 250.0)],
    };
    let mut v: Vec<f32> = spans.iter().flat_map(|&(a, b, step)| (0..((b - a) / step) as usize).map(move |k| a + step * k as f32)).collect();
    v.push(spans[2].1);
    v
}

/// Scala del rendimento se mancano i dati: 3–7%.
const DEFAULT_YIELD: (f32, f32) = (0.03, 0.07);

/// Classe di superficie (indice 0..5 in [`AREA_CLASSES`]) di `m2`.
pub fn area_class(m2: f32) -> usize {
    AREA_CLASSES.partition_point(|&b| m2 >= b)
}

/// Scala del rendimento lordo: affitto di un anno ÷ prezzo, nella stessa zona e semestre.
fn yield_domain(ds: &Dataset, tip: usize) -> (f32, f32) {
    let y = |q: &Quote| (q.lmax > 0.0 && q.mid() > 0.0).then(|| (q.lmin + q.lmax) * 6.0 / q.mid());
    p3_p97(ds, tip, y).map_or(DEFAULT_YIELD, |(lo, hi)| (lo, hi.max(lo + 0.005)))
}

/// Primo semestre da cui la serie (min, medio, max) resta uguale fino a `sel`; i semestri
/// senza dato non interrompono il tratto. `None` se a `sel` non c'è un valore.
pub fn unchanged_since(series: &[Option<(f32, f32, f32)>], sel: usize) -> Option<usize> {
    let cur = (*series.get(sel)?)?;
    let same = |v: (f32, f32, f32)| (v.0 - cur.0).abs() <= cur.0 * 1e-3 && (v.2 - cur.2).abs() <= cur.2 * 1e-3;
    let mut start = sel;
    for s in (0..sel).rev() {
        match series[s] {
            None => continue,
            Some(v) if same(v) => start = s,
            Some(_) => break,
        }
    }
    Some(start)
}

/// Estremi della scala colori (3° e 97° percentile) di un valore calcolato su ogni quotazione
/// della tipologia, in tutti i semestri: lo stesso colore vuol dire lo stesso valore in ogni
/// semestre. `None` con meno di 4 valori.
fn p3_p97(ds: &Dataset, tip: usize, f: impl Fn(&Quote) -> Option<f32>) -> Option<(f32, f32)> {
    let mut v: Vec<f32> = ds.zones.iter().filter_map(|z| z.quotes.get(tip)).flat_map(|s| s.iter().flatten().filter_map(&f)).collect();
    if v.len() < 4 {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let p = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
    Some((p(0.03), p(0.97)))
}

/// Scala dei prezzi: log(€/m²).
fn price_domain(ds: &Dataset, market: Market, tip: usize) -> (f32, f32) {
    let mid = |q: &Quote| q.band(market).map(|(a, b)| (a + b) / 2.0).filter(|m| *m > 0.0);
    p3_p97(ds, tip, mid).map_or(default_domain(market), |(lo, hi)| (lo.ln(), hi.max(lo * 1.5).ln()))
}

/// Colorazione "greedy" dei comuni: vicini con colori diversi, uso bilanciato della palette.
fn color_comuni(ds: &Dataset, idx: Option<&LevelIdx>) -> Vec<u8> {
    let n = ds.comuni.len();
    let mut adj = vec![BTreeSet::new(); n];
    if let (Some(level), Some(li)) = (ds.levels.last(), idx) {
        for &(i, e) in &li.borders {
            let c = &level.cells[i as usize];
            if let Some(&j) = li.map.get(&c.hex().edge_neighbor(e as usize)) {
                let o = level.cells[j as usize].comune as usize;
                adj[c.comune as usize].insert(o);
                adj[o].insert(c.comune as usize);
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| Reverse(adj[i].len()));
    let mut assigned: Vec<Option<usize>> = vec![None; n];
    let mut used = vec![0usize; CIV_COLORS.len()];
    for i in order {
        let taken: HashSet<usize> = adj[i].iter().filter_map(|&j| assigned[j]).collect();
        let k = (0..CIV_COLORS.len())
            .filter(|k| !taken.contains(k))
            .min_by_key(|&k| (used[k], (k + i) % CIV_COLORS.len()))
            .unwrap_or(i % CIV_COLORS.len());
        assigned[i] = Some(k);
        used[k] += 1;
    }
    assigned.into_iter().map(|k| k.unwrap_or(0) as u8).collect()
}

/// Minuscolo senza accenti, per la ricerca.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'č' => 'c',
            'š' => 's',
            'ž' => 'z',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_dataset() -> Dataset {
        let q = Quote { cmin: 800.0, cmax: 1000.0, lmin: 3.0, lmax: 4.0, stato: 0 };
        let stats = CellStats { edi21: 10.0, edi11: 9.0, age: [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0], ..Default::default() };
        let cells = vec![
            Cell { q: 0, r: 0, comune: 0, land: 1.0, place: Some(0), zones: vec![(0, 1.0)], stats: Some(stats.clone()), ground: Ground::default() },
            Cell { q: 1, r: 0, comune: 1, land: 1.0, place: None, zones: vec![(1, 1.0)], stats: None, ground: Ground::default() },
        ];
        Dataset {
            format: FORMAT_VERSION,
            origin: [0.0, 0.0],
            bbox: [-1000.0, -1000.0, 2000.0, 1000.0],
            semesters: vec![20182],
            tipologie: vec![Tipologia { code: 20, name: "Abitazioni civili".into() }],
            comuni: vec![
                Comune { istat: 93037, name: "Sacile".into(), name_fur: Some("Sacîl".into()), label: [0.0, 0.0], pop21: 5000, abi21: 2000, ntn: vec![Some(40.0), Some(58.0)] },
                // Senza compravendite, come i comuni del catasto tavolare.
                Comune { istat: 30129, name: "Udine".into(), name_fur: Some("Udin".into()), label: [866.0, 0.0], pop21: 99000, abi21: 50000, ntn: vec![None, None] },
            ],
            ntn_years: vec![2024, 2025],
            zones: vec![
                OmiZone { comune: 0, code: "D1".into(), fascia: "D".into(), descr: "BORGATE CONURBATE CORNADELLA, RONCHE".into(), quotes: vec![vec![Some(q)]] },
                OmiZone { comune: 1, code: "B1".into(), fascia: "B".into(), descr: "CENTRO".into(), quotes: vec![vec![None]] },
            ],
            places: vec![Place { name: "Cavolano".into(), name_fur: None, kind: 3, x: 0.0, y: 0.0, comune: 0 }],
            levels: vec![Level { size: 500.0, cells, fog: vec![FogCell { q: 2, r: 0, ground: Ground { water: 100, ..Default::default() }, fade: 1, neighbour: NO_NEIGHBOUR }] }],
            ..Default::default()
        }
    }

    #[test]
    fn egg_spells_mister_in_order() {
        let mut ds = tiny_dataset();
        ds.comuni[1].name = "Staranzano".into(); // cella 1: senza località, il nome è il comune
        let mut st = State::new(ds, 800.0, 600.0);
        // Sceglie la cella `i` dopo aver dato alla località della cella 0 il nome `place`.
        let mut n = 0.0;
        let mut pick = |i: u32, place: &str| {
            st.ds.places[0].name = place.into();
            let (x, y) = st.idx[0].layout.center(st.cell(0, i).hex());
            n += 1.0;
            st.select(x + n, y); // ogni volta un punto diverso: è una nuova scelta
            st.egg_check()
        };
        assert!(!pick(0, "Micottis") && !pick(1, "") && pick(0, "Erto"), "mi, st, er: la W");
        assert!(!pick(1, "") && !pick(0, "Micottis") && !pick(0, "Erto"), "si riparte da capo: serve prima mi");
        assert!(!pick(0, "Mione") && !pick(0, "Erto") && !pick(0, "Micottis") && !pick(1, "") && pick(0, "erbezzo"), "fuori ordine ricomincia da mi");
        // La stessa scelta vista a ogni frame conta una volta sola.
        assert!(!pick(0, "Micottis") && !pick(1, "") && !st.egg_check());
    }

    #[test]
    fn selection_survives_closing_the_panel() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        let (x, y) = st.idx[0].layout.center(st.cell(0, 0).hex());
        st.select(x, y);
        assert!(st.panel);
        assert_eq!(st.selected_cell(), Some((0, 0)));
        st.panel = false; // pulsante × o Esc
        assert_eq!(st.selected_cell(), Some((0, 0)), "a pannello chiuso la cella resta selezionata");
        st.select(1e7, 1e7); // clic fuori dalla regione
        assert!(!st.panel);
        assert_eq!(st.selected_cell(), Some((0, 0)));
        st.select(x, y);
        assert!(st.panel, "un nuovo clic sulla cella riapre il pannello");
    }

    #[test]
    fn camera_round_trip_and_zoom_anchor() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        let (wx, wy) = st.cam.to_world(123.0, 456.0);
        let (sx, sy) = st.cam.to_screen(wx, wy);
        assert!((sx - 123.0).abs() < 1e-6 && (sy - 456.0).abs() < 1e-6);
        st.zoom_at(400.0, 300.0, 2.0);
        let (wx2, wy2) = st.cam.to_world(400.0, 300.0);
        let (wx1, wy1) = (st.cam.cx, st.cam.cy);
        assert!((wx2 - wx1).abs() < 1e-6 && (wy2 - wy1).abs() < 1e-6);
    }

    #[test]
    fn colors_fog_and_nodata() {
        let st = State::new(tiny_dataset(), 800.0, 600.0);
        // Tavolozza: colori della lente, "nessun dato", 5 terreni e 5 × 3 terreni nella nebbia.
        let n = st.palette.len() / NSHADE - 21;
        let c = &st.cell_color[0];
        assert!((c[0] as usize / NSHADE) < n, "cella abitata con prezzo → colore della lente");
        assert_eq!(c[1] as usize, (n + 1 + Relief::Plain as usize) * NSHADE + FLAT_SHADE, "cella disabitata → terreno");
        assert_eq!(st.palette.len(), (n + 1 + 5 * 4) * NSHADE);
        assert_eq!(st.fog_color[0][0] as usize, (n + 1 + 5 + 5 + Relief::Water as usize) * NSHADE + FLAT_SHADE, "nebbia → mare, seconda fascia");
        assert_eq!(st.comune_value_text(0), "900");
        assert_eq!(st.comune_value_text(1), "—");
    }

    #[test]
    fn rent_section_shows_monthly_rent() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        let gen = st.color_gen;
        st.set_market(Market::Rent);
        assert_ne!(st.color_gen, gen, "cambiare sezione ricolora la mappa");
        assert_eq!(st.comune_value_text(0), "3,5");
        assert_eq!(st.fmt_value(7.26), "7,3");
        assert_eq!(st.price_series(0, 0), vec![Some((3.0, 3.5, 4.0))]);
        st.set_market(Market::Sale);
        assert_eq!(st.comune_value_text(0), "900");
    }

    #[test]
    fn unchanged_since_finds_last_revision() {
        let (a, b) = (Some((2.9, 3.6, 4.3)), Some((3.0, 3.7, 4.4)));
        assert_eq!(unchanged_since(&[b, a, None, a, a], 4), Some(1), "i buchi non interrompono");
        assert_eq!(unchanged_since(&[a, a, a], 2), Some(0));
        assert_eq!(unchanged_since(&[a, a, b], 2), Some(2), "appena rivisto");
        assert_eq!(unchanged_since(&[a, None], 1), None);
    }

    #[test]
    fn search_finds_frazione_and_zone() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        let hits = st.search("cavolano", 5);
        assert_eq!(hits[0].label, "Cavolano");
        assert!(hits[0].sub.contains("Sacile"));
        let z = st.search("borgate conurbate", 5);
        assert!(z.iter().any(|h| h.label == "Sacile · zona D1"));
        assert!(st.search("s", 5).is_empty());
        st.set_lang(Lang::En);
        assert!(st.search("borgate conurbate", 5).iter().any(|h| h.label == "Sacile · zone D1"));
    }

    #[test]
    fn friulian_names_and_search_by_either_name() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        assert_eq!((st.comune_name(0), st.comune_upper[0].as_str()), ("Sacile", "SACILE"));
        st.set_lang(Lang::Fur);
        assert_eq!((st.comune_name(0), st.comune_upper[0].as_str()), ("Sacîl", "SACÎL"));
        assert_eq!(st.place_name(0), "Cavolano", "senza nome friulano resta quello ufficiale");
        // Si trova con tutti e due i nomi; il sottotitolo riporta quello ufficiale.
        for q in ["sacil", "sacile"] {
            let hits = st.search(q, 5);
            assert_eq!(hits[0].label, "Sacîl", "{q}");
            assert!(hits[0].sub.contains("Sacile"), "{q}");
        }
        assert!(st.search("cavolano", 5)[0].sub.contains("Sacîl"));
        assert!(st.search("udin", 5).iter().any(|h| h.label == "Udin · zone B1"));
    }

    #[test]
    fn keyboard_zoom_and_pan_compound() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        let s0 = st.cam.scale;
        st.zoom_step(2.0, 0.0);
        st.zoom_step(2.0, 10.0);
        let to = st.anim.as_ref().unwrap().to;
        assert!((to.2 / s0 - 4.0).abs() < 1e-9 || to.2 == MAX_SCALE, "i passi di zoom si sommano");
        st.nudge(100.0, 0.0);
        let moved = st.anim.as_ref().unwrap().to;
        assert!((to.0 - moved.0 - 100.0 / to.2).abs() < 1e-9, "lo spostamento sposta la meta");
        st.step_anim(1e6);
        assert!(st.anim.is_none() && (st.cam.cx - moved.0).abs() < 1e-9);
    }

    #[test]
    fn semester_and_type_stepping() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        st.step_time(1);
        assert_eq!(st.sem, 0, "un solo semestre: resta fermo");
        st.next_tip();
        assert_eq!(st.tip, 0, "una sola tipologia: resta ferma");
        let gen = st.color_gen;
        st.set_cvd(true);
        assert!(st.color_gen != gen && st.pal().price[0] == COLORBLIND.price[0]);
    }

    #[test]
    fn timeline_follows_the_lens() {
        let mut ds = tiny_dataset();
        ds.semesters = vec![20252, 20261];
        let mut st = State::new(ds, 800.0, 600.0);
        st.set_sem(1);
        assert!(st.has_history() && st.lens.uses_tip());
        assert_eq!(st.time_label(), "2026/1");
        for lens in [Lens::Age, Lens::Recent] {
            st.set_lens(lens);
            assert!(!st.has_history() && !st.lens.uses_tip());
            assert_eq!(st.time_label(), "2011", "dati del solo censimento 2011");
        }
        st.set_lens(Lens::Sales);
        assert!(st.has_history() && !st.lens.uses_tip());
        assert_eq!(st.time_label(), "2025", "compravendite: parte dall'ultimo anno");
        st.step_time(-1);
        st.step_time(-1);
        assert_eq!((st.year, st.sem, st.time_label().as_str()), (0, 1, "2024"), "si ferma al primo anno, il semestre non cambia");
        st.set_lens(Lens::Price);
        assert_eq!((st.sem, st.time_label().as_str()), (1, "2026/1"), "il semestre scelto resta");
        assert!(!State::new(tiny_dataset(), 800.0, 600.0).has_history(), "un solo semestre: niente da scorrere");
    }

    #[test]
    fn yield_lens_uses_rent_and_price() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        st.set_market(Market::Rent);
        st.set_lens(Lens::Yield);
        assert!(st.lens.uses_tip() && !st.lens.uses_market());
        let c = st.cell(0, 0).clone();
        assert!((st.cell_yield(&c).unwrap() - 12.0 * 3.5 / 900.0).abs() < 1e-6, "affitto 3,5 €/m² al mese su 900 €/m²");
        assert_eq!(st.cell_number(&c).unwrap().0, "4,7%");
        assert_eq!(st.comune_value_text(0), "4,7%");
        assert_eq!(st.comune_value_text(1), "—");
    }

    #[test]
    fn budget_lens_turns_money_into_m2() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        st.set_lens(Lens::Budget);
        let c = st.cell(0, 0).clone();
        let (lo, mid, hi) = st.cell_area(&c).unwrap();
        assert_eq!((lo, mid.round(), hi), (100.0, 111.0, 125.0), "100.000 € a 800–1.000 €/m²");
        assert_eq!((area_class(mid), st.comune_value_text(0).as_str()), (2, "111 m²"));
        st.set_market(Market::Rent);
        assert_eq!(st.cell_area(&c).unwrap().1.round(), 143.0, "500 € al mese a 3,5 €/m²");
        let gen = st.color_gen;
        st.set_budget(Market::Rent, 300.0);
        assert_ne!(st.color_gen, gen, "cambiare il budget ricolora la mappa");
        assert_eq!(area_class(st.cell_area(&c).unwrap().1), 2, "86 m²: classe 85–115");
        assert_eq!(st.budget_text(), "300 € al mese");
        assert_eq!([area_class(49.9), area_class(50.0), area_class(145.0)], [0, 1, 4]);
    }

    #[test]
    fn budget_lens_keeps_to_homes() {
        let mut ds = tiny_dataset();
        ds.tipologie.push(Tipologia { code: 13, name: "Box".into() });
        for z in &mut ds.zones {
            z.quotes.push(vec![None]);
        }
        let mut st = State::new(ds, 800.0, 600.0);
        st.set_tip(1);
        assert_eq!(st.tip, 1, "il box si sceglie con la lente prezzo");
        st.set_lens(Lens::Budget);
        assert_eq!(st.tip, 0, "col budget si torna alle abitazioni");
        st.set_tip(1);
        st.next_tip();
        assert!(st.tip == 0 && !st.tip_allowed(1));
        assert!(crate::ui::tip_menu_html(&st).contains("data-tip=\"1\" disabled"));
    }

    #[test]
    fn budget_buttons_step_and_stop_at_the_ends() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        st.set_lens(Lens::Budget);
        st.step_budget(1.0);
        assert_eq!(st.budget[Market::Sale as usize], 110_000.0);
        for _ in 0..200 {
            st.step_budget(1.0);
        }
        assert_eq!(st.budget[Market::Sale as usize], 1_000_000.0);
        st.set_market(Market::Rent);
        st.step_budget(-1.0);
        assert_eq!(st.budget[Market::Rent as usize], 450.0);
        assert_eq!(st.budget[Market::Sale as usize], 1_000_000.0, "ogni mercato ha il suo budget");
    }

    #[test]
    fn budget_steps_are_round_and_growing() {
        for m in Market::ALL {
            let s = budget_steps(m);
            assert!(s.windows(2).all(|w| w[0] < w[1]));
            assert!(s.contains(&DEFAULT_BUDGET[m as usize]), "il budget iniziale è un passo del cursore");
        }
        assert_eq!(budget_steps(Market::Sale).last(), Some(&1_000_000.0));
    }

    #[test]
    fn panel_garage_line_falls_back_to_an_older_semester() {
        let mut ds = tiny_dataset();
        ds.semesters = vec![20252, 20261];
        ds.tipologie.push(Tipologia { code: 13, name: "Box".into() });
        let q = Quote { cmin: 800.0, cmax: 1000.0, lmin: 3.0, lmax: 4.0, stato: 0 };
        let garage = Quote { cmin: 400.0, cmax: 600.0, lmin: 2.0, lmax: 3.0, stato: 0 };
        ds.zones[0].quotes = vec![vec![Some(q), Some(q)], vec![Some(garage), None]];
        ds.zones[1].quotes = vec![vec![None; 2]; 2];
        let mut st = State::new(ds, 800.0, 600.0);
        st.set_sem(1);
        let html = crate::ui::panel_html(&st, 0, 0);
        assert!(html.contains("Box auto: 400–600 €/m² · affitto 2,5 €/m² al mese (2025/2)"), "{html}");
        st.set_tip(1);
        assert!(!crate::ui::panel_html(&st, 0, 0).contains("Box auto:"), "sul box niente riga del box");
    }

    #[test]
    fn sales_rate_per_comune() {
        let mut ds = tiny_dataset();
        ds.levels[0].cells[1].stats = ds.levels[0].cells[0].stats.clone();
        let mut st = State::new(ds, 800.0, 600.0);
        st.set_lens(Lens::Sales);
        assert_eq!(st.comune_value_text(0), "2,9%", "58 compravendite su 2000 abitazioni");
        assert_eq!(st.comune_value_text(1), "—");
        let (c0, c1) = (&st.ds.levels[0].cells[0], &st.ds.levels[0].cells[1]);
        assert_eq!(st.cell_number(c0).map(|n| n.0).as_deref(), Some("2,9%"), "da vicino, la quota anche sugli esagoni");
        assert_eq!(st.cell_number(c1), None, "comune senza dato: niente numero");
        let bucket = |st: &State, i: usize| st.cell_color[0][i] as usize / NSHADE;
        assert_eq!(bucket(&st, 1), PRICE_BUCKETS, "abitato, senza dato");
        let b2025 = bucket(&st, 0);
        st.set_year(0);
        assert!(bucket(&st, 0) < b2025, "meno compravendite nel 2024, colore più basso");
    }

    #[test]
    fn old_map_style_palettes_and_borders() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        let (gen, civ) = (st.color_gen, st.comune_color.clone());
        st.set_theme(Theme::Antica);
        assert!(st.color_gen != gen && st.pal().price[0] == ANTICA.price[0]);
        st.set_cvd(true);
        assert_eq!(st.pal().age, ANTICA_CB.age);
        assert!(st.comune_color != civ && st.comune_color[0] != st.comune_color[1], "confini nei toni della carta, vicini ancora diversi");
        // Dati a colore pieno, come nello stile scuro: la cella abitata ha il colore della lente.
        let n = st.palette.len() / NSHADE - 21;
        assert!((st.cell_color[0][0] as usize / NSHADE) < n);
        st.set_theme(Theme::Civ);
        st.set_cvd(false);
        assert_eq!(st.comune_color, civ);
    }

    #[test]
    fn borders_between_comuni() {
        let st = State::new(tiny_dataset(), 800.0, 600.0);
        // Le due celle sono vicine (lato 0 di (0,0)) e di comuni diversi.
        assert!(st.idx[0].borders.contains(&(0, 0)));
        assert_ne!(st.comune_color[0], st.comune_color[1]);
    }

    #[test]
    fn frontiers_and_names_of_neighbouring_lands() {
        let mut ds = tiny_dataset();
        let nb = |code: &str, realm| Neighbour { code: code.into(), name: code.into(), realm, labels: vec![] };
        ds.neighbours = vec![nb("AUT", Realm::Nation), nb("SVN", Realm::Nation), nb("SEA", Realm::Sea)];
        let fog = |q, r, neighbour| FogCell { q, r, ground: Ground::default(), fade: 0, neighbour };
        // Austria accanto all'area (lato 3 di (2,0) verso (1,0)), Slovenia accanto all'Austria
        // (lato 0), mare sotto (lato 1): il mare non ha confini.
        ds.levels[0].fog = vec![fog(2, 0, 0), fog(3, 0, 1), fog(2, 1, 2)];
        let mut st = State::new(ds, 800.0, 600.0);
        assert_eq!(st.idx[0].frontiers, vec![(0, 3)]);
        assert_eq!(st.idx[0].land_frontiers, vec![(0, 0)], "tra due terre un lato solo, una volta");
        assert_eq!(st.neighbour_names, ["AUSTRIA", "SLOVENIA", "Mare Adriatico"]);
        st.set_lang(Lang::Fur);
        assert_eq!(st.neighbour_names, ["AUSTRIE", "SLOVENIE", "Mâr Adriatic"]);
    }

    #[test]
    fn minimap_after_zooming_in() {
        for (w, h) in [(1400.0, 900.0), (390.0, 600.0)] {
            // Grande come il FVG: il riquadro di prova (3 km) arriva allo zoom massimo prima.
            let mut ds = tiny_dataset();
            ds.bbox = [0.0, 0.0, 150_000.0, 120_000.0];
            let mut st = State::new(ds, w, h);
            st.fit_home();
            assert!(!st.minimap_visible(false), "vista iniziale: la regione è tutta in vista");
            let (cx, cy) = (st.cam.w / 2.0, st.cam.h / 2.0);
            st.zoom_at(cx, cy, 3.0);
            assert!(st.minimap_visible(false), "tre volte più vicino ({w}×{h})");
            // Tra le due soglie resta com'era.
            st.zoom_at(cx, cy, st.view_fraction() / 0.5);
            assert!((st.view_fraction() - 0.5).abs() < 1e-9);
            assert!(st.minimap_visible(true) && !st.minimap_visible(false));
            st.fit_home();
            assert!(!st.minimap_visible(true), "di nuovo alla vista iniziale");
        }
    }

    #[test]
    fn center_on_stays_in_the_region() {
        let mut st = State::new(tiny_dataset(), 800.0, 600.0);
        st.center_on(500.0, -200.0);
        assert_eq!((st.cam.cx, st.cam.cy), (500.0, -200.0));
        st.center_on(1e6, -1e6);
        assert_eq!((st.cam.cx, st.cam.cy), (2000.0, -1000.0), "dentro il riquadro della regione");
    }

    #[test]
    fn row_range_covers_visible_rows() {
        let st = State::new(tiny_dataset(), 800.0, 600.0);
        assert_eq!(st.row_ranges(0, [-5000.0, -5000.0, 5000.0, 5000.0]), (0..2, 0..1));
        assert_eq!(st.row_ranges(0, [0.0, 90_000.0, 1.0, 99_000.0]), (2..2, 1..1));
        assert_eq!(shade_bucket(0), FLAT_SHADE);
        assert_eq!(shade_bucket(-100), 0);
        assert_eq!(shade_bucket(100), NSHADE - 1);
    }

    #[test]
    fn fold_accents() {
        assert_eq!(fold("Città"), "citta");
    }
}
