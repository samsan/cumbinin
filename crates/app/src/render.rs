//! Disegno su Canvas2D in due strati:
//! - `map`: terreno, esagoni colorati dalla lente, confini "da civiltà", banner ed
//!   etichette. Si disegna in un buffer fuori schermo più grande della vista: spostare la
//!   mappa costa una copia; zoomando si scala la copia e si ridisegna nitido a fine gesto.
//! - `fx`: contorni di passaggio del mouse e di selezione, impulso d'oro sulla cella
//!   selezionata e mirino da tastiera, ridisegnati a ogni frame.
//!
//! Attorno all'area c'è la nebbia (terre vicine e mare): solo terreno, sfumato verso il mare,
//! con i confini e i nomi degli Stati e delle regioni vicine e del mare.
//! Font e colori vengono dallo stile del sito ([`crate::theme::MapStyle`]).
//!
//! Prestazioni del ridisegno: si visitano solo le righe di esagoni visibili, gli esagoni
//! sono raggruppati per colore (un `fill()` per colore, ombreggiatura del rilievo già nel
//! colore), niente sfocature (`shadowBlur`) sulla mappa; sfondo e vignettatura sono CSS.

use std::ops::Range;

use cumbinin_core::color::Rgb;
use cumbinin_core::hex::{Hex, CORNER_UNIT};
use cumbinin_core::model::{LabelAnchor, Realm, Relief, NO_NEIGHBOUR};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d as Ctx, HtmlCanvasElement, HtmlImageElement};

use crate::state::{Camera, Lens, State};
use crate::theme::MapStyle;

const BANNER_H: f64 = 20.0;
/// Raggio a schermo (px) da cui ogni esagono abitato mostra il numero della lente (€/m², %, m²…).
const CELL_VALUE_R: f64 = 22.0;
/// Nomi delle terre attorno all'area: passo e passi massimi con cui il nome si allontana
/// dall'area, e distanza minima (px) tra due nomi uguali.
const PUSH_STEP: f64 = 6.0;
const PUSH_STEPS: usize = 30;
const SAME_NAME_GAP: f64 = 700.0;

/// Margine del buffer oltre la vista, per lato, in frazione della vista.
const OVERSCAN: f64 = 0.25;
/// Zoom della copia oltre il quale si ridisegna subito (la copia sarebbe troppo sgranata).
const MAX_STRETCH: f64 = 1.25;
/// Pausa dopo l'ultimo movimento oltre la quale una copia zoomata viene ridisegnata nitida.
const SETTLE_MS: f64 = 150.0;

/// Impulso della selezione (come in Civilization): durata di un ciclo (ms), raggio finale in
/// raggi dell'esagono e raggio finale minimo a schermo (px), per gli esagoni piccoli.
const PULSE_MS: f64 = 1600.0;
const PULSE_R: f64 = 1.6;
const PULSE_MIN_R: f64 = 22.0;

/// Con che cosa è stato disegnato il buffer.
#[derive(Clone, Copy, PartialEq)]
struct ViewKey {
    /// Camera del buffer: centro e scala della vista, dimensioni allargate dal margine.
    cam: Camera,
    view: (f64, f64),
    level: usize,
    dpr: f64,
    gen: u32,
}

#[derive(Clone, Copy)]
struct Vis {
    code: u16,
    dim: bool,
    sx: f64,
    sy: f64,
}

#[derive(Clone, Copy)]
struct Glyph {
    relief: Relief,
    sx: f64,
    sy: f64,
    seed: u32,
}

#[derive(Clone, Copy)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn hits(&self, o: &Rect, pad: f64) -> bool {
        self.x0 - pad < o.x1 && o.x0 - pad < self.x1 && self.y0 - pad < o.y1 && o.y0 - pad < self.y1
    }
}

struct Banner {
    ci: usize,
    x0: f64,
    y0: f64,
    w: f64,
    cap_w: f64,
    sx: f64,
    sy: f64,
    val: String,
    flag: bool,
}

/// Stato del disegno tra un frame e l'altro: buffer della mappa e misure dei testi.
pub struct Renderer {
    buf: HtmlCanvasElement,
    bctx: Ctx,
    key: Option<ViewKey>,
    /// Camera e versione del buffer dell'ultima copia sullo schermo.
    shown: Option<(Camera, u32)>,
    version: u32,
    last_cam: Option<Camera>,
    last_move: f64,
    name_w: Vec<f64>,
    place_w: Vec<f64>,
    /// Bandiere per indice del comune (solo quelle documentate, vedi `web.rs`).
    flags: Vec<Option<HtmlImageElement>>,
    /// Cella dell'impulso e inizio del ciclo: cambiando selezione riparte dal centro.
    pulse: Option<((usize, u32), f64)>,
    /// Animazioni ammesse (no con `prefers-reduced-motion`).
    motion: bool,
}

impl Renderer {
    pub fn new() -> Result<Renderer, JsValue> {
        let doc = web_sys::window().and_then(|w| w.document()).ok_or("document assente")?;
        let buf: HtmlCanvasElement = doc.create_element("canvas")?.dyn_into()?;
        let bctx: Ctx = buf.get_context("2d")?.ok_or("Canvas 2D non disponibile")?.dyn_into()?;
        Ok(Renderer {
            buf,
            bctx,
            key: None,
            shown: None,
            version: 0,
            last_cam: None,
            last_move: 0.0,
            name_w: Vec::new(),
            place_w: Vec::new(),
            flags: Vec::new(),
            pulse: None,
            motion: true,
        })
    }

