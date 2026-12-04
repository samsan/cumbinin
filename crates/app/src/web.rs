//! Collegamento al browser: caricamento dati, ciclo di disegno, eventi, lingua e tastiera.

use std::cell::{Cell, RefCell};

use cumbinin_core::model::{format_semester, Dataset, Market, FORMAT_VERSION};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    CanvasRenderingContext2d, Document, Element, Event, EventTarget, HtmlCanvasElement, HtmlElement, HtmlImageElement, HtmlInputElement,
    KeyboardEvent, MouseEvent, PointerEvent, Response, WheelEvent,
};

use crate::fmt::{self, esc};
use crate::i18n::{fill, Lang};
use crate::minimap::Minimap;
use crate::render;
use crate::state::{budget_steps, Lens, SearchHit, State, BUDGET_STEP};
use crate::theme::Theme;
use crate::ui;

struct App {
    st: State,
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    fx_canvas: HtmlCanvasElement,
    fx: CanvasRenderingContext2d,
    renderer: render::Renderer,
    mini: Minimap,
    dpr: f64,
    /// Puntatori premuti: (id, posizione).
    pointers: Vec<(i32, (f64, f64))>,
    drag: Option<Drag>,
    pinch: Option<f64>,
    hits: Vec<SearchHit>,
    /// Cella, generazione dei colori (cambia con lente, sezione, tipologia, periodo, tavolozza
    /// e stile) e lingua del pannello mostrato.
    panel_key: Option<(usize, u32, u32, Lang)>,
}

struct Drag {
    start: (f64, f64),
    last: (f64, f64),
    moved: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static RAF: RefCell<Option<Closure<dyn FnMut(f64)>>> = const { RefCell::new(None) };
    static FRAME_PENDING: Cell<bool> = const { Cell::new(false) };
    /// Dove riportare il fuoco quando si chiude una finestra.
    static RETURN_FOCUS: RefCell<Option<HtmlElement>> = const { RefCell::new(None) };
}

const LANG_KEY: &str = "cumbinin.lang";
const CVD_KEY: &str = "cumbinin.cvd";
const THEME_KEY: &str = "cumbinin.theme";
const LEGEND_KEY: &str = "cumbinin.legend";
/// Budget per comprare e per affittare: "100000,500".
const BUDGET_KEY: &str = "cumbinin.budget";

/// Bandiere sui banner, per codice ISTAT del comune: solo i capoluoghi delle ex province e solo
/// perché documentate (fonti e licenze in `web/flags/LICENZE.txt` e nella finestra Fonti).
const FLAGS: [(u32, &str); 4] = [
    (30129, "flags/udine.svg"),
    (32006, "flags/trieste.png"),
    (31007, "flags/gorizia.png"),
    (93033, "flags/pordenone.svg"),
];

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.borrow_mut().as_mut().map(f))
}

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

fn doc() -> Document {
    window().document().expect("document")
}

fn el(id: &str) -> Element {
    doc().get_element_by_id(id).unwrap_or_else(|| panic!("#{id} mancante"))
}

fn focus(id: &str) {
    if let Ok(e) = el(id).dyn_into::<HtmlElement>() {
        let _ = e.focus();
    }
}

fn set_text(id: &str, s: &str) {
    el(id).set_text_content(Some(s));
}

/// Etichetta accessibile e suggerimento al passaggio del mouse.
fn set_label(id: &str, s: &str) {
    let e = el(id);
    let _ = e.set_attribute("aria-label", s);
    let _ = e.set_attribute("title", s);
}

/// Toglie il fuoco da `container` se ce l'ha dentro: un elemento chiuso non deve trattenerlo.
fn release_focus(container: &Element) {
    if let Some(a) = doc().active_element() {
        if container.contains(Some(&a)) {
            if let Ok(a) = a.dyn_into::<HtmlElement>() {
                let _ = a.blur();
            }
        }
    }
}

fn set_flag(e: &Element, attr: &str, on: bool) {
    let _ = if on { e.set_attribute(attr, "") } else { e.remove_attribute(attr) };
}

fn on<E: JsCast + 'static>(target: &EventTarget, ev: &str, mut f: impl FnMut(E) + 'static) {
    let c = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
        if let Ok(e) = e.dyn_into::<E>() {
            f(e)
        }
    });
    target
        .add_event_listener_with_callback(ev, c.as_ref().unchecked_ref())
        .expect("addEventListener");
    c.forget();
}

fn on_click(id: &str, f: impl FnMut(MouseEvent) + 'static) {
    on::<MouseEvent>(&el(id).into(), "click", f);
}

/// Scarica le bandiere; appena una è pronta la mappa si ridisegna col cerchio sul banner.
fn load_flags() {
    for (istat, src) in FLAGS {
        let Some(ci) = with_app(|a| a.st.ds.comuni.iter().position(|c| c.istat == istat)).flatten() else { continue };
        let Ok(img) = HtmlImageElement::new() else { continue };
        on::<Event>(img.as_ref(), "load", |_| {
            with_app(|a| a.renderer.invalidate());
            request_frame();
        });
        img.set_src(src);
        with_app(|a| a.renderer.set_flag(ci, img));
    }
}

fn now() -> f64 {
    window().performance().map(|p| p.now()).unwrap_or(0.0)
}

fn storage_get(k: &str) -> Option<String> {
    window().local_storage().ok().flatten()?.get_item(k).ok().flatten()
}

fn storage_set(k: &str, v: &str) {
    if let Ok(Some(s)) = window().local_storage() {
        let _ = s.set_item(k, v);
    }
}

fn request_frame() {
    if FRAME_PENDING.with(|p| p.replace(true)) {
        return;
    }
    RAF.with(|r| {
        if let Some(cb) = r.borrow().as_ref() {
            let _ = window().request_animation_frame(cb.as_ref().unchecked_ref());
        }
    });
}

