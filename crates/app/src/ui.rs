//! HTML dei pannelli (esagono, legenda, fonti, tipologie, scorciatoie). Solo stringhe:
//! il collegamento al DOM è in `web.rs`.

use cumbinin_core::hex::hex_area;
use cumbinin_core::model::*;

use crate::fmt::{self, esc};
use crate::i18n::{fill, T};
use crate::state::{unchanged_since, Lens, State, RECENT_MAX, SALES_MAX, STALE_SEMESTERS};

/// Nome breve, nome completo e spiegazione della tipologia `i` del dataset.
pub fn tip_texts<'a>(st: &'a State, i: usize) -> (&'a str, &'a str, &'a str) {
    let Some(tip) = st.ds.tipologie.get(i) else { return ("—", "—", "") };
    match st.t().tip(tip.code) {
        Some(t) => (t.short, t.name, t.help),
        None => (&tip.name, &tip.name, ""),
    }
}

pub fn panel_html(st: &State, level: usize, i: u32) -> String {
    let (ds, t) = (&st.ds, st.t());
    let c = st.cell(level, i);
    let comune = &ds.comuni[c.comune as usize];
    let civ = st.comune_color[c.comune as usize].css();
    let place = c.place.map(|p| &ds.places[p as usize]);
    let comune_name = st.comune_name(c.comune as usize);
    // Titolo nella lingua corrente; se è il nome friulano, accanto quello ufficiale.
    let (title, official) = match c.place {
        Some(p) => (st.place_name(p as usize), ds.places[p as usize].name.as_str()),
        None => (comune_name, comune.name.as_str()),
    };
    let official = if title == official { String::new() } else { format!(" <small lang=\"it\">{}</small>", esc(official)) };
    let size = ds.levels[level].size;
    let area_km2 = hex_area(size) * c.land as f64 / 1e6;
    let sem = st.sem_label();
    let tip_name = tip_texts(st, st.tip).1;

    let g = c.ground;
    let terrain = match g.relief() {
        Relief::Water => format!("{} {}%", t.relief[Relief::Water as usize], g.water),
        r => format!("{} · {} {}", t.relief[r as usize], fmt::int(g.elev as f64), t.asl),
    };
    let mut h = String::new();
    h.push_str(&format!(
        "<div class=\"phead\" style=\"--civ:{civ}\"><div class=\"kicker\">{}</div><h2>{}{}</h2><div class=\"sub\">{} · {} · {}</div></div>",
        if place.is_some_and(|p| p.name != comune.name) { fill(t.comune_of, &[&esc(comune_name)]) } else { t.comune.into() },
        esc(title),
        official,
        fill(t.hex_sub, &[&fmt::int(size), &fmt::dec1(area_km2.max(0.01)).replace(",0", "").replace(".0", "")]),
        if c.inhabited() { t.inhabited } else { t.uninhabited },
        terrain
    ));

    // ---- prezzo (compravendita) o canone (affitto), con l'altro mercato e il rendimento sotto
    let rent_section = st.market == Market::Rent;
    let (unit, range, no_quote) = if rent_section { (t.per_month, t.rent_range, t.no_rent_quote) } else { ("€/m²", t.price_range, t.no_quote) };
    let series = st.price_series(level, i);
    h.push_str("<section class=\"yield\">");
    match st.cell_value(c) {
        Some(pv) => {
            h.push_str(&format!(
                "<div class=\"big\" style=\"--v:{}\"><span class=\"gem\"></span>{}<small> {unit}</small></div><div class=\"range\">{} · {} · {} · {}</div>",
                st.price_color(pv.mid).css(),
                st.fmt_value(pv.mid),
                fill(range, &[&st.fmt_value(pv.min), &st.fmt_value(pv.max)]),
                esc(tip_name),
                fill(t.stato, &[t.stati.get(pv.stato as usize).copied().unwrap_or(t.stati[0])]),
                sem
            ));
            // Molte quotazioni OMI restano identiche per anni: lo si dice subito sotto il valore.
            if let Some(s0) = unchanged_since(&series, st.sem).filter(|s0| st.sem - s0 >= STALE_SEMESTERS) {
                let year = (ds.semesters[s0] / 10).to_string();
                // Se prima non c'è nessun dato, la revisione può essere più vecchia dei nostri dati.
                let year = if series[..s0].iter().all(Option::is_none) { fill(t.or_earlier, &[&year]) } else { year };
                h.push_str(&format!("<div class=\"stale\" role=\"note\">{}</div>", fill(t.stale, &[&year])));
            }
            let other = c.value(ds, if rent_section { Market::Sale } else { Market::Rent }, st.tip, st.sem);
            if let Some(o) = other {
                let (sale, rent) = if rent_section { (o.mid, pv.mid) } else { (pv.mid, o.mid) };
                let yield_ = fmt::pct((rent * 12.0 / sale) as f64);
                let line = if rent_section { fill(t.buy_line, &[&fmt::int(sale as f64), &yield_]) } else { fill(t.rent, &[&fmt::dec1(rent as f64), &yield_]) };
                h.push_str(&format!("<div class=\"rent\">{line}</div>"));
            }
            if pv.coverage < 0.98 {
                h.push_str(&format!("<div class=\"note\">{}</div>", fill(t.coverage, &[&fmt::pct(pv.coverage as f64)])));
            }
        }
        None => {
            let last = c.zones.iter().filter_map(|(z, _)| ds.last_quoted_semester(*z, st.market, st.tip)).max();
            h.push_str(&format!(
                "<div class=\"big none\">—</div><div class=\"range\">{}{}</div>",
                fill(no_quote, &[&esc(tip_name), &sem]),
                last.map(|s| fill(t.last_data, &[&format_semester(ds.semesters[s])])).unwrap_or_default()
            ));
        }
    }
    h.push_str("</section>");

    // ---- zone OMI
    if !c.zones.is_empty() {
        h.push_str(&format!("<section><h3>{}</h3>", t.omi_zones));
        for &(z, w) in &c.zones {
            let zone = &ds.zones[z as usize];
            h.push_str(&format!(
                "<div class=\"zone\"><span class=\"code\">{}</span><div class=\"zd\"><b>{}</b> {}</div><span class=\"w\">{}</span></div>",
                esc(&zone.code),
                t.fascia(&zone.fascia),
                esc(&titlecase(&zone.descr)),
                fmt::pct(w as f64)
            ));
        }
        h.push_str("</section>");
    }

    // ---- storico
    if !ds.semesters.is_empty() {
        let (title, label, min_pad) = if rent_section { (t.trend_rent, t.trend_rent, 0.5) } else { (t.trend, t.chart_label, 20.0) };
        let periods: Vec<String> = ds.semesters.iter().map(|s| format_semester(*s)).collect();
        h.push_str(&format!(
            "<section><h3>{} <span class=\"muted\">{}</span></h3>{}</section>",
            title,
            esc(tip_name),
            fmt::price_chart(t, label, &periods, &series, st.sem, &civ, min_pad)
        ));
    }

    // ---- compravendite del comune (NTN): l'anno scelto e la serie annuale
    if !ds.ntn_years.is_empty() {
        h.push_str(&format!("<section><h3>{} <span class=\"muted\">{}</span></h3>", t.sales_title, esc(comune_name)));
        if comune.ntn.iter().all(Option::is_none) {
            h.push_str(&format!("<p class=\"muted\">{}</p>", t.sales_none));
        } else {
            let kv = |k: &str, v: String| format!("<div><span>{k}</span><b>{v}</b></div>");
            let ntn = comune.ntn.get(st.year).copied().flatten();
            h.push_str("<div class=\"kv\">");
            h.push_str(&kv(&fill(t.sales_kv[0], &[&st.year_label()]), ntn.map_or("—".into(), |v| fmt::int(v as f64))));
            if let Some(r) = st.sales_rate(c.comune as usize) {
                h.push_str(&kv(t.sales_kv[1], fmt::pct1(r as f64)));
            }
            let years: Vec<String> = ds.ntn_years.iter().map(u16::to_string).collect();
            let series: Vec<_> = comune.ntn.iter().map(|v| v.map(|v| (v, v, v))).collect();
            h.push_str(&format!(
                "</div>{}<div class=\"note\">{}</div>",
                fmt::price_chart(t, t.sales_chart, &years, &series, st.year, &civ, 1.0),
                t.sales_note
            ));
        }
        h.push_str("</section>");
    }

    // ---- edifici
    match &c.stats {
        Some(s) if s.age_total() >= INHABITED_MIN_BUILDINGS || s.edi21 >= INHABITED_MIN_BUILDINGS => {
            let colors: [String; 9] = st.pal().age.map(|c| c.css());
            let med = s.median_age_class();
            h.push_str(&format!(
                "<section><h3>{} <span class=\"muted\">{}</span></h3>{}{}</section>",
                t.age_title,
                t.census11,
                fmt::age_bars(t, &s.age, &colors, med),
                med.map(|m| format!("<div class=\"note\">{}: <b>{}</b></div>", t.median_age, t.age_long[m])).unwrap_or_default()
            ));
            let cons_t: f32 = s.cons.iter().sum();
            h.push_str(&format!("<section><h3>{}</h3><div class=\"kv\">", t.stock));
            let kv = |k: &str, v: String| format!("<div><span>{k}</span><b>{v}</b></div>");
            h.push_str(&kv(t.kv[0], fmt::int(s.edi21 as f64)));
            h.push_str(&kv(t.kv[1], fmt::int(s.abi21 as f64)));
            h.push_str(&kv(t.kv[2], fmt::int(s.pop21 as f64)));
            if let Some(r) = s.share_recent() {
                h.push_str(&kv(t.kv[3], fmt::pct(r as f64)));
            }
            if let Some(r) = s.share_pre1971() {
                h.push_str(&kv(t.kv[4], fmt::pct(r as f64)));
            }
            if cons_t > 0.0 {
                h.push_str(&kv(t.kv[5], fmt::pct(((s.cons[0] + s.cons[1]) / cons_t) as f64)));
            }
            if let Some(g) = s.growth_index(ds.growth_ref) {
                let d = (g - 1.0) as f64;
                h.push_str(&kv(t.kv[6], format!("{}{}", if d >= 0.0 { "+" } else { "" }, fmt::pct(d))));
            }
            h.push_str(&format!("</div><div class=\"note\">{}</div></section>", t.growth_note));
        }
        _ => h.push_str(&format!("<section><p class=\"muted\">{}</p></section>", t.no_buildings)),
    }

    h.push_str(&format!("<footer class=\"psrc\">{}</footer>", t.panel_sources));
    h
}

