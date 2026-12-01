//! Minimappa: zoomando molto (vedi [`crate::state::MINIMAP_SHOW`]) compare in basso a destra,
//! accanto ai pulsanti dello zoom, con la sagoma della regione, i quattro capoluoghi e il riquadro della vista. Toccandola o
//! trascinandola si sposta la mappa allo stesso zoom.
//!
//! [`Fit`] è la geometria (mondo ↔ pixel della minimappa), provata anche fuori dal browser;
//! il disegno e i tocchi sono in `Minimap`, solo per il browser.

use crate::state::Camera;

/// Margine (px) tra la sagoma e il bordo della minimappa.
pub const PAD: f64 = 6.0;
/// Lato minimo (px) del riquadro della vista: allo zoom massimo sarebbe di un paio di pixel.
pub const MIN_RECT: f64 = 10.0;
/// Capoluoghi delle ex province (codici ISTAT): Udine, Pordenone, Gorizia, Trieste.
pub const CITIES: [u32; 4] = [30129, 93033, 31007, 32006];

/// Il riquadro della regione adattato a una minimappa di `w`×`h` pixel CSS, centrato.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    x0: f64,
    y1: f64,
    /// Pixel per metro.
    pub k: f64,
    ox: f64,
    oy: f64,
}

impl Fit {
    pub fn new(bbox: [f64; 4], w: f64, h: f64, pad: f64) -> Fit {
        let (bw, bh) = ((bbox[2] - bbox[0]).max(1.0), (bbox[3] - bbox[1]).max(1.0));
        let k = ((w - 2.0 * pad) / bw).min((h - 2.0 * pad) / bh).max(1e-9);
        Fit { x0: bbox[0], y1: bbox[3], k, ox: (w - bw * k) / 2.0, oy: (h - bh * k) / 2.0 }
    }

    pub fn to_mini(&self, x: f64, y: f64) -> (f64, f64) {
        (self.ox + (x - self.x0) * self.k, self.oy + (self.y1 - y) * self.k)
    }

    pub fn to_world(&self, mx: f64, my: f64) -> (f64, f64) {
        (self.x0 + (mx - self.ox) / self.k, self.y1 - (my - self.oy) / self.k)
    }

    /// Riquadro della vista sulla minimappa, [x0, y0, x1, y1]: mai più piccolo di `MIN_RECT`
    /// attorno al centro della vista, tagliato ai bordi della minimappa.
    pub fn view_rect(&self, cam: &Camera, w: f64, h: f64) -> [f64; 4] {
        let v = cam.view_bbox(0.0);
        let ((ax, ay), (bx, by)) = (self.to_mini(v[0], v[3]), self.to_mini(v[2], v[1]));
        let (cx, cy) = self.to_mini(cam.cx, cam.cy);
        let grow = |lo: f64, hi: f64, c: f64| if hi - lo < MIN_RECT { (c - MIN_RECT / 2.0, c + MIN_RECT / 2.0) } else { (lo, hi) };
        let ((x0, x1), (y0, y1)) = (grow(ax, bx, cx), grow(ay, by, cy));
        [x0.max(0.0), y0.max(0.0), x1.min(w), y1.min(h)]
    }
}

#[cfg(target_arch = "wasm32")]
pub use web_impl::Minimap;

#[cfg(target_arch = "wasm32")]
mod web_impl {
    use wasm_bindgen::{JsCast, JsValue};
    use web_sys::{CanvasRenderingContext2d as Ctx, Element, HtmlCanvasElement};

    use super::{Fit, CITIES, PAD};
    use crate::render::{corners, edge_to, hex_path};
    use crate::state::{Camera, State};
    use crate::theme::Theme;

    pub struct Minimap {
        /// Il riquadro attorno al canvas (`#minimap`): riceve i tocchi, compare e sparisce.
        boxel: Element,
        canvas: HtmlCanvasElement,
        ctx: Ctx,
        /// Sagoma della regione, ridisegnata solo al cambio di stile o di dimensioni.
        base: HtmlCanvasElement,
        bctx: Ctx,
        base_key: Option<(Theme, u32, u32)>,
        /// Camera dell'ultimo disegno.
        shown: Option<Camera>,
        pub visible: bool,
        /// Dimensioni CSS del canvas.
        size: (f64, f64),
        /// Puntatore che trascina e distanza (m) tra il punto preso e il centro della vista.
        grab: Option<(i32, (f64, f64))>,
    }

    impl Minimap {
        pub fn new(boxel: Element, canvas: HtmlCanvasElement, bbox: [f64; 4]) -> Result<Minimap, JsValue> {
            let doc = web_sys::window().and_then(|w| w.document()).ok_or("document assente")?;
            let ctx: Ctx = canvas.get_context("2d")?.ok_or("Canvas 2D non disponibile")?.dyn_into()?;
            let base: HtmlCanvasElement = doc.create_element("canvas")?.dyn_into()?;
            let bctx: Ctx = base.get_context("2d")?.ok_or("Canvas 2D non disponibile")?.dyn_into()?;
            // Proporzioni della regione: l'altezza segue la larghezza scelta dal CSS.
            let ratio = format!("{:.0} / {:.0}", (bbox[2] - bbox[0]).max(1.0), (bbox[3] - bbox[1]).max(1.0));
            canvas.style().set_property("aspect-ratio", &ratio)?;
            Ok(Minimap { boxel, canvas, ctx, base, bctx, base_key: None, shown: None, visible: false, size: (0.0, 0.0), grab: None })
        }