fn frame(_t: f64) {
    FRAME_PENDING.with(|p| p.set(false));
    let t = now();
    let again = with_app(|a| {
        let animating = a.st.step_anim(t);
        if a.st.crosshair {
            a.st.hover = a.st.hit(a.st.cam.w / 2.0, a.st.cam.h / 2.0);
        }
        let settling = a.renderer.draw(&a.ctx, &a.fx, &a.st, a.dpr, t);
        sync_panel(a);
        if a.st.egg_check() {
            show_egg();
        }
        // Dopo il pannello: sul telefono, aperto, nasconde la minimappa (e ne azzera le dimensioni).
        a.mini.draw(&a.st, a.dpr);
        animating || settling
    })
    .unwrap_or(false);
    if again {
        request_frame();
    }
}

/// La sorpresa (vedi `State::egg_check`): una W che dal centro si allarga a tutto schermo e
/// svanisce in 3 secondi (`.egg` nel CSS); finita l'animazione, l'elemento se ne va.
fn show_egg() {
    let (Ok(w), Some(body)) = (doc().create_element("div"), doc().body()) else { return };
    w.set_class_name("egg");
    let _ = w.set_attribute("aria-hidden", "true");
    w.set_text_content(Some("W"));
    let _ = body.append_child(&w);
    on::<Event>(&w.clone().into(), "animationend", move |_| w.remove());
}

/// Lingua iniziale: la scelta salvata, altrimenti quella del browser (inglese se non è
/// italiano né friulano).
fn initial_lang() -> Lang {
    storage_get(LANG_KEY)
        .and_then(|s| Lang::from_code(&s))
        .or_else(|| window().navigator().language().and_then(|s| Lang::from_code(&s)))
        .unwrap_or(Lang::En)
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(async {
        if let Err(e) = boot().await {
            let msg = e.as_string().unwrap_or_else(|| format!("{e:?}"));
            web_sys::console::error_1(&JsValue::from_str(&msg));
            if let Some(l) = doc().get_element_by_id("loading") {
                l.set_inner_html(&format!("<div class=\"err\">{}</div>", fill(initial_lang().t().boot_error, &[&esc(&msg)])));
            }
        }
    });
}

async fn fetch_bytes(url: &str) -> Result<Vec<u8>, JsValue> {
    let resp: Response = JsFuture::from(window().fetch_with_str(url)).await?.dyn_into()?;
    if !resp.ok() {
        return Err(JsValue::from_str(&format!("{url}: HTTP {}", resp.status())));
    }
    let buf = JsFuture::from(resp.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

fn context_2d(canvas: &HtmlCanvasElement) -> Result<CanvasRenderingContext2d, JsValue> {
    Ok(canvas.get_context("2d")?.ok_or_else(|| JsValue::from_str("Canvas 2D non disponibile"))?.dyn_into()?)
}

async fn boot() -> Result<(), JsValue> {
    let bytes = fetch_bytes("assets/fvg.bin").await?;
    let ds = Dataset::from_bytes(&bytes).map_err(|e| JsValue::from_str(&format!("dataset non valido: {e}")))?;
    if ds.format != FORMAT_VERSION {
        return Err(JsValue::from_str("versione del dataset non compatibile: ricostruisci con `cumbinin-data build`"));
    }
    let canvas: HtmlCanvasElement = el("map").dyn_into()?;
    let ctx = context_2d(&canvas)?;
    let fx_canvas: HtmlCanvasElement = el("fx").dyn_into()?;
    let fx = context_2d(&fx_canvas)?;
    let (w, h) = (canvas.client_width().max(1) as f64, canvas.client_height().max(1) as f64);
    let mut st = State::new(ds, w, h);
    st.set_lang(initial_lang());
    st.set_cvd(storage_get(CVD_KEY).as_deref() == Some("1"));
    st.set_theme(storage_get(THEME_KEY).and_then(|s| Theme::from_code(&s)).unwrap_or_default());
    theme_page(st.theme);
    if let Some(b) = storage_get(BUDGET_KEY) {
        for (m, v) in Market::ALL.into_iter().zip(b.split(',')) {
            if let Ok(v) = v.parse() {
                st.set_budget(m, v);
            }
        }
    }

    let mut renderer = render::Renderer::new()?;
    // Chi chiede meno movimento non vede l'impulso della selezione.
    let reduced = window().match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|m| m.matches());
    renderer.set_motion(!reduced);
    let mini = Minimap::new(el("minimap"), el("minicanvas").dyn_into()?, st.ds.bbox)?;
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            st,
            canvas,
            ctx,
            fx_canvas,
            fx,
            renderer,
            mini,
            dpr: 1.0,
            pointers: Vec::new(),
            drag: None,
            pinch: None,
            hits: Vec::new(),
            panel_key: None,
        })
    });
    RAF.with(|r| *r.borrow_mut() = Some(Closure::new(frame)));
    load_flags();
    with_app(apply_lang);
    resize();
    attach_events();
    apply_hash();
    request_frame();
    el("loading").class_list().add_1("hidden")?;

    // Ridisegna (e rimisura i testi) quando il font dei banner è pronto.
    if let Ok(p) = doc().fonts().ready() {
        let _ = JsFuture::from(p).await;
        with_app(|a| a.renderer.invalidate());
        request_frame();
    }
    map_fonts().await;
    Ok(())
}

/// Aspetta i font della mappa nello stile corrente (il canvas non li chiede da sé), poi
/// ridisegna e rimisura i testi; anche le altezze di barra e piè di pagina cambiano col font.
async fn map_fonts() {
    let Some(sty) = with_app(|a| a.st.style()) else { return };
    let fonts = doc().fonts();
    for f in [sty.name_font, sty.value_font, sty.place_font] {
        let _ = JsFuture::from(fonts.load(f)).await;
    }
    measure_chrome();
    with_app(|a| a.renderer.invalidate());
    request_frame();
}