    /// Senza movimento la selezione resta ferma, senza impulso.
    pub fn set_motion(&mut self, on: bool) {
        self.motion = on;
    }

    pub fn set_flag(&mut self, ci: usize, img: HtmlImageElement) {
        if self.flags.len() <= ci {
            self.flags.resize(ci + 1, None);
        }
        self.flags[ci] = Some(img);
    }

    /// Da chiamare quando cambiano i font o il canvas viene svuotato (ridimensionamento).
    pub fn invalidate(&mut self) {
        self.key = None;
        self.shown = None;
        self.name_w.clear();
        self.place_w.clear();
    }

    /// Disegna il frame; `true` se serve un altro frame: la mappa mostrata è una copia
    /// zoomata da ridisegnare nitida appena il gesto si ferma, o la selezione pulsa.
    pub fn draw(&mut self, map: &Ctx, fx: &Ctx, st: &State, dpr: f64, now: f64) -> bool {
        let cam = st.cam;
        if self.last_cam != Some(cam) {
            self.last_cam = Some(cam);
            self.last_move = now;
        }
        let level = st.level();
        let stale = match self.key {
            None => true,
            Some(k) => {
                let z = cam.scale / k.cam.scale;
                k.gen != st.color_gen
                    || k.dpr != dpr
                    || k.level != level
                    || k.view != (cam.w, cam.h)
                    || !(1.0 / MAX_STRETCH..=MAX_STRETCH).contains(&z)
                    || (z != 1.0 && now - self.last_move > SETTLE_MS)
                    || !covers(&placement(&k.cam, &cam), &cam)
            }
        };
        if stale {
            let bcam = Camera { w: cam.w * (1.0 + 2.0 * OVERSCAN), h: cam.h * (1.0 + 2.0 * OVERSCAN), ..cam };
            let (pw, ph) = ((bcam.w * dpr).round() as u32, (bcam.h * dpr).round() as u32);
            if self.buf.width() != pw || self.buf.height() != ph {
                self.buf.set_width(pw);
                self.buf.set_height(ph);
                self.name_w.clear(); // il ridimensionamento azzera anche lo stato del contesto
            }
            let bctx = self.bctx.clone();
            self.draw_map(&bctx, st, bcam, level, dpr);
            self.key = Some(ViewKey { cam: bcam, view: (cam.w, cam.h), level, dpr, gen: st.color_gen });
            self.version = self.version.wrapping_add(1);
        }
        let key = self.key.expect("buffer appena disegnato");
        if self.shown != Some((cam, self.version)) {
            let (mut dx, mut dy, dw, dh) = placement(&key.cam, &cam);
            if dw == key.cam.w {
                // Copia 1:1: allineata ai pixel, altrimenti l'interpolazione sfoca.
                dx = (dx * dpr).round() / dpr;
                dy = (dy * dpr).round() / dpr;
            }
            let _ = map.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
            map.clear_rect(0.0, 0.0, cam.w, cam.h);
            let _ = map.draw_image_with_html_canvas_element_and_dw_and_dh(&self.buf, dx, dy, dw, dh);
            self.shown = Some((cam, self.version));
        }

        let _ = fx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        fx.clear_rect(0.0, 0.0, cam.w, cam.h);
        let sty = st.style();
        let r = st.ds.levels[level].size * cam.scale;
        let c = corners(r);
        // Contorno di una cella del livello corrente, con velo chiaro e alone facoltativi.
        let outline = |i: u32, color: &str, w: f64, glow: f64, fill: Option<&str>| {
            let (x, y) = st.idx[level].layout.center(st.cell(level, i).hex());
            let (sx, sy) = cam.to_screen(x, y);
            fx.save();
            fx.begin_path();
            hex_path(fx, sx, sy, &c);
            fx.close_path();
            if let Some(f) = fill {
                fx.set_fill_style_str(f);
                fx.fill();
            }
            if glow > 0.0 {
                fx.set_shadow_color(sty.select.1);
                fx.set_shadow_blur(glow);
            }
            fx.set_stroke_style_str(color);
            fx.set_line_width(w);
            fx.stroke();
            fx.restore();
        };
        if let Some((_, i)) = st.hover.filter(|h| h.0 == level) {
            outline(i, sty.hover, 2.0, 0.0, None);
        }
        // Impulso: un cerchio d'oro nasce piccolo al centro della cella selezionata, si allarga
        // oltre i lati e svanisce, poi riparte. Sotto il contorno, che resta nitido.
        let sel = st.selected_cell();
        if self.pulse.map(|p| p.0) != sel {
            self.pulse = sel.map(|cell| (cell, now));
        }
        let pulse = self.pulse.filter(|_| self.motion);
        if let Some(((_, i), t0)) = pulse {
            let p = (now - t0).max(0.0) % PULSE_MS / PULSE_MS;
            let grow = 1.0 - (1.0 - p).powi(3);
            let (x, y) = st.idx[level].layout.center(st.cell(level, i).hex());
            let (sx, sy) = cam.to_screen(x, y);
            fx.save();
            fx.set_global_alpha((1.0 - p).powf(1.5));
            fx.set_shadow_color(sty.pulse.1);
            fx.set_shadow_blur(12.0);
            fx.set_stroke_style_str(sty.pulse.0);
            fx.set_line_width(4.0 - 3.0 * p);
            fx.begin_path();
            let _ = fx.arc(sx, sy, (r * PULSE_R).max(PULSE_MIN_R) * (0.08 + 0.92 * grow), 0.0, std::f64::consts::TAU);
            fx.stroke();
            fx.restore();
        }
        // Selezione: oro chiaro con alone e un velo che schiarisce la cella; resta anche a pannello chiuso.
        if let Some((_, i)) = sel {
            outline(i, sty.select.0, 3.5, 18.0, Some(sty.select.2));
        }
        if st.crosshair {
            let (cx, cy) = (cam.w / 2.0, cam.h / 2.0);
            fx.begin_path();
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                fx.move_to(cx + dx * 5.0, cy + dy * 5.0);
                fx.line_to(cx + dx * 13.0, cy + dy * 13.0);
            }
            for (style, w) in sty.crosshair {
                fx.set_stroke_style_str(style);
                fx.set_line_width(w);
                fx.stroke();
            }
        }
        key.cam.scale != cam.scale || pulse.is_some()
    }

    fn draw_map(&mut self, ctx: &Ctx, st: &State, cam: Camera, l: usize, dpr: f64) {
        let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        ctx.clear_rect(0.0, 0.0, cam.w, cam.h);
        ctx.set_global_alpha(1.0);

        let level = &st.ds.levels[l];
        let li = &st.idx[l];
        let r = level.size * cam.scale;
        let vb = cam.view_bbox(r * 2.0);
        let (range, fog_range) = st.row_ranges(l, vb);
        let visible = |x: f64, y: f64| x >= vb[0] && x <= vb[2] && y >= vb[1] && y <= vb[3];
        // Centro sullo schermo della cella `i`, se è nella vista.
        let screen = |i: usize| {
            let (x, y) = li.layout.center(level.cells[i].hex());
            visible(x, y).then(|| cam.to_screen(x, y))
        };

        let sty = st.style();
        let mut vis = Vec::new();
        let mut glyphs = Vec::new();
        let mut fog_glyphs = Vec::new();
        // Simbolo del terreno; con esagoni piccoli uno ogni due celle circa: niente effetto "seghettato".
        let glyph = |relief: Relief, q: i32, rr: i32, sx: f64, sy: f64| {
            let seed = seed(q, rr);
            let sparse = r < 18.0 && relief != Relief::Peaks && (seed >> 16) & 1 == 0;
            (r >= 6.0 && relief != Relief::Plain && !sparse).then_some(Glyph { relief, sx, sy, seed })
        };
        for i in range.clone() {
            let Some((sx, sy)) = screen(i) else { continue };
            let c = &level.cells[i];
            // Celle quasi tutte d'acqua velate, ma solo se sono terreno: un dato ha sempre il suo colore pieno.
            vis.push(Vis { code: st.cell_color[l][i], dim: c.land < 0.35 && !c.inhabited(), sx, sy });
            if !c.inhabited() {
                glyphs.extend(glyph(c.ground.relief(), c.q, c.r, sx, sy));
            }
        }
        for i in fog_range.clone() {
            let f = &level.fog[i];
            let (x, y) = li.layout.center(Hex::new(f.q, f.r));
            if !visible(x, y) {
                continue;
            }
            let (sx, sy) = cam.to_screen(x, y);
            vis.push(Vis { code: st.fog_color[l][i], dim: false, sx, sy });
            fog_glyphs.extend(glyph(f.ground.relief(), f.q, f.r, sx, sy));
        }
        let fill_c = corners(r + 0.6); // leggera sovrapposizione: niente fessure di antialiasing
        let line_c = corners(r);

        // Lati delle righe visibili (le liste sono ordinate per cella).
        let (outer, zone_edges, borders) = (edge_slice(&li.outer, &range), edge_slice(&li.zone_edges, &range), edge_slice(&li.borders, &range));
        // Aggiunge al path i lati nella vista; `inset` sposta il lato verso il centro (frazione
        // del raggio), `trim` lo accorcia a entrambi gli estremi (frazione della lunghezza).
        let edges_path = |edges: &[(u32, u8)], inset: f64, trim: f64| {
            for &(i, e) in edges {
                let Some((sx, sy)) = screen(i as usize) else { continue };
                edge_to(ctx, sx, sy, &line_c, e, inset, trim);
            }
        };

        // Alone del confine dell'area, a tre passate (una sfocatura costerebbe un ordine di grandezza in più).
        ctx.begin_path();
        edges_path(outer, 0.0, 0.0);
        let w = (r * 0.12).clamp(1.5, 4.0);
        for (k, color) in sty.outline {
            ctx.set_stroke_style_str(color);
            ctx.set_line_width(w * k);
            ctx.stroke();
        }

        // Riempimento: un path per colore.
        vis.sort_unstable_by_key(|v| (v.code, v.dim));
        for group in vis.chunk_by(|a, b| (a.code, a.dim) == (b.code, b.dim)) {
            ctx.set_fill_style_str(&st.palette[group[0].code as usize]);
            ctx.set_global_alpha(if group[0].dim { 0.6 } else { 1.0 });
            ctx.begin_path();
            for v in group {
                hex_path(ctx, v.sx, v.sy, &fill_c);
            }
            ctx.fill();
        }
        ctx.set_global_alpha(1.0);

        // Reticolo (tre lati per cella: gli altri tre li disegna il vicino) e rilievo "a tessera".
        if r >= 5.0 {
            ctx.begin_path();
            for v in &vis {
                ctx.move_to(v.sx + line_c[0].0, v.sy + line_c[0].1);
                for p in &line_c[1..4] {
                    ctx.line_to(v.sx + p.0, v.sy + p.1);
                }
            }
            ctx.set_stroke_style_str(if r > 14.0 { sty.grid.0 } else { sty.grid.1 });
            ctx.set_line_width(1.0);
            ctx.stroke();
        }
        if let Some(bevel) = sty.bevel.filter(|_| r >= 10.0) {
            // Lati superiori più chiari (vertici 1→2→3 in alto sullo schermo).
            ctx.begin_path();
            let k = 0.9;
            for v in &vis {
                ctx.move_to(v.sx + line_c[1].0 * k, v.sy + line_c[1].1 * k);
                ctx.line_to(v.sx + line_c[2].0 * k, v.sy + line_c[2].1 * k);
                ctx.line_to(v.sx + line_c[3].0 * k, v.sy + line_c[3].1 * k);
            }
            ctx.set_stroke_style_str(bevel);
            ctx.set_line_width((r * 0.05).clamp(1.0, 2.5));
            ctx.stroke();
        }

        draw_glyphs(ctx, sty, &glyphs, r);
        ctx.set_global_alpha(sty.fog_glyphs);
        draw_glyphs(ctx, sty, &fog_glyphs, r);
        ctx.set_global_alpha(1.0);

        // Confini tra zone OMI con le lenti dei dati OMI: un trattino al centro di ogni lato
        // (`setLineDash` costerebbe molto di più).
        if st.lens.uses_tip() && r >= 9.0 {
            ctx.begin_path();
            edges_path(zone_edges, 0.0, 0.22);
            ctx.set_stroke_style_str(sty.zone_edge);
            ctx.set_line_width(1.2);
            ctx.stroke();
        }

        // Confini comunali: ombra scura + bordo colorato rientrante, come in Civ.
        // A zoom lontano i confini restano sottili per non coprire la mappa.
        let lw = (r * 0.09).clamp(0.9, 3.6);
        let border_alpha = if r < 14.0 { 0.75 } else { 1.0 };
        // Estremi quadrati: chiudono gli spigoli tra lati contigui e costano molto meno di quelli tondi.
        ctx.set_line_cap("square");
        ctx.begin_path();
        edges_path(borders, 0.0, 0.0);
        ctx.set_stroke_style_str(sty.border_shadow);
        ctx.set_line_width(lw * 1.9);
        ctx.stroke();
        let inset = if r > 0.0 { (lw * 1.1).min(r * 0.2) / r } else { 0.0 };
        ctx.set_line_width(lw);
        for (col, edges) in by_color(borders.iter().map(|&(i, e)| (st.comune_color[level.cells[i as usize].comune as usize], (i, e)))) {
            ctx.begin_path();
            edges_path(&edges, inset, 0.0);
            ctx.set_stroke_style_str(&col.css_alpha(border_alpha));
            ctx.stroke();
        }

        // Confini delle terre attorno all'area, pieni per gli Stati e a trattini tra regioni, che
        // sfumano con la nebbia: verso l'area un filo rientrante nella nebbia (sul lato c'è
        // l'alone), tra due terre un filo sul lato. Dopo i confini comunali: la loro ombra non li copre.
        let lw = (r * 0.1).clamp(1.4, 3.0);
        let fronts = [(edge_slice(&li.frontiers, &fog_range), (lw * 1.3).min(r * 0.25) / r), (edge_slice(&li.land_frontiers, &fog_range), 0.0)];
        let fog_realm = |i: u32| st.ds.neighbours.get(level.fog[i as usize].neighbour as usize).map(|n| n.realm);
        // Un confine è regionale se lo sono le terre ai due lati (l'area è una regione).
        let regional = |i: u32, e: u8, toward_area: bool| {
            let f = &level.fog[i as usize];
            let other = || li.fog_map.get(&Hex::new(f.q, f.r).edge_neighbor(e as usize)).and_then(|&j| fog_realm(j));
            fog_realm(i) == Some(Realm::Region) && (toward_area || other() == Some(Realm::Region))
        };
        if fronts.iter().any(|(edges, _)| !edges.is_empty()) {
            for region in [false, true] {
                ctx.set_line_cap(if region { "butt" } else { "square" });
                for (fade, alpha) in [1.0, 0.7, 0.4].into_iter().enumerate() {
                    ctx.begin_path();
                    for (n, &(edges, inset)) in fronts.iter().enumerate() {
                        for &(i, e) in edges {
                            let f = &level.fog[i as usize];
                            let (x, y) = li.layout.center(Hex::new(f.q, f.r));
                            if f.fade.min(2) as usize != fade || !visible(x, y) || regional(i, e, n == 0) != region {
                                continue;
                            }
                            let (sx, sy) = cam.to_screen(x, y);
                            edge_to(ctx, sx, sy, &line_c, e, inset, if region { 0.2 } else { 0.0 });
                        }
                    }
                    ctx.set_global_alpha(alpha);
                    // Sotto, un filo più largo in contrasto con la nebbia.
                    for (color, w) in [(sty.frontier.1, lw + 2.0), (sty.frontier.0, lw)] {
                        ctx.set_stroke_style_str(color);
                        ctx.set_line_width(w);
                        ctx.stroke();
                    }
                }
            }
            ctx.set_global_alpha(1.0);
            ctx.set_line_cap("square");
        }

        let placed = self.labels(ctx, st, &cam, l, r);

        // Da vicino, il numero della lente (€/m², rendimento, m² del budget, quota di compravendite
        // del comune) su ogni esagono abitato, scuro sui colori chiari e chiaro su quelli scuri;
        // salta gli esagoni dove coprirebbe banner e nomi. Le lenti del censimento non ne hanno.
        if !matches!(st.lens, Lens::Age | Lens::Recent) && r >= CELL_VALUE_R {
            let fs = (r * 0.4).clamp(10.0, 16.0);
            ctx.set_font(&format!("700 {fs:.0}px {}", sty.number_family));
            ctx.set_text_align("center");
            ctx.set_text_baseline("middle");
            for i in range.clone() {
                let c = &level.cells[i];
                let Some((sx, sy)) = screen(i).filter(|_| c.inhabited()) else { continue };
                let Some((text, bg)) = st.cell_number(c) else { continue };
                let hw = fs * 0.3 * text.len() as f64; // metà larghezza, stimata: misurarla costa
                let rect = Rect { x0: sx - hw, y0: sy - fs / 2.0, x1: sx + hw, y1: sy + fs / 2.0 };
                if placed.iter().any(|q| q.hits(&rect, 2.0)) {
                    continue;
                }
                let dark = luminance(bg) > 150.0;
                ctx.set_fill_style_str(if dark { sty.number_text.0 } else { sty.number_text.1 });
                let _ = ctx.fill_text(&text, sx, sy);
            }
        }
    }

    /// Banner dei comuni e nomi delle località; restituisce i riquadri occupati.
    fn labels(&mut self, ctx: &Ctx, st: &State, cam: &Camera, l: usize, r: f64) -> Vec<Rect> {
        let sty = st.style();
        let mut placed: Vec<Rect> = Vec::new();
        let inside = |x: f64, y: f64| x > -80.0 && x < cam.w + 80.0 && y > -40.0 && y < cam.h + 40.0;

        // Banner dei comuni ("città"): prima la disposizione, poi il disegno raggruppato per stile.
        if self.name_w.len() != st.comune_upper.len() {
            ctx.set_font(sty.name_font);
            self.name_w = st.comune_upper.iter().map(|n| text_w(ctx, n)).collect();
        }
        ctx.set_font(sty.value_font);
        let h = BANNER_H;
        let mut banners: Vec<Banner> = Vec::new();
        for &ci in &st.comune_order {
            let ci = ci as usize;
            let c = &st.ds.comuni[ci];
            let (sx, sy) = cam.to_screen(c.label[0], c.label[1]);
            if !inside(sx, sy) {
                continue;
            }
            let val = st.comune_value_text(ci);
            let cap_w = text_w(ctx, &val) + 12.0;
            // La bandiera, dove c'è, chiude il banner a destra come la capsula del valore a sinistra.
            let flag = self.flags.get(ci).is_some_and(|f| f.is_some());
            let w = cap_w + self.name_w[ci] + 14.0 + if flag { h - 2.0 } else { 0.0 };
            let (x0, y0) = (sx - w / 2.0, sy - h - 9.0);
            let rect = Rect { x0, y0, x1: x0 + w, y1: y0 + h + 9.0 };
            if placed.iter().any(|p| p.hits(&rect, 3.0)) {
                continue;
            }
            placed.push(rect);
            banners.push(Banner { ci, x0, y0, w, cap_w, sx, sy, val, flag });
        }

        // Ombra senza sfocatura, poi il fondo.
        for (dy, fill) in [(2.0, sty.banner_shadow), (0.0, sty.banner_bg)] {
            ctx.begin_path();
            for b in &banners {
                round_rect(ctx, b.x0, b.y0 + dy, b.w, h, h / 2.0);
            }
            ctx.set_fill_style_str(fill);
            ctx.fill();
        }
        // Bordo, perno e punto del capoluogo nel colore del comune.
        ctx.set_line_width(1.3);
        for (col, group) in by_color(banners.iter().map(|b| (st.comune_color[b.ci], b))) {
            let css = col.css();
            ctx.begin_path();
            for b in &group {
                round_rect(ctx, b.x0, b.y0, b.w, h, h / 2.0);
                ctx.move_to(b.sx, b.y0 + h);
                ctx.line_to(b.sx, b.sy - 2.0);
            }
            ctx.set_stroke_style_str(&css);
            ctx.stroke();
            ctx.begin_path();
            for b in &group {
                ctx.move_to(b.sx + 2.6, b.sy);
                let _ = ctx.arc(b.sx, b.sy, 2.6, 0.0, std::f64::consts::TAU);
            }
            ctx.set_fill_style_str(&css);
            ctx.fill();
        }
        // Capsula col valore della lente e testi.
        ctx.set_text_baseline("middle");
        ctx.set_text_align("center");
        for b in &banners {
            let vc = st.comune_value_color(b.ci);
            ctx.begin_path();
            round_rect(ctx, b.x0 + 2.0, b.y0 + 2.0, b.cap_w, h - 4.0, (h - 4.0) / 2.0);
            ctx.set_fill_style_str(&vc.css());
            ctx.fill();
            ctx.set_fill_style_str(if luminance(vc) > 150.0 { sty.cap_text.0 } else { sty.cap_text.1 });
            let _ = ctx.fill_text(&b.val, b.x0 + 2.0 + b.cap_w / 2.0, b.y0 + h / 2.0 + 0.5);
        }
        ctx.set_font(sty.name_font);
        ctx.set_text_align("left");
        ctx.set_fill_style_str(sty.banner_ink);
        for b in &banners {
            let _ = ctx.fill_text(&st.comune_upper[b.ci], b.x0 + b.cap_w + 8.0, b.y0 + h / 2.0 + 1.0);
        }
        let fr = h / 2.0 - 2.0;
        for b in banners.iter().filter(|b| b.flag) {
            let img = self.flags.get(b.ci).and_then(|f| f.as_ref());
            let Some(img) = img.filter(|i| i.complete() && i.natural_width() > 0) else { continue };
            let (cx, cy) = (b.x0 + b.w - 2.0 - fr, b.y0 + h / 2.0);
            ctx.save();
            ctx.begin_path();
            let _ = ctx.arc(cx, cy, fr, 0.0, std::f64::consts::TAU);
            ctx.clip();
            // Rimpicciolita di molto: senza la qualità alta il disegno si sgrana.
            let _ = js_sys::Reflect::set(ctx, &"imageSmoothingQuality".into(), &"high".into());
            let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(img, cx - fr, cy - fr, 2.0 * fr, 2.0 * fr);
            ctx.restore();
            // Filo in contrasto col fondo: il nero di Udine resta leggibile sul banner scuro, il
            // bianco su quello chiaro.
            ctx.begin_path();
            let _ = ctx.arc(cx, cy, fr, 0.0, std::f64::consts::TAU);
            ctx.set_line_width(1.0);
            ctx.set_stroke_style_str(sty.flag_ring);
            ctx.stroke();
        }

        self.neighbour_labels(ctx, st, cam, l, r, &mut placed);

        // Località (frazioni, borghi) quando si è abbastanza vicini.
        if l < 2 {
            return placed;
        }
        let max_kind = if l >= 3 && r >= 14.0 { 4 } else if l >= 3 { 3 } else { 2 };
        if self.place_w.len() != st.ds.places.len() {
            self.place_w = vec![f64::NAN; st.ds.places.len()];
        }
        ctx.set_font(sty.place_font);
        ctx.set_text_align("center");
        ctx.set_line_join("round");
        ctx.set_stroke_style_str(sty.place_halo);
        ctx.set_line_width(3.2);
        let mut last_major = None;
        for &pi in &st.place_order {
            let p = &st.ds.places[pi as usize];
            if p.kind > max_kind {
                break;
            }
            let (sx, sy) = cam.to_screen(p.x, p.y);
            if !inside(sx, sy) {
                continue;
            }
            let name = st.place_name(pi as usize);
            let wc = &mut self.place_w[pi as usize];
            if wc.is_nan() {
                *wc = text_w(ctx, name);
            }
            let w = *wc;
            let rect = Rect { x0: sx - w / 2.0, y0: sy - 8.0, x1: sx + w / 2.0, y1: sy + 8.0 };
            if placed.iter().any(|q| q.hits(&rect, 4.0)) {
                continue;
            }
            placed.push(rect);
            let _ = ctx.stroke_text(name, sx, sy);
            let major = p.kind <= 1;
            if last_major != Some(major) {
                ctx.set_fill_style_str(if major { sty.place_ink.0 } else { sty.place_ink.1 });
                last_major = Some(major);
            }
            let _ = ctx.fill_text(name, sx, sy);
        }
        placed
    }

    /// Nomi delle terre attorno all'area, nella nebbia o appena fuori, mai sopra l'area o sopra
    /// un'altra terra: da uno dei posti scelti dalla pipeline il nome si allontana dall'area finché
    /// non sta tutto sulla sua terra o sul vuoto. Lo stesso nome si ripete solo lontano.
    fn neighbour_labels(&self, ctx: &Ctx, st: &State, cam: &Camera, l: usize, r: f64, placed: &mut Vec<Rect>) {
        let (li, fog) = (&st.idx[l], &st.ds.levels[l].fog);
        let sty = st.style();
        // Di chi è un punto dello schermo: `None` per l'area, altrimenti la terra (`NO_NEIGHBOUR`: il vuoto).
        let owner = |sx: f64, sy: f64| {
            let (x, y) = cam.to_world(sx, sy);
            let h = li.layout.hex_at(x, y);
            (!li.map.contains_key(&h)).then(|| li.fog_map.get(&h).map_or(NO_NEIGHBOUR, |&i| fog[i as usize].neighbour))
        };
        // Prima gli Stati, poi le regioni, poi il mare.
        let mut order: Vec<usize> = (0..st.ds.neighbours.len()).collect();
        order.sort_by_key(|&k| st.ds.neighbours[k].realm as u8);
        let reach = PUSH_STEP * PUSH_STEPS as f64;
        let mut shown: Vec<(usize, f64, f64)> = Vec::new();
        ctx.save();
        ctx.set_text_align("center");
        ctx.set_text_baseline("middle");
        ctx.set_line_join("round");
        ctx.set_line_width(3.0);
        ctx.set_stroke_style_str(sty.realm_halo);
        for k in order {
            let nb = &st.ds.neighbours[k];
            let (font, size, spacing) = sty.realm_font[nb.realm as usize];
            ctx.set_font(font);
            let _ = js_sys::Reflect::set(ctx, &"letterSpacing".into(), &format!("{spacing}px").into());
            ctx.set_fill_style_str(if nb.realm == Realm::Sea { sty.realm_ink.1 } else { sty.realm_ink.0 });
            let name = &st.neighbour_names[k];
            let w = text_w(ctx, name);
            // Punti di controllo più fitti degli esagoni, perché nessuno sfugga.
            let gap = r.clamp(4.0, 12.0);
            let (nx, ny) = (((w + 4.0) / gap).ceil().max(2.0) as usize, ((size * 1.2) / gap).ceil().max(2.0) as usize);
            // Da lontano (tutta l'area in vista) nell'ordine della pipeline, dal posto a metà della
            // fascia; da vicino prima i posti più vicini al centro della vista: il nome sta dove si guarda.
            let mut spots: Vec<(f64, f64, &LabelAnchor)> = nb
                .labels
                .iter()
                .map(|a| {
                    let (sx, sy) = cam.to_screen(a.x, a.y);
                    (sx, sy, a)
                })
                .filter(|&(sx, sy, _)| sx > -reach - w && sx < cam.w + reach + w && sy > -reach && sy < cam.h + reach)
                .collect();
            let center = |x: f64, y: f64| (x - cam.w / 2.0).hypot(y - cam.h / 2.0);
            if l >= 2 {
                spots.sort_by(|p, q| center(p.0, p.1).total_cmp(&center(q.0, q.1)));
            }
            for (sx, sy, a) in spots {
                if shown.iter().any(|&(j, x, y)| j == k && (x - sx).hypot(y - sy) < SAME_NAME_GAP) {
                    continue;
                }
                let found = (0..=PUSH_STEPS).find_map(|s| {
                    let t = s as f64 * PUSH_STEP;
                    let (cx, cy) = (sx + a.dx as f64 * t, sy - a.dy as f64 * t);
                    let rect = Rect { x0: cx - w / 2.0 - 2.0, y0: cy - size * 0.6, x1: cx + w / 2.0 + 2.0, y1: cy + size * 0.6 };
                    let free = (0..=nx).all(|i| {
                        (0..=ny).all(|j| {
                            let px = rect.x0 + (rect.x1 - rect.x0) * i as f64 / nx as f64;
                            let py = rect.y0 + (rect.y1 - rect.y0) * j as f64 / ny as f64;
                            owner(px, py).is_some_and(|o| o as usize == k || o == NO_NEIGHBOUR)
                        })
                    });
                    (free && !placed.iter().any(|p| p.hits(&rect, 4.0))).then_some((rect, cx, cy))
                });
                let Some((rect, cx, cy)) = found else { continue };
                placed.push(rect);
                shown.push((k, cx, cy));
                // La spaziatura segue anche l'ultima lettera: si ricentra il testo.
                let _ = ctx.stroke_text(name, cx + spacing / 2.0, cy);
                let _ = ctx.fill_text(name, cx + spacing / 2.0, cy);
            }
        }
        ctx.restore();
    }
}