pub fn legend_html(st: &State) -> String {
    let (pal, t) = (st.pal(), st.t());
    let mut h = String::new();
    match st.lens {
        Lens::Price => {
            let (lo, hi) = st.price_scale();
            let (_, name, help) = tip_texts(st, st.tip);
            let stops: Vec<String> = pal.price.iter().map(|c| c.css()).collect();
            h.push_str(&format!(
                "<div class=\"lt\">{}</div><div class=\"ls\">{} · {}<br><span class=\"help\">{}</span></div><div class=\"grad\" style=\"background:linear-gradient(90deg,{})\"></div><div class=\"ticks\">",
                if st.market == Market::Rent { t.leg_rent } else { t.leg_price },
                esc(name),
                st.sem_label(),
                esc(help),
                stops.join(",")
            ));
            for k in 0..5 {
                let v = (lo + (hi - lo) * k as f32 / 4.0).exp();
                let step = if st.market == Market::Rent { 0.5 } else { 50.0 };
                h.push_str(&format!("<span>{}</span>", st.fmt_value((v / step).round() * step)));
            }
            h.push_str("</div>");
        }
        Lens::Age => {
            h.push_str(&format!("<div class=\"lt\">{}</div><div class=\"ls\">{}</div><div class=\"cats\">", t.leg_age, t.leg_age_sub));
            for (i, c) in pal.age.iter().enumerate() {
                h.push_str(&format!("<span><i style=\"background:{}\"></i>{}</span>", c.css(), AGE_SHORT[i]));
            }
            h.push_str("</div>");
        }
        Lens::Recent => {
            let stops: Vec<String> = pal.recent.iter().map(|c| c.css()).collect();
            h.push_str(&format!(
                "<div class=\"lt\">{}</div><div class=\"ls\">{}</div><div class=\"grad\" style=\"background:linear-gradient(90deg,{})\"></div><div class=\"ticks\"><span>0%</span><span>{}</span><span>{}+</span></div>",
                t.leg_recent,
                t.leg_recent_sub,
                stops.join(","),
                fmt::pct((RECENT_MAX / 2.0) as f64),
                fmt::pct(RECENT_MAX as f64)
            ));
        }
        Lens::Sales => {
            let stops: Vec<String> = pal.sales.iter().map(|c| c.css()).collect();
            h.push_str(&format!(
                "<div class=\"lt\">{}</div><div class=\"ls\">{}<br><span class=\"help\">{}</span></div><div class=\"grad\" style=\"background:linear-gradient(90deg,{})\"></div><div class=\"ticks\">",
                t.leg_sales,
                fill(t.leg_sales_sub, &[&st.year_label()]),
                t.leg_sales_help,
                stops.join(",")
            ));
            for k in 0..5 {
                let v = fmt::pct((SALES_MAX * k as f32 / 4.0) as f64);
                h.push_str(&format!("<span>{v}{}</span>", if k == 4 { "+" } else { "" }));
            }
            h.push_str("</div>");
        }
    }
    // Sotto la nebbia (nessun edificio residenziale) si vede il terreno.
    h.push_str("<div class=\"lx\">");
    for r in [Relief::Plain, Relief::Hills, Relief::Mountains, Relief::Water] {
        h.push_str(&format!("<span><i style=\"background:{}\"></i>{}</span>", pal.terrain[r as usize].lighten(0.12).css(), t.relief[r as usize]));
    }
    h.push_str(&format!(
        "<span><i style=\"background:{}\"></i>{}</span><span class=\"note\">{}</span></div>",
        pal.nodata.css(),
        t.leg_nodata,
        t.leg_note
    ));
    h
}

