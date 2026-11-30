//! Numeri (all'italiana, o all'inglese in inglese) e piccoli grafici SVG per il pannello.

use std::cell::Cell;

use cumbinin_core::model::AGE_SHORT;

use crate::i18n::T;

thread_local! {
    /// Separatori inglesi (1,310 e 2.9) invece di quelli italiani (1.310 e 2,9).
    static ENGLISH: Cell<bool> = const { Cell::new(false) };
}

pub fn set_english(en: bool) {
    ENGLISH.with(|e| e.set(en));
}

fn separators() -> (char, char) {
    if ENGLISH.with(|e| e.get()) {
        (',', '.')
    } else {
        ('.', ',')
    }
}

/// 1310.4 → "1.310"
pub fn int(v: f64) -> String {
    let n = v.round() as i64;
    let s = n.abs().to_string();
    let thousands = separators().0;
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(thousands);
        }
        out.push(c);
    }
    if n < 0 {
        format!("−{out}")
    } else {
        out
    }
}

/// 2.85 → "2,9"
pub fn dec1(v: f64) -> String {
    format!("{:.1}", v).replace('.', &separators().1.to_string())
}

pub fn pct(v: f64) -> String {
    format!("{}%", int(v * 100.0))
}

/// 0.0285 → "2,9%"
pub fn pct1(v: f64) -> String {
    format!("{}%", dec1(v * 100.0))
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Grafico storico: banda min–max e linea del valore medio, marcatore sul periodo scelto.
/// `label` descrive il grafico ai lettori di schermo; `periods` sono le etichette dell'asse x
/// (semestri o anni); `min_pad` è il margine minimo sopra e sotto i valori.
pub fn price_chart(t: &T, label: &str, periods: &[String], series: &[Option<(f32, f32, f32)>], selected: usize, color: &str, min_pad: f64) -> String {
    let (w, h) = (300.0, 132.0);
    let (ml, mr, mt, mb) = (40.0, 8.0, 10.0, 22.0);
    let vals: Vec<f32> = series.iter().flatten().flat_map(|(a, _, c)| [*a, *c]).collect();
    if vals.is_empty() || periods.is_empty() {
        return format!("<p class=\"muted\">{}</p>", t.chart_empty);
    }
    let lo = vals.iter().cloned().fold(f32::INFINITY, f32::min) as f64;
    let hi = vals.iter().cloned().fold(f32::NEG_INFINITY, f32::max) as f64;
    let pad = ((hi - lo) * 0.12).max(min_pad);
    let step = nice_step((hi - lo + 2.0 * pad) / 3.0);
    // Valori mai negativi: l'asse non scende sotto lo zero.
    let (lo, hi) = ((((lo - pad) / step).floor() * step).max(0.0), ((hi + pad) / step).ceil() * step);
    let n = periods.len();
    let x = |i: usize| ml + if n > 1 { i as f64 / (n - 1) as f64 * (w - ml - mr) } else { (w - ml - mr) / 2.0 };
    let y = |v: f64| mt + (1.0 - (v - lo) / (hi - lo)) * (h - mt - mb);

    let mut svg = format!("<svg class=\"chart\" viewBox=\"0 0 {w} {h}\" role=\"img\" aria-label=\"{label}\">");
    // griglia orizzontale su valori "tondi"
    let ticks = ((hi - lo) / step).round() as usize;
    for k in 0..=ticks {
        let v = lo + step * k as f64;
        let yy = y(v);
        svg.push_str(&format!(
            "<line x1=\"{ml}\" x2=\"{}\" y1=\"{yy:.1}\" y2=\"{yy:.1}\" class=\"grid\"/><text x=\"{}\" y=\"{:.1}\" class=\"tick\" text-anchor=\"end\">{}</text>",
            w - mr,
            ml - 5.0,
            yy + 3.5,
            int(v)
        ));
    }
    // segmenti continui (la serie può avere buchi)
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (i, s) in series.iter().enumerate() {
        if s.is_some() {
            match runs.last_mut() {
                Some(r) if *r.last().unwrap() + 1 == i => r.push(i),
                _ => runs.push(vec![i]),
            }
        }
    }
    for r in &runs {
        let mut band = String::new();
        for &i in r {
            let (a, _, _) = series[i].unwrap();
            band.push_str(&format!("{:.1},{:.1} ", x(i), y(a as f64)));
        }
        for &i in r.iter().rev() {
            let (_, _, c) = series[i].unwrap();
            band.push_str(&format!("{:.1},{:.1} ", x(i), y(c as f64)));
        }
        svg.push_str(&format!("<polygon points=\"{band}\" fill=\"{color}\" fill-opacity=\"0.18\"/>"));
        let line: String = r
            .iter()
            .map(|&i| format!("{:.1},{:.1} ", x(i), y(series[i].unwrap().1 as f64)))
            .collect();
        svg.push_str(&format!(
            "<polyline points=\"{line}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" stroke-linejoin=\"round\"/>"
        ));
        if r.len() == 1 {
            let i = r[0];
            svg.push_str(&format!("<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"3\" fill=\"{color}\"/>", x(i), y(series[i].unwrap().1 as f64)));
        }
    }
    // marcatore del semestre selezionato
    if selected < n {
        let xs = x(selected);
        svg.push_str(&format!("<line x1=\"{xs:.1}\" x2=\"{xs:.1}\" y1=\"{mt}\" y2=\"{}\" class=\"marker\"/>", h - mb));
        if let Some((_, m, _)) = series[selected] {
            svg.push_str(&format!(
                "<circle cx=\"{xs:.1}\" cy=\"{:.1}\" r=\"4\" class=\"dot\" stroke=\"{color}\"/>",
                y(m as f64)
            ));
        }
    }
    // etichette asse x: primo, ultimo e qualche anno intermedio
    let step = ((n as f64) / 4.0).ceil().max(1.0) as usize;
    // L'ultimo sempre, una volta sola (con 10 anni cade già sul passo).
    for i in (0..n).step_by(step).chain(Some(n - 1).filter(|l| l % step != 0)) {
        if i + step / 2 >= n && i != n - 1 {
            continue;
        }
        let anchor = if i == 0 { "start" } else if i == n - 1 { "end" } else { "middle" };
        svg.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{}\" class=\"tick\" text-anchor=\"{anchor}\">{}</text>",
            x(i) + if i == 0 { -4.0 } else if i == n - 1 { 4.0 } else { 0.0 },
            h - 6.0,
            periods[i]
        ));
    }
    svg.push_str("</svg>");
    svg
}