        fn fit(&self, st: &State) -> Fit {
            Fit::new(st.ds.bbox, self.size.0, self.size.1, PAD)
        }

        /// Mostra o nasconde la minimappa secondo lo zoom e, se si vede, la ridisegna quando la
        /// vista, lo stile o le dimensioni cambiano.
        pub fn draw(&mut self, st: &State, dpr: f64) {
            let vis = st.minimap_visible(self.visible);
            if vis != self.visible {
                self.visible = vis;
                self.shown = None;
                let _ = self.boxel.class_list().toggle_with_force("on", vis);
                let _ = self.boxel.set_attribute("aria-hidden", if vis { "false" } else { "true" });
            }
            if !vis {
                self.grab = None;
                return;
            }
            // Le dimensioni si leggono qui: cambiano col CSS (telefono, pannello aperto) anche
            // senza un ridimensionamento della finestra; a zero è nascosta dal CSS.
            let (w, h) = (self.canvas.client_width() as f64, self.canvas.client_height() as f64);
            if w < 1.0 || h < 1.0 {
                return;
            }
            let (pw, ph) = ((w * dpr).round() as u32, (h * dpr).round() as u32);
            if self.canvas.width() != pw || self.canvas.height() != ph {
                self.canvas.set_width(pw);
                self.canvas.set_height(ph);
                self.shown = None;
            }
            self.size = (w, h);
            if self.base_key != Some((st.theme, pw, ph)) {
                self.draw_base(st, pw, ph, dpr);
                self.base_key = Some((st.theme, pw, ph));
                self.shown = None;
            }
            if self.shown == Some(st.cam) {
                return;
            }
            self.shown = Some(st.cam);

            let ctx = &self.ctx;
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            ctx.clear_rect(0.0, 0.0, pw as f64, ph as f64);
            let _ = ctx.draw_image_with_html_canvas_element(&self.base, 0.0, 0.0);
            let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
            let sty = st.style();
            let [x0, y0, x1, y1] = self.fit(st).view_rect(&st.cam, w, h);
            ctx.set_fill_style_str(sty.minimap.fill);
            ctx.fill_rect(x0, y0, x1 - x0, y1 - y0);
            // Il riquadro nei colori del mirino da tastiera: bordo in contrasto, poi la linea.
            ctx.set_line_join("round");
            for (color, lw) in [(sty.crosshair[0].0, 3.5), (sty.crosshair[1].0, 1.5)] {
                ctx.set_stroke_style_str(color);
                ctx.set_line_width(lw);
                ctx.stroke_rect(x0, y0, x1 - x0, y1 - y0);
            }
        }

        /// Sagoma della regione con gli esagoni da 1,5 km (in un solo tracciato, senza fessure tra
        /// esagoni vicini), il contorno e i capoluoghi.
        fn draw_base(&mut self, st: &State, pw: u32, ph: u32, dpr: f64) {
            self.base.set_width(pw);
            self.base.set_height(ph);
            let ctx = &self.bctx;
            let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
            let fit = Fit::new(st.ds.bbox, pw as f64 / dpr, ph as f64 / dpr, PAD);
            let sty = st.style().minimap;
            let l = st.ds.levels.len().min(2).saturating_sub(1);
            let (level, li) = (&st.ds.levels[l], &st.idx[l]);
            let r = level.size * fit.k;
            let center = |i: usize| {
                let (x, y) = li.layout.center(level.cells[i].hex());
                fit.to_mini(x, y)
            };

            let c = corners(r * 1.05);
            ctx.begin_path();
            for i in 0..level.cells.len() {
                let (sx, sy) = center(i);
                hex_path(ctx, sx, sy, &c);
                ctx.close_path();
            }
            ctx.set_fill_style_str(sty.land);
            ctx.fill();

            let c = corners(r);
            ctx.begin_path();
            for &(i, e) in &li.outer {
                let (sx, sy) = center(i as usize);
                edge_to(ctx, sx, sy, &c, e, 0.0, 0.0);
            }
            ctx.set_line_cap("round");
            ctx.set_line_width(1.0);
            ctx.set_stroke_style_str(sty.edge);
            ctx.stroke();

            ctx.begin_path();
            for c in st.ds.comuni.iter().filter(|c| CITIES.contains(&c.istat)) {
                let (sx, sy) = fit.to_mini(c.label[0], c.label[1]);
                ctx.move_to(sx + 2.2, sy);
                let _ = ctx.arc(sx, sy, 2.2, 0.0, std::f64::consts::TAU);
            }
            ctx.set_fill_style_str(sty.city);
            ctx.fill();
        }