/// Lo stile sulla pagina: `data-theme` per il CSS e il colore della barra del browser.
fn theme_page(theme: Theme) {
    if let Some(root) = doc().document_element() {
        let _ = match theme {
            Theme::Civ => root.remove_attribute("data-theme"),
            Theme::Antica => root.set_attribute("data-theme", theme.code()),
        };
    }
    if let Ok(Some(m)) = doc().query_selector("meta[name=theme-color]") {
        let _ = m.set_attribute("content", theme.style().chrome);
    }
}

/// Altezze reali di barra e piè di pagina (cambiano con la larghezza e la lingua),
/// per posare ricerca, pannello, legenda e zoom tra le due.
fn measure_chrome() {
    let Some(root) = doc().document_element().and_then(|e| e.dyn_into::<HtmlElement>().ok()) else { return };
    for (id, var) in [("topbar", "--topbar-h"), ("foot", "--foot-h")] {
        let h = el(id).get_bounding_client_rect().height();
        let _ = root.style().set_property(var, &format!("{h:.0}px"));
    }
}

fn resize() {
    measure_chrome();
    with_app(|a| {
        let dpr = window().device_pixel_ratio().clamp(1.0, 3.0);
        let w = a.canvas.client_width().max(1) as f64;
        let h = a.canvas.client_height().max(1) as f64;
        for c in [&a.canvas, &a.fx_canvas] {
            c.set_width((w * dpr).round() as u32);
            c.set_height((h * dpr).round() as u32);
        }
        // Ridimensionare un canvas lo svuota: la mappa va ridisegnata.
        a.renderer.invalidate();
        a.dpr = dpr;
        a.st.resize(w, h);
    });
    request_frame();
}