/// Passo "tondo" (25, 50, 100, 200, 250, 500…) vicino a `raw`.
fn nice_step(raw: f64) -> f64 {
    let raw = raw.max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let r = raw / mag;
    let m = if r <= 1.0 {
        1.0
    } else if r <= 2.0 {
        2.0
    } else if r <= 2.5 {
        2.5
    } else if r <= 5.0 {
        5.0
    } else {
        10.0
    };
    m * mag
}

/// Barre orizzontali dell'epoca di costruzione.
pub fn age_bars(t: &T, age: &[f32; 9], colors: &[String; 9], median: Option<usize>) -> String {
    let tot: f32 = age.iter().sum();
    if tot <= 0.0 {
        return format!("<p class=\"muted\">{}</p>", t.no_buildings_2011);
    }
    let max = age.iter().cloned().fold(0.0f32, f32::max);
    let mut out = String::from("<div class=\"bars\">");
    for i in 0..9 {
        let share = age[i] / tot;
        let wpct = if max > 0.0 { age[i] / max * 100.0 } else { 0.0 };
        out.push_str(&format!(
            "<div class=\"bar{}\"><span class=\"lab\">{}</span><span class=\"track\"><span class=\"fill\" style=\"width:{:.1}%;background:{}\"></span></span><span class=\"val\">{}</span></div>",
            if Some(i) == median { " median" } else { "" },
            AGE_SHORT[i],
            wpct,
            colors[i],
            pct(share as f64)
        ));
    }
    out.push_str("</div>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn italian_and_english_numbers() {
        assert_eq!(int(1310.4), "1.310");
        assert_eq!(int(950.0), "950");
        assert_eq!(int(1234567.0), "1.234.567");
        assert_eq!(dec1(2.85), "2,9");
        assert_eq!(pct(0.256), "26%");
        set_english(true);
        assert_eq!((int(1310.4), dec1(2.85)), ("1,310".to_string(), "2.9".to_string()));
        set_english(false);
    }

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(33.0), 50.0);
        assert_eq!(nice_step(117.0), 200.0);
        assert_eq!(nice_step(240.0), 250.0);
    }

    #[test]
    fn chart_handles_gaps() {
        let s = vec![Some((800.0, 900.0, 1000.0)), None, Some((820.0, 910.0, 1000.0))];
        let periods = ["2017/1", "2017/2", "2018/1"].map(String::from);
        let svg = price_chart(&crate::i18n::IT, "", &periods, &s, 2, "#fff", 20.0);
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<polyline").count(), 2);
        let years: Vec<String> = (2016..=2025).map(|y| y.to_string()).collect();
        let svg = price_chart(&crate::i18n::IT, "", &years, &vec![Some((5.0, 5.0, 5.0)); 10], 9, "#fff", 1.0);
        assert_eq!(svg.matches(">2025<").count(), 1, "ultimo anno una volta sola");
    }
}