        /// Punto della minimappa (coordinate del client) in coordinate mondo, dentro la regione.
        fn world_at(&self, st: &State, client_x: f64, client_y: f64) -> (f64, f64) {
            let r = self.canvas.get_bounding_client_rect();
            let (x, y) = self.fit(st).to_world(client_x - r.left(), client_y - r.top());
            let b = st.ds.bbox;
            (x.clamp(b[0], b[2]), y.clamp(b[1], b[3]))
        }

        /// Pressione: sul riquadro lo si prende per trascinarlo; altrove la vista vola lì, allo
        /// stesso zoom, e un trascinamento parte da lì. `false` se la minimappa è nascosta.
        pub fn press(&mut self, st: &mut State, pointer: i32, client_x: f64, client_y: f64, now: f64) -> bool {
            if !self.visible || self.size.0 < 1.0 {
                return false;
            }
            let (x, y) = self.world_at(st, client_x, client_y);
            let r = self.canvas.get_bounding_client_rect();
            let (mx, my) = (client_x - r.left(), client_y - r.top());
            let [x0, y0, x1, y1] = self.fit(st).view_rect(&st.cam, self.size.0, self.size.1);
            let on_rect = mx >= x0 - 3.0 && mx <= x1 + 3.0 && my >= y0 - 3.0 && my <= y1 + 3.0;
            let offset = if on_rect {
                (x - st.cam.cx, y - st.cam.cy)
            } else {
                st.fly_to(x, y, st.cam.scale, now);
                (0.0, 0.0)
            };
            self.grab = Some((pointer, offset));
            let _ = self.boxel.set_pointer_capture(pointer);
            let _ = self.boxel.class_list().add_1("grabbing");
            true
        }

        /// Trascinamento: la vista segue il punto preso. `true` se la vista è cambiata.
        pub fn drag(&mut self, st: &mut State, pointer: i32, client_x: f64, client_y: f64) -> bool {
            let Some((_, (ox, oy))) = self.grab.filter(|g| g.0 == pointer) else { return false };
            let (x, y) = self.world_at(st, client_x, client_y);
            st.center_on(x - ox, y - oy);
            true
        }

        pub fn release(&mut self, pointer: i32) {
            if self.grab.is_some_and(|g| g.0 == pointer) {
                self.grab = None;
                let _ = self.boxel.class_list().remove_1("grabbing");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BBOX: [f64; 4] = [100_000.0, 5_000_000.0, 250_000.0, 5_120_000.0];

    #[test]
    fn world_and_minimap_round_trip() {
        let f = Fit::new(BBOX, 200.0, 160.0, PAD);
        for (x, y) in [(100_000.0, 5_000_000.0), (180_123.0, 5_064_321.0), (250_000.0, 5_120_000.0)] {
            let (mx, my) = f.to_mini(x, y);
            let (wx, wy) = f.to_world(mx, my);
            assert!((wx - x).abs() < 1e-6 && (wy - y).abs() < 1e-6);
        }
        // Qui il lato più stretto è l'altezza: tocca il margine, la larghezza è centrata; il nord è in alto.
        let (l, t) = f.to_mini(BBOX[0], BBOX[3]);
        let (r, b) = f.to_mini(BBOX[2], BBOX[1]);
        assert!((t - PAD).abs() < 1e-9 && (b - (160.0 - PAD)).abs() < 1e-9, "{t} {b}");
        assert!(l > PAD && r < 200.0 - PAD && ((l + r) / 2.0 - 100.0).abs() < 1e-9, "{l} {r}");
    }

    #[test]
    fn view_rect_is_clipped_and_never_tiny() {
        let (w, h) = (200.0, 160.0);
        let f = Fit::new(BBOX, w, h, PAD);
        // Vista di 30×20 km al centro: un riquadro proporzionato.
        let cam = Camera { cx: 175_000.0, cy: 5_060_000.0, scale: 0.05, w: 1500.0, h: 1000.0 };
        let [x0, y0, x1, y1] = f.view_rect(&cam, w, h);
        assert!(((x1 - x0) - 30_000.0 * f.k).abs() < 1e-9 && ((y1 - y0) - 20_000.0 * f.k).abs() < 1e-9);
        // Zoom massimo nell'angolo nord-ovest: almeno MIN_RECT, dentro la minimappa.
        let cam = Camera { cx: BBOX[0], cy: BBOX[3], scale: 0.8, w: 1400.0, h: 900.0 };
        let [x0, y0, x1, y1] = f.view_rect(&cam, w, h);
        assert!(x1 - x0 >= MIN_RECT - 1e-9 && y1 - y0 >= MIN_RECT - 1e-9);
        assert!(x0 >= 0.0 && y0 >= 0.0);
        // Vista più grande della minimappa: tagliata ai bordi.
        let cam = Camera { cx: 175_000.0, cy: 5_060_000.0, scale: 0.001, w: 1400.0, h: 900.0 };
        assert_eq!(f.view_rect(&cam, w, h), [0.0, 0.0, w, h]);
    }
}