/// Aggiunge al path il lato `e` dell'esagono centrato in (`sx`, `sy`) con vertici `c`: `inset`
/// lo sposta verso il centro (frazione del raggio), `trim` lo accorcia ai due estremi
/// (frazione della lunghezza).
pub(crate) fn edge_to(ctx: &Ctx, sx: f64, sy: f64, c: &[(f64, f64); 6], e: u8, inset: f64, trim: f64) {
    let k = 1.0 - inset;
    let (a, b) = (c[e as usize], c[(e as usize + 1) % 6]);
    let (a, b) = ((a.0 + (b.0 - a.0) * trim, a.1 + (b.1 - a.1) * trim), (b.0 + (a.0 - b.0) * trim, b.1 + (a.1 - b.1) * trim));
    ctx.move_to(sx + a.0 * k, sy + a.1 * k);
    ctx.line_to(sx + b.0 * k, sy + b.1 * k);
}

/// Dove copiare il buffer (disegnato con `buf`) per la camera `cam`: x, y, larghezza, altezza.
fn placement(buf: &Camera, cam: &Camera) -> (f64, f64, f64, f64) {
    let z = cam.scale / buf.scale;
    let (dw, dh) = (buf.w * z, buf.h * z);
    let dx = cam.w / 2.0 + (buf.cx - cam.cx) * cam.scale - dw / 2.0;
    let dy = cam.h / 2.0 - (buf.cy - cam.cy) * cam.scale - dh / 2.0;
    (dx, dy, dw, dh)
}