fn canvas_point(a: &App, x: i32, y: i32) -> (f64, f64) {
    let r = a.canvas.get_bounding_client_rect();
    (x as f64 - r.left(), y as f64 - r.top())
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Aggiorna il pannello dell'esagono selezionato quando cambia qualcosa di rilevante.
fn sync_panel(a: &mut App) {
    let st = &a.st;
    let key = st.selected_cell().filter(|_| st.panel).map(|(l, i)| (l, i, st.color_gen, st.lang));
    if key == a.panel_key {
        return;
    }
    a.panel_key = key;
    let panel = el("panel");
    match key {
        Some((l, i, ..)) => {
            el("panel-body").set_inner_html(&ui::panel_html(st, l, i));
            let _ = panel.class_list().add_1("open");
        }
        None => {
            let _ = panel.class_list().remove_1("open");
            release_focus(&panel);
        }
    }
}

/// Testi fissi della pagina nella lingua corrente.
fn apply_lang(a: &mut App) {
    let (st, t) = (&a.st, a.st.t());
    fmt::set_english(st.lang == Lang::En);
    if let Some(root) = doc().document_element() {
        let _ = root.set_attribute("lang", st.lang.code());
    }
    set_text("t-area", t.area);
    let _ = el("map").set_attribute("aria-label", t.map_label);
    let _ = el("market").set_attribute("aria-label", t.market);
    for (i, m) in Market::ALL.iter().enumerate() {
        if let Ok(Some(b)) = doc().query_selector(&format!("[data-market={}]", m.code())) {
            b.set_text_content(Some(t.markets[i]));
            let _ = b.set_attribute("title", &format!("{} (M)", t.markets[i]));
        }
    }
    let _ = el("lenses").set_attribute("aria-label", t.lenses);
    let _ = el("census").set_attribute("aria-label", t.more_lenses);
    for (i, lens) in Lens::ALL.iter().enumerate() {
        if let Ok(Some(b)) = doc().query_selector(&format!("[data-lens={}]", lens.code())) {
            let _ = b.set_attribute("title", &format!("{} ({})", t.lens_title[i], i + 1));
            if let Ok(Some(s)) = b.query_selector(".ln") {
                s.set_text_content(Some(t.lens[i]));
            }
            if let Ok(Some(s)) = b.query_selector(".long") {
                s.set_text_content(Some(t.lens_long[i]));
            }
        }
    }
    set_label("tipbtn", &format!("{} (T)", t.tip_label));
    let _ = el("budget").set_attribute("aria-label", t.budget);
    let _ = el("tipmenu").set_attribute("aria-label", t.tip_label);
    let _ = el("sem").set_attribute("aria-label", t.sem);
    set_label("semprev", &format!("{} ([)", t.sem_prev));
    set_label("semnext", &format!("{} (])", t.sem_next));
    let _ = el("langs").set_attribute("aria-label", t.lang);
    set_label("cvdbtn", &format!("{} (C)", t.cvd));
    set_label("themebtn", &format!("{} (P)", t.theme));
    set_label("keysbtn", &format!("{} (?)", t.keys));
    set_label("infobtn", &format!("{} (I)", t.info));
    let search = el("search");
    let _ = search.set_attribute("placeholder", t.search_ph);
    let _ = search.set_attribute("aria-label", t.search);
    for id in ["panel-close", "info-close", "keys-close"] {
        set_label(id, t.close);
    }
    set_label("zin", &format!("{} (+)", t.zoom_in));
    set_label("zout", &format!("{} (−)", t.zoom_out));
    set_label("zhome", &format!("{} (0)", t.zoom_home));
    set_label("maponly", t.map_only);
    set_label("legbtn", t.legend);
    set_label("minicanvas", t.minimap);
    set_text("t-disclaimer", t.disclaimer);
    set_text("t-data", t.data);
    let _ = el("info").set_attribute("aria-label", t.info);
    let _ = el("keys").set_attribute("aria-label", t.keys);
    el("info-body").set_inner_html(&ui::info_html(st));
    el("keys-body").set_inner_html(&ui::keys_html(t));

    let badge = el("badge");
    let (first, last) = (st.ds.semesters.first().copied(), st.ds.semesters.last().copied());
    let mut text = match (first, last) {
        (Some(a), Some(b)) => fill(t.omi_range, &[&format_semester(a), &format_semester(b)]),
        _ => t.omi_none.into(),
    };
    if st.ds.omi_published > last.unwrap_or(0) {
        let published = format_semester(st.ds.omi_published);
        text.push_str(&fill(t.omi_new, &[&published]));
        let _ = badge.class_list().add_1("stale");
        let _ = badge.set_attribute("title", &fill(t.omi_new_title, &[&published]));
    }
    badge.set_text_content(Some(&text));
    refresh_controls(a);
    measure_chrome();
}

/// Stato dei comandi: lente, tipologia, semestre, tavolozza, lingua, legenda.
fn refresh_controls(a: &App) {
    let st = &a.st;
    el("legend").set_inner_html(&ui::legend_html(st));
    // Linea del tempo: semestri OMI o anni delle compravendite, secondo la lente; senza storia
    // resta ferma sull'anno dei dati (il cursore all'inizio: il censimento 2011 precede gli altri).
    let (history, label, i) = (st.has_history(), st.time_label(), st.time_index());
    let last = st.time_len().saturating_sub(1);
    set_text("semlabel", &label);
    if let Ok(s) = el("sem").dyn_into::<HtmlInputElement>() {
        // Prima il massimo, poi il valore: il cursore lo limita al massimo che ha.
        s.set_max(&last.to_string());
        s.set_value(&i.to_string());
        s.set_disabled(!history);
        let _ = s.set_attribute("aria-valuetext", &label);
    }
    set_flag(&el("semprev"), "disabled", !history || i == 0);
    set_flag(&el("semnext"), "disabled", !history || i >= last);
    // Tipologia: per le lenti dei dati OMI; compra / affitta anche, ma non per il rendimento,
    // che li usa entrambi.
    let (tip_on, market_on) = (st.lens.uses_tip(), st.lens.uses_market());
    if let Ok(list) = doc().query_selector_all("[data-market]") {
        for k in 0..list.length() {
            if let Some(n) = list.get(k).and_then(|n| n.dyn_into::<Element>().ok()) {
                set_flag(&n, "disabled", !market_on);
            }
        }
    }
    set_flag(&el("tipbtn"), "disabled", !tip_on);
    let _ = el("omi").class_list().toggle_with_force("dim", !tip_on);
    let _ = el("market").class_list().toggle_with_force("dim", tip_on && !market_on);
    set_text("tipname", ui::tip_texts(st, st.tip).0);
    // Budget: solo con la sua lente, sui valori del mercato corrente.
    set_flag(&el("budgetbox"), "hidden", st.lens != Lens::Budget);
    if st.lens == Lens::Budget {
        let m = st.market as usize;
        let steps = budget_steps(st.market);
        let b = st.budget[m];
        // Il cursore va sul valore più vicino: con − e + il budget può stare tra due tacche.
        let i = (0..steps.len()).min_by(|&x, &y| (steps[x] - b).abs().total_cmp(&(steps[y] - b).abs())).unwrap_or(0);
        let text = st.budget_text();
        set_text("budgetlabel", &text);
        if let Ok(s) = el("budget").dyn_into::<HtmlInputElement>() {
            s.set_max(&(steps.len() - 1).to_string());
            s.set_value(&i.to_string());
            let _ = s.set_attribute("aria-valuetext", &text);
        }
        let step = fill(st.t().budget_money[m], &[&fmt::int(BUDGET_STEP[m] as f64)]);
        set_label("budgetminus", &format!("−{step}"));
        set_label("budgetplus", &format!("+{step}"));
        set_flag(&el("budgetminus"), "disabled", b <= steps[0]);
        set_flag(&el("budgetplus"), "disabled", b >= steps[steps.len() - 1]);
    }
    if menu_open() {
        el("tipmenu").set_inner_html(&ui::tip_menu_html(st));
    }
    let pressed = |sel: &str, f: &dyn Fn(&Element) -> bool| {
        if let Ok(list) = doc().query_selector_all(sel) {
            for k in 0..list.length() {
                if let Some(n) = list.get(k).and_then(|n| n.dyn_into::<Element>().ok()) {
                    let on = f(&n);
                    let _ = n.class_list().toggle_with_force("active", on);
                    let _ = n.set_attribute("aria-pressed", if on { "true" } else { "false" });
                }
            }
        }
    };
    pressed("[data-market]", &|n| n.get_attribute("data-market").and_then(|s| Market::from_code(&s)) == Some(st.market));
    pressed("[data-lens]", &|n| n.get_attribute("data-lens").and_then(|s| Lens::from_code(&s)) == Some(st.lens));
    pressed("[data-lang]", &|n| n.get_attribute("data-lang").and_then(|s| Lang::from_code(&s)) == Some(st.lang));
    pressed("#cvdbtn", &|_| st.cvd);
    pressed("#themebtn", &|_| st.theme == Theme::Antica);
}

/// Modifica lo stato, aggiorna i comandi e ridisegna.
fn update(f: impl FnOnce(&mut State)) {
    with_app(|a| {
        f(&mut a.st);
        refresh_controls(a);
    });
    request_frame();
}

fn set_lang(lang: Lang) {
    storage_set(LANG_KEY, lang.code());
    with_app(|a| {
        a.st.set_lang(lang);
        a.renderer.invalidate(); // larghezze dei nomi da rimisurare
        apply_lang(a);
    });
    request_frame();
}

fn toggle_cvd() {
    update(|st| {
        st.set_cvd(!st.cvd);
        storage_set(CVD_KEY, if st.cvd { "1" } else { "0" });
    });
}

fn set_theme(theme: Theme) {
    storage_set(THEME_KEY, theme.code());
    theme_page(theme);
    update(|st| st.set_theme(theme));
    with_app(|a| a.renderer.invalidate()); // font diversi: larghezze dei nomi da rimisurare
    measure_chrome();
    wasm_bindgen_futures::spawn_local(map_fonts());
}

fn toggle_theme() {
    if let Some(t) = with_app(|a| a.st.theme) {
        set_theme(if t == Theme::Civ { Theme::Antica } else { Theme::Civ });
    }
}

/// Compra / affitta: solo con le lenti che lo seguono, tasti compresi.
fn market_update(f: impl FnOnce(&mut State)) {
    update(|st| {
        if st.lens.uses_market() {
            f(st);
        }
    });
}

/// Budget del mercato corrente, salvato per la prossima visita.
fn budget_update(f: impl FnOnce(&mut State)) {
    update(|st| {
        f(st);
        storage_set(BUDGET_KEY, &format!("{},{}", st.budget[0], st.budget[1]));
    });
}

/// Solo la mappa (telefono): barra e linea del tempo escono dallo schermo; lo stesso pulsante le
/// riporta. Lo stato è la classe del body, che il CSS applica solo sugli schermi piccoli.
fn toggle_map_only() {
    let btn = el("maponly");
    let on = btn.get_attribute("aria-pressed").as_deref() != Some("true");
    let _ = btn.set_attribute("aria-pressed", if on { "true" } else { "false" });
    if let Some(body) = doc().body() {
        let _ = body.class_list().toggle_with_force("map-only", on);
    }
    if on {
        close_tip_menu(false);
        for id in ["topbar", "foot"] {
            release_focus(&el(id));
        }
    }
}

/// Tipologia: solo con le lenti dei dati OMI, tasti compresi.
fn tip_update(f: impl FnOnce(&mut State)) {
    update(|st| {
        if st.lens.uses_tip() {
            f(st);
        }
    });
}

/// Linea del tempo: si muove solo se la lente ha una storia, anche da tastiera.
fn time_update(f: impl FnOnce(&mut State)) {
    update(|st| {
        if st.has_history() {
            f(st);
        }
    });
}

fn render_results(hits: &[SearchHit]) {
    let ul = el("results");
    if hits.is_empty() {
        ul.set_inner_html("");
        let _ = ul.class_list().remove_1("open");
        return;
    }
    let html: String = hits
        .iter()
        .enumerate()
        .map(|(i, h)| format!("<li data-i=\"{i}\" role=\"option\"><b>{}</b><small>{}</small></li>", esc(&h.label), esc(&h.sub)))
        .collect();
    ul.set_inner_html(&html);
    let _ = ul.class_list().add_1("open");
}

fn pick_result(i: usize) {
    let hit = with_app(|a| a.hits.get(i).cloned()).flatten();
    if let Some(h) = hit {
        let t = now();
        with_app(|a| {
            a.st.fly_to(h.x, h.y, h.scale, t);
            a.st.selected = Some((h.x, h.y));
            a.st.panel = true;
            a.hits.clear();
        });
        if let Ok(inp) = el("search").dyn_into::<HtmlInputElement>() {
            inp.set_value(&h.label);
            let _ = inp.blur();
        }
        render_results(&[]);
        request_frame();
    }
}

/// Link diretti: `#q=Sacile&mercato=rent&lente=budget&budget=200000&canone=800&sem=0&tip=1&lang=fur&cb=1&stile=antica`
/// (tutti facoltativi; `budget` in € per comprare, `canone` in € al mese per affittare).
fn apply_hash() {
    let hash = window().location().hash().unwrap_or_default();
    let hash = js_sys::decode_uri_component(hash.trim_start_matches('#'))
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_default();
    let mut query = None;
    for kv in hash.split('&') {
        let (k, v) = kv.split_once('=').unwrap_or(("q", kv));
        match k {
            "mercato" => {
                if let Some(m) = Market::from_code(v) {
                    update(|st| st.set_market(m));
                }
            }
            "lente" => {
                if let Some(l) = Lens::from_code(v) {
                    update(|st| st.set_lens(l));
                }
            }
            "sem" => {
                if let Ok(s) = v.parse::<usize>() {
                    update(|st| st.set_sem(s));
                }
            }
            "tip" => {
                if let Ok(t) = v.parse::<usize>() {
                    update(|st| st.set_tip(t));
                }
            }
            "budget" | "canone" => {
                if let Ok(b) = v.parse::<f32>() {
                    update(|st| st.set_budget(if k == "budget" { Market::Sale } else { Market::Rent }, b));
                }
            }
            "lang" => {
                if let Some(l) = Lang::from_code(v) {
                    set_lang(l);
                }
            }
            "cb" => update(|st| st.set_cvd(v == "1")),
            "stile" => {
                if let Some(t) = Theme::from_code(v) {
                    set_theme(t);
                }
            }
            "q" if !v.is_empty() => query = Some(v),
            _ => {}
        }
    }
    // La ricerca per ultima: il nome trovato va mostrato nella lingua del link.
    if let Some(q) = query {
        with_app(|a| a.hits = a.st.search(q, 1));
        pick_result(0);
    }
}

fn fly(f: impl FnOnce(&State) -> (f64, f64, f64)) {
    let t = now();
    with_app(|a| {
        let (x, y, s) = f(&a.st);
        a.st.fly_to(x, y, s, t);
    });
    request_frame();
}

fn zoom_center(factor: f64) {
    let t = now();
    with_app(|a| a.st.zoom_step(factor, t));
    request_frame();
}

// ---------------------------------------------------------------- finestre e menu

fn dialog_open(id: &str) -> bool {
    el(id).class_list().contains("open")
}

fn menu_open() -> bool {
    !el("tipmenu").has_attribute("hidden")
}

/// Apre o chiude una finestra (`info` o `keys`); aperta, prende il fuoco.
fn toggle_dialog(id: &str) {
    if dialog_open(id) {
        close_dialog(id);
        return;
    }
    // Passando da una finestra all'altra resta valido il fuoco di partenza.
    let active = doc().active_element();
    if active.as_ref().and_then(|a| a.closest(".dialog").ok().flatten()).is_none() {
        let opener = active.and_then(|e| e.dyn_into::<HtmlElement>().ok());
        RETURN_FOCUS.with(|r| *r.borrow_mut() = opener);
    }
    for other in ["info", "keys"] {
        let _ = el(other).class_list().remove_1("open");
    }
    let _ = el(id).class_list().add_1("open");
    focus(id);
}

fn close_dialog(id: &str) {
    let d = el(id);
    let _ = d.class_list().remove_1("open");
    release_focus(&d);
    if let Some(e) = RETURN_FOCUS.with(|r| r.borrow_mut().take()) {
        let _ = e.focus();
    }
}

fn open_tip_menu() {
    let menu = el("tipmenu");
    with_app(|a| menu.set_inner_html(&ui::tip_menu_html(&a.st)));
    set_flag(&menu, "hidden", false);
    let _ = el("tipbtn").set_attribute("aria-expanded", "true");
    if let Ok(Some(b)) = menu.query_selector("[aria-checked=true]") {
        if let Ok(b) = b.dyn_into::<HtmlElement>() {
            let _ = b.focus();
        }
    }
}

fn close_tip_menu(refocus: bool) {
    set_flag(&el("tipmenu"), "hidden", true);
    let _ = el("tipbtn").set_attribute("aria-expanded", "false");
    if refocus {
        focus("tipbtn");
    }
}

/// Sposta il fuoco tra le voci del menu delle tipologie, in cerchio.
fn tip_menu_move(d: i32) {
    let Ok(items) = el("tipmenu").query_selector_all("button:not(:disabled)") else { return };
    let n = items.length() as i32;
    if n == 0 {
        return;
    }
    let active: Option<web_sys::Node> = doc().active_element().map(Into::into);
    let cur = (0..n).find(|&k| items.get(k as u32) == active);
    let next = cur.map_or(0, |c| (c + d).rem_euclid(n));
    if let Some(b) = items.get(next as u32).and_then(|x| x.dyn_into::<HtmlElement>().ok()) {
        let _ = b.focus();
    }
}

// ---------------------------------------------------------------- tastiera

/// Esc chiude la cosa aperta più "in alto"; poi il pannello dell'esagono (la selezione resta), poi il mirino.
fn escape() {
    if menu_open() {
        close_tip_menu(true);
    } else if dialog_open("keys") {
        close_dialog("keys");
    } else if dialog_open("info") {
        close_dialog("info");
    } else {
        with_app(|a| {
            if a.st.panel {
                a.st.panel = false;
            } else {
                a.st.crosshair = false;
                a.st.hover = None;
            }
        });
        request_frame();
    }
}

fn on_key(e: KeyboardEvent) {
    let target = e.target().and_then(|t| t.dyn_into::<Element>().ok());
    let tag = target.as_ref().map(|t| t.tag_name()).unwrap_or_default();
    let within = |sel: &str| target.as_ref().and_then(|t| t.closest(sel).ok().flatten()).is_some();
    if matches!(tag.as_str(), "INPUT" | "SELECT" | "TEXTAREA") {
        if e.key() == "Escape" {
            render_results(&[]);
            if let Some(t) = target.and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                let _ = t.blur();
            }
        }
        return;
    }
    // AltGr (per "[" e "]" sulle tastiere italiane) arriva su Windows come Ctrl+Alt: va lasciato passare.
    let chord = (e.ctrl_key() || e.meta_key() || e.alt_key()) && !e.get_modifier_state("AltGraph");
    if chord || within("#tipmenu") {
        return; // il menu delle tipologie ha la sua gestione
    }
    let in_dialog = within(".dialog");
    // Nel pannello e nelle finestre le frecce e lo spazio scorrono il testo.
    let in_text = in_dialog || within("#panel");
    let on_control = matches!(tag.as_str(), "BUTTON" | "A");
    let key = e.key();
    match key.as_str() {
        "Escape" => escape(),
        "?" => toggle_dialog("keys"),
        _ if in_dialog => {}
        "+" | "=" => zoom_center(1.6),
        "-" | "_" => zoom_center(1.0 / 1.6),
        "0" | "h" | "H" | "Home" => fly(|st| st.home_camera()),
        "1" | "2" | "3" | "4" | "5" | "6" => {
            let lens = Lens::ALL[key.parse::<usize>().unwrap_or(1) - 1];
            update(|st| st.set_lens(lens));
        }
        "[" | "," => time_update(|st| st.step_time(-1)),
        "]" | "." => time_update(|st| st.step_time(1)),
        "t" | "T" => tip_update(|st| st.next_tip()),
        "m" | "M" => market_update(|st| st.set_market(if st.market == Market::Sale { Market::Rent } else { Market::Sale })),
        "c" | "C" => toggle_cvd(),
        "p" | "P" => toggle_theme(),
        "l" | "L" => {
            if let Some(l) = with_app(|a| a.st.lang.next()) {
                set_lang(l);
            }
        }
        "i" | "I" => toggle_dialog("info"),
        "/" => {
            e.prevent_default();
            focus("search");
        }
        "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" if !in_text => {
            e.prevent_default();
            let step = if e.shift_key() { 300.0 } else { 100.0 };
            let (dx, dy) = match key.as_str() {
                "ArrowLeft" => (step, 0.0),
                "ArrowRight" => (-step, 0.0),
                "ArrowUp" => (0.0, step),
                _ => (0.0, -step),
            };
            with_app(|a| {
                a.st.crosshair = true;
                a.st.nudge(dx, dy);
            });
            request_frame();
        }
        "Enter" | " " if !on_control && !in_text => {
            e.prevent_default();
            with_app(|a| {
                a.st.crosshair = true;
                a.st.select(a.st.cam.cx, a.st.cam.cy);
            });
            request_frame();
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- eventi

fn attach_events() {
    let win: EventTarget = window().into();
    on::<Event>(&win, "resize", |_| resize());
    on::<KeyboardEvent>(&win, "keydown", on_key);

    let canvas: EventTarget = el("map").into();

    on::<PointerEvent>(&canvas, "pointerdown", |e| {
        with_app(|a| {
            let p = canvas_point(a, e.client_x(), e.client_y());
            let _ = a.canvas.set_pointer_capture(e.pointer_id());
            a.pointers.retain(|q| q.0 != e.pointer_id());
            a.pointers.push((e.pointer_id(), p));
            if a.pointers.len() == 1 {
                a.drag = Some(Drag { start: p, last: p, moved: false });
            } else if a.pointers.len() == 2 {
                a.pinch = Some(dist(a.pointers[0].1, a.pointers[1].1));
                if let Some(d) = a.drag.as_mut() {
                    d.moved = true;
                }
            }
        });
    });

    on::<PointerEvent>(&canvas, "pointermove", |e| {
        let redraw = with_app(|a| {
            let p = canvas_point(a, e.client_x(), e.client_y());
            if let Some(q) = a.pointers.iter_mut().find(|q| q.0 == e.pointer_id()) {
                q.1 = p;
            }
            if a.pointers.len() >= 2 {
                let (p0, p1) = (a.pointers[0].1, a.pointers[1].1);
                let d = dist(p0, p1);
                if let Some(old) = a.pinch.filter(|&o| o > 0.0) {
                    a.st.zoom_at((p0.0 + p1.0) / 2.0, (p0.1 + p1.1) / 2.0, d / old);
                }
                a.pinch = Some(d);
                return true;
            }
            if let Some(d) = a.drag.as_mut() {
                let (dx, dy) = (p.0 - d.last.0, p.1 - d.last.1);
                d.last = p;
                d.moved |= dist(p, d.start) > 4.0;
                if d.moved {
                    a.st.pan(dx, dy);
                    let _ = a.canvas.class_list().add_1("grabbing");
                    return true;
                }
                return false;
            }
            if e.pointer_type() == "mouse" {
                let h = a.st.hit(p.0, p.1);
                if h != a.st.hover || a.st.crosshair {
                    a.st.crosshair = false;
                    a.st.hover = h;
                    return true;
                }
            }
            false
        })
        .unwrap_or(false);
        if redraw {
            request_frame();
        }
    });

    let up = |e: PointerEvent| {
        let click = with_app(|a| {
            let p = canvas_point(a, e.client_x(), e.client_y());
            let was_single = a.pointers.len() == 1;
            a.pointers.retain(|q| q.0 != e.pointer_id());
            if a.pointers.len() < 2 {
                a.pinch = None;
            }
            let _ = a.canvas.class_list().remove_1("grabbing");
            let click = match a.drag.take() {
                Some(d) if !d.moved && was_single && e.type_() == "pointerup" => Some(p),
                _ => None,
            };
            if let Some(&(_, q)) = a.pointers.first() {
                a.drag = Some(Drag { start: q, last: q, moved: true });
            }
            click.map(|p| a.st.cam.to_world(p.0, p.1))
        })
        .flatten();
        if let Some((x, y)) = click {
            with_app(|a| {
                a.st.crosshair = false;
                a.st.select(x, y);
            });
            request_frame();
        }
    };
    on::<PointerEvent>(&canvas, "pointerup", up);
    on::<PointerEvent>(&canvas, "pointercancel", up);
    on::<PointerEvent>(&canvas, "pointerleave", |e| {
        if e.pointer_type() == "mouse" {
            with_app(|a| a.st.hover = None);
            request_frame();
        }
    });

    // Minimappa: un tocco fa volare la vista lì, trascinando la si sposta (vedi `Minimap::press`).
    let mini: EventTarget = el("minimap").into();
    on::<PointerEvent>(&mini, "pointerdown", |e| {
        let t = now();
        let pressed = with_app(|a| a.mini.press(&mut a.st, e.pointer_id(), e.client_x() as f64, e.client_y() as f64, t));
        if pressed == Some(true) {
            e.prevent_default();
            request_frame();
        }
    });
    on::<PointerEvent>(&mini, "pointermove", |e| {
        if with_app(|a| a.mini.drag(&mut a.st, e.pointer_id(), e.client_x() as f64, e.client_y() as f64)) == Some(true) {
            request_frame();
        }
    });
    for ev in ["pointerup", "pointercancel"] {
        on::<PointerEvent>(&mini, ev, |e| {
            with_app(|a| a.mini.release(e.pointer_id()));
        });
    }

    on::<WheelEvent>(&canvas, "wheel", |e| {
        e.prevent_default();
        with_app(|a| {
            let p = canvas_point(a, e.client_x(), e.client_y());
            let k = match e.delta_mode() {
                1 => 0.05,
                2 => 0.5,
                _ => 0.0016,
            };
            a.st.zoom_at(p.0, p.1, (-e.delta_y() * k).exp());
        });
        request_frame();
    });

    on::<MouseEvent>(&canvas, "dblclick", |e| {
        e.prevent_default();
        let p = with_app(|a| canvas_point(a, e.client_x(), e.client_y()));
        if let Some(p) = p {
            fly(|st| {
                let (x, y) = st.cam.to_world(p.0, p.1);
                (x, y, st.cam.scale * 2.2)
            });
        }
    });

    // Sezioni, lenti e lingue.
    for sel in ["[data-market]", "[data-lens]", "[data-lang]"] {
        let Ok(list) = doc().query_selector_all(sel) else { continue };
        for k in 0..list.length() {
            let Some(n) = list.get(k) else { continue };
            on::<MouseEvent>(&n.into(), "click", |e| {
                let Some(b) = e.current_target().and_then(|t| t.dyn_into::<Element>().ok()) else { return };
                if let Some(m) = b.get_attribute("data-market").and_then(|s| Market::from_code(&s)) {
                    market_update(|st| st.set_market(m));
                }
                if let Some(l) = b.get_attribute("data-lens").and_then(|s| Lens::from_code(&s)) {
                    update(|st| st.set_lens(l));
                }
                if let Some(l) = b.get_attribute("data-lang").and_then(|s| Lang::from_code(&s)) {
                    set_lang(l);
                }
            });
        }
    }

    // Tipologia: pulsante con menu.
    on_click("tipbtn", |_| {
        if menu_open() {
            close_tip_menu(false);
        } else {
            open_tip_menu();
        }
    });
    on_click("tipmenu", |e| {
        let tip = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest("[data-tip]").ok().flatten())
            .and_then(|b| b.get_attribute("data-tip"))
            .and_then(|s| s.parse::<usize>().ok());
        if let Some(t) = tip {
            tip_update(|st| st.set_tip(t));
            close_tip_menu(true);
        }
    });
    on::<KeyboardEvent>(&el("tipmenu").into(), "keydown", |e| match e.key().as_str() {
        "ArrowDown" | "ArrowRight" => {
            e.prevent_default();
            tip_menu_move(1);
        }
        "ArrowUp" | "ArrowLeft" => {
            e.prevent_default();
            tip_menu_move(-1);
        }
        "Escape" => close_tip_menu(true),
        "Tab" => close_tip_menu(false),
        _ => {}
    });
    on::<PointerEvent>(&doc().into(), "pointerdown", |e| {
        let inside = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest(".tipbox").ok().flatten())
            .is_some();
        if !inside && menu_open() {
            close_tip_menu(false);
        }
    });

    // Linea del tempo: cursore e pulsanti per passi precisi.
    on::<Event>(&el("sem").into(), "input", |e| {
        let v = e
            .target()
            .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            .and_then(|s| s.value().parse::<usize>().ok());
        if let Some(s) = v {
            time_update(|st| st.set_time(s));
        }
    });
    on_click("semprev", |_| time_update(|st| st.step_time(-1)));
    on_click("semnext", |_| time_update(|st| st.step_time(1)));

    // Budget: il cursore scorre su valori arrotondati, sempre più radi.
    on::<Event>(&el("budget").into(), "input", |e| {
        let i = e
            .target()
            .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            .and_then(|s| s.value().parse::<usize>().ok());
        if let Some(i) = i {
            budget_update(|st| {
                if let Some(&v) = budget_steps(st.market).get(i) {
                    st.set_budget(st.market, v);
                }
            });
        }
    });
    on_click("budgetminus", |_| budget_update(|st| st.step_budget(-1.0)));
    on_click("budgetplus", |_| budget_update(|st| st.step_budget(1.0)));

    // Ricerca.
    on::<Event>(&el("search").into(), "input", |e| {
        let q = e.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()).map(|i| i.value()).unwrap_or_default();
        let hits = with_app(|a| {
            a.hits = a.st.search(&q, 8);
            a.hits.clone()
        })
        .unwrap_or_default();
        render_results(&hits);
    });
    on::<KeyboardEvent>(&el("search").into(), "keydown", |e| {
        if e.key() == "Enter" {
            e.prevent_default();
            pick_result(0);
        }
    });
    on::<MouseEvent>(&el("results").into(), "mousedown", |e| {
        e.prevent_default();
        let i = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest("li").ok().flatten())
            .and_then(|li| li.get_attribute("data-i"))
            .and_then(|s| s.parse::<usize>().ok());
        if let Some(i) = i {
            pick_result(i);
        }
    });
    on::<Event>(&el("search").into(), "blur", |_| render_results(&[]));

    // Zoom, pannello, finestre, tavolozza.
    on_click("zin", |_| zoom_center(1.8));
    on_click("zout", |_| zoom_center(1.0 / 1.8));
    on_click("zhome", |_| fly(|st| st.home_camera()));
    on_click("maponly", |_| toggle_map_only());
    on_click("panel-close", |_| {
        with_app(|a| a.st.panel = false);
        request_frame();
    });
    on_click("cvdbtn", |_| toggle_cvd());
    on_click("themebtn", |_| toggle_theme());
    on_click("infobtn", |_| toggle_dialog("info"));
    on_click("keysbtn", |_| toggle_dialog("keys"));
    on_click("info-close", |_| close_dialog("info"));
    on_click("keys-close", |_| close_dialog("keys"));

    // Legenda: la scelta salvata, altrimenti chiusa sugli schermi stretti (coprirebbe la mappa).
    // Lo stato sta in aria-expanded del pulsante, che il CSS usa per mostrarla o nasconderla.
    let set_legend = |open: bool| {
        let _ = el("legbtn").set_attribute("aria-expanded", if open { "true" } else { "false" });
    };
    let narrow = window().inner_width().ok().and_then(|w| w.as_f64()).is_some_and(|w| w <= 760.0);
    set_legend(storage_get(LEGEND_KEY).map_or(!narrow, |s| s == "1"));
    on_click("legbtn", move |_| {
        let open = el("legbtn").get_attribute("aria-expanded").as_deref() != Some("true");
        set_legend(open);
        storage_set(LEGEND_KEY, if open { "1" } else { "0" });
    });
}