pub fn info_html(st: &State) -> String {
    let (ds, t) = (&st.ds, st.t());
    let mut h = format!("<h2>{}</h2>", t.info);
    h.push_str(&format!("<p class=\"muted\">{}</p><ul class=\"src\">", fill(t.built_on, &[&esc(&ds.built_at)])));
    for s in &ds.sources {
        h.push_str(&format!(
            "<li><b>{}</b><br><span class=\"muted\">{} · {} {} · {}</span>{}</li>",
            esc(&s.name),
            esc(&s.attribution),
            t.license,
            esc(&s.license),
            esc(&s.version),
            if s.url.is_empty() { String::new() } else { format!("<br><a href=\"{0}\" target=\"_blank\" rel=\"noopener\">{0}</a>", esc(&s.url)) }
        ));
    }
    h.push_str(&format!(
        "<li><b>{}</b><br><span class=\"muted\">{}</span><br><span class=\"muted\">{}</span></li>",
        t.flags_src, t.flags_basis, t.flags_art
    ));
    h.push_str("</ul>");
    h
}

/// Elenco delle tipologie: nome e spiegazione, la scelta corrente segnata.
pub fn tip_menu_html(st: &State) -> String {
    (0..st.ds.tipologie.len())
        .map(|i| {
            let (_, name, help) = tip_texts(st, i);
            format!(
                "<button type=\"button\" role=\"menuitemradio\" aria-checked=\"{}\" data-tip=\"{i}\"><b>{}</b><small>{}</small></button>",
                i == st.tip,
                esc(name),
                esc(help)
            )
        })
        .collect()
}

pub fn keys_html(t: &T) -> String {
    let mut h = format!("<h2>{}</h2><dl class=\"keys\">", t.keys);
    for (k, what) in t.key_list {
        let keys: Vec<String> = k.split(" · ").map(|k| format!("<kbd>{}</kbd>", esc(k))).collect();
        h.push_str(&format!("<dt>{}</dt><dd>{}</dd>", keys.join(" "), esc(what)));
    }
    h.push_str("</dl>");
    h
}