/// La copia copre tutta la vista?
fn covers(p: &(f64, f64, f64, f64), cam: &Camera) -> bool {
    p.0 <= 0.5 && p.1 <= 0.5 && p.0 + p.2 >= cam.w - 0.5 && p.1 + p.3 >= cam.h - 0.5
}

/// Vertici dell'esagono di raggio `k` px, relativi al centro, in coordinate schermo.
pub(crate) fn corners(k: f64) -> [(f64, f64); 6] {
    CORNER_UNIT.map(|(dx, dy)| (dx * k, -dy * k))
}

/// Pseudo-casuale stabile per cella, per variare i simboli del terreno.
fn seed(q: i32, r: i32) -> u32 {
    let h = (q as u32).wrapping_mul(0x9E37_79B9) ^ (r as u32).wrapping_mul(0x85EB_CA6B);
    h ^ (h >> 15)
}

/// Lati di `list` (ordinata per cella) che appartengono alle righe `range`.
fn edge_slice<'a>(list: &'a [(u32, u8)], range: &Range<usize>) -> &'a [(u32, u8)] {
    let a = list.partition_point(|e| (e.0 as usize) < range.start);
    let b = list.partition_point(|e| (e.0 as usize) < range.end);
    &list[a..b]
}

/// Raggruppa per colore, nell'ordine di prima comparsa.
fn by_color<T>(items: impl IntoIterator<Item = (Rgb, T)>) -> Vec<(Rgb, Vec<T>)> {
    let mut out: Vec<(Rgb, Vec<T>)> = Vec::new();
    for (col, x) in items {
        match out.iter_mut().find(|(c, _)| *c == col) {
            Some((_, v)) => v.push(x),
            None => out.push((col, vec![x])),
        }
    }
    out
}

fn text_w(ctx: &Ctx, s: &str) -> f64 {
    ctx.measure_text(s).map(|m| m.width()).unwrap_or(8.0 * s.len() as f64)
}

/// Sotto-percorso esagonale (il `fill()` chiude da sé i sotto-percorsi).
pub(crate) fn hex_path(ctx: &Ctx, sx: f64, sy: f64, c: &[(f64, f64); 6]) {
    ctx.move_to(sx + c[0].0, sy + c[0].1);
    for p in &c[1..] {
        ctx.line_to(sx + p.0, sy + p.1);
    }
}

/// Simboli del terreno sotto la nebbia: monti (con neve sulle cime), colline, onde.
fn draw_glyphs(ctx: &Ctx, sty: &MapStyle, glyphs: &[Glyph], r: f64) {
    if glyphs.is_empty() {
        return;
    }
    let g = r.min(28.0);
    // Geometria del monte: vetta, base sinistra, piede della cresta, base destra.
    let mount = |m: &Glyph| {
        let jx = ((m.seed & 0xff) as f64 / 255.0 - 0.5) * 0.24 * g;
        let s = 0.85 + ((m.seed >> 8) & 0xff) as f64 / 255.0 * 0.25;
        let (cx, by) = (m.sx + jx, m.sy + 0.36 * g);
        ((cx, m.sy - 0.52 * g * s), (cx - 0.6 * g * s, by), (cx + 0.08 * g * s, by), (cx + 0.6 * g * s, by))
    };
    let is_mount = |m: &&Glyph| matches!(m.relief, Relief::Mountains | Relief::Peaks);
    let (lit_fill, dark_fill, ink, snow) = sty.mount;
    for (lit, fill) in [(true, lit_fill), (false, dark_fill)] {
        ctx.begin_path();
        for m in glyphs.iter().filter(is_mount) {
            let (top, left, foot, right) = mount(m);
            ctx.move_to(top.0, top.1);
            let (a, b) = if lit { (left, foot) } else { (foot, right) };
            ctx.line_to(a.0, a.1);
            ctx.line_to(b.0, b.1);
        }
        ctx.set_fill_style_str(fill);
        ctx.fill();
    }
    ctx.begin_path();
    for m in glyphs.iter().filter(|m| m.relief == Relief::Peaks) {
        let (top, left, _, right) = mount(m);
        let t = 0.38;
        let lerp = |p: (f64, f64)| (top.0 + (p.0 - top.0) * t, top.1 + (p.1 - top.1) * t);
        let (a, b) = (lerp(left), lerp(right));
        ctx.move_to(top.0, top.1);
        ctx.line_to(a.0, a.1);
        ctx.line_to(top.0 + 0.04 * g, top.1 + (a.1 - top.1) * 0.7);
        ctx.line_to(b.0, b.1);
    }
    ctx.set_fill_style_str(snow);
    ctx.fill();
    // Sulla carta: profilo e cresta a inchiostro, come nei monti disegnati a mano.
    if let Some(ink) = ink {
        ctx.begin_path();
        for m in glyphs.iter().filter(is_mount) {
            let (top, left, foot, right) = mount(m);
            ctx.move_to(left.0, left.1);
            ctx.line_to(top.0, top.1);
            ctx.line_to(right.0, right.1);
            // Cresta: dalla vetta verso il piede, senza arrivarci.
            ctx.move_to(top.0, top.1);
            ctx.line_to(top.0 + (foot.0 - top.0) * 0.7, top.1 + (foot.1 - top.1) * 0.7);
        }
        ctx.set_line_join("round");
        ctx.set_line_cap("round");
        ctx.set_stroke_style_str(ink);
        ctx.set_line_width((0.06 * g).max(1.0));
        ctx.stroke();
    }

    ctx.set_line_cap("round");
    if r >= 9.0 {
        ctx.begin_path();
        for m in glyphs.iter().filter(|m| m.relief == Relief::Hills) {
            for (dx, dy, rr) in [(-0.22, 0.12, 0.26), (0.2, 0.22, 0.19)] {
                let (cx, cy, rad) = (m.sx + dx * g, m.sy + dy * g, rr * g);
                ctx.move_to(cx - rad, cy);
                let _ = ctx.arc(cx, cy, rad, std::f64::consts::PI, std::f64::consts::TAU);
            }
        }
        ctx.set_stroke_style_str(sty.hills);
        ctx.set_line_width((0.06 * g).max(1.0));
        ctx.stroke();
    }
    if r >= 10.0 {
        ctx.begin_path();
        for m in glyphs.iter().filter(|m| m.relief == Relief::Water) {
            for (dx, dy, w) in [(-0.05, -0.08, 0.36), (0.12, 0.22, 0.26)] {
                let (x0, y) = (m.sx + (dx - w) * g, m.sy + dy * g);
                let step = w * g;
                ctx.move_to(x0, y);
                ctx.quadratic_curve_to(x0 + step / 2.0, y - 0.12 * g, x0 + step, y);
                ctx.quadratic_curve_to(x0 + step * 1.5, y + 0.12 * g, x0 + 2.0 * step, y);
            }
        }
        ctx.set_stroke_style_str(sty.waves);
        ctx.set_line_width((0.05 * g).max(1.0));
        ctx.stroke();
    }
}

/// Sotto-percorso rettangolare con angoli arrotondati (senza `begin_path`, per raggruppare).
fn round_rect(ctx: &Ctx, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(h / 2.0).min(w / 2.0);
    ctx.move_to(x + r, y);
    let _ = ctx.arc_to(x + w, y, x + w, y + h, r);
    let _ = ctx.arc_to(x + w, y + h, x, y + h, r);
    let _ = ctx.arc_to(x, y + h, x, y, r);
    let _ = ctx.arc_to(x, y, x + w, y, r);
    ctx.close_path();
}

fn luminance(c: Rgb) -> f64 {
    0.2126 * c.0 as f64 + 0.7152 * c.1 as f64 + 0.0722 * c.2 as f64
}
