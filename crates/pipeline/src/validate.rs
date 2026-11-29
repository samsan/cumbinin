//! `validate`: controlli di coerenza sul dataset prodotto. Errori → codice d'uscita 1.

use std::fs;

use anyhow::{anyhow, Context, Result};
use cumbinin_core::model::{format_semester, Dataset};

use crate::build::BuildSummary;
use crate::project::Project;

/// Valida dataset e riepilogo dell'ultima build e stampa l'esito; `false` se ci sono errori.
pub fn run(p: &Project) -> Result<bool> {
    let bin = p.assets_dir().join(crate::build::DATASET_FILE);
    let bytes = fs::read(&bin).with_context(|| format!("{} mancante: esegui `build`", bin.display()))?;
    let ds = Dataset::from_bytes(&bytes).map_err(|e| anyhow!("dataset illeggibile: {e}"))?;
    let sp = p.build_dir().join("summary.json");
    let summary: BuildSummary = serde_json::from_str(&fs::read_to_string(&sp).with_context(|| format!("{} mancante", sp.display()))?)?;
    let (errors, warnings) = check(&ds, &summary);
    for w in &warnings {
        eprintln!("  ⚠ {w}");
    }
    for e in &errors {
        eprintln!("  ✗ {e}");
    }
    if errors.is_empty() {
        eprintln!("  ✓ validazione superata ({} avvisi)", warnings.len());
    } else {
        eprintln!("  ✗ validazione fallita: {} errori", errors.len());
    }
    Ok(errors.is_empty())
}

/// Controlli: (errori, avvisi).
fn check(ds: &Dataset, s: &BuildSummary) -> (Vec<String>, Vec<String>) {
    let mut errors = Vec::new();
    let mut warnings = s.warnings.clone();

    // 1. Conservazione dei totali nella ripartizione sugli esagoni.
    for (i, l) in ds.levels.iter().enumerate() {
        for (what, tot, lv) in [
            ("edifici 2021", s.edi21_sections, s.edi21_levels.get(i)),
            ("edifici 2011", s.edi11_sections, s.edi11_levels.get(i)),
        ] {
            let lv = lv.copied().unwrap_or(0.0);
            let rel = if tot > 0.0 { (lv - tot).abs() / tot } else { 0.0 };
            if rel > 0.005 {
                errors.push(format!("livello {} m: {what} {lv:.0} vs sezioni {tot:.0} (scarto {:.2}%)", l.size, rel * 100.0));
            }
        }
    }

    // 2. Plausibilità delle quotazioni.
    let mut bad = Vec::new();
    for z in &ds.zones {
        for (ti, series) in z.quotes.iter().enumerate() {
            for (si, q) in series.iter().enumerate() {
                let Some(q) = q else { continue };
                let label = || {
                    format!(
                        "{} {} {} {}",
                        ds.comuni[z.comune as usize].name,
                        z.code,
                        ds.tipologie[ti].name,
                        format_semester(ds.semesters[si])
                    )
                };
                if q.cmin > q.cmax {
                    bad.push(format!("{}: min {} > max {}", label(), q.cmin, q.cmax));
                }
                if !(100.0..=8000.0).contains(&q.cmin) || !(100.0..=8000.0).contains(&q.cmax) {
                    bad.push(format!("{}: {}–{} €/m² fuori intervallo plausibile", label(), q.cmin, q.cmax));
                }
            }
        }
    }
    if !bad.is_empty() {
        errors.push(format!("{} quotazioni non plausibili, es.: {}", bad.len(), bad.iter().take(5).cloned().collect::<Vec<_>>().join("; ")));
    }

    // 3. Comuni senza quotazioni nell'ultimo semestre.
    if !ds.comuni.is_empty() {
        let n = s.comuni_without_quotes.len();
        if n > 0 {
            let msg = format!(
                "{n}/{} comuni senza prezzo nell'ultimo semestre: {}",
                ds.comuni.len(),
                s.comuni_without_quotes.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
            );
            if n * 10 > ds.comuni.len() {
                errors.push(msg);
            } else {
                warnings.push(msg);
            }
        }
    }

    // 4. Zone senza perimetro (non posizionabili sulla mappa).
    let quoted_without_geom: Vec<&String> = s
        .zones_without_geometry
        .iter()
        .filter(|k| s.zone_price.keys().any(|zp| zp.ends_with(k.as_str())))
        .collect();
    if !quoted_without_geom.is_empty() {
        warnings.push(format!(
            "{} zone quotate senza perimetro (servono i KML del semestre corrente): {}",
            quoted_without_geom.len(),
            quoted_without_geom.iter().take(8).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        ));
    }

    // 5. Copertura: celle abitate del livello fine con un prezzo nell'ultimo semestre.
    if let (Some(level), Some(last)) = (ds.levels.last(), ds.semesters.len().checked_sub(1)) {
        let inhabited: Vec<_> = level.cells.iter().filter(|c| c.inhabited()).collect();
        let priced = inhabited.iter().filter(|c| c.price(ds, 0, last).is_some()).count();
        let cov = if inhabited.is_empty() { 0.0 } else { priced as f64 / inhabited.len() as f64 };
        let msg = format!(
            "copertura prezzi {}: {:.1}% delle celle abitate ({priced}/{})",
            format_semester(ds.semesters[last]),
            cov * 100.0,
            inhabited.len()
        );
        if cov < 0.95 {
            errors.push(msg);
        } else {
            eprintln!("  ✓ {msg}");
        }
    } else {
        warnings.push("nessuna quotazione OMI: il dataset contiene solo i dati ISTAT".into());
    }

    // 6. Continuità della serie storica.
    let mut gaps = Vec::new();
    for w in ds.semesters.windows(2) {
        let next = if w[0] % 10 == 1 { w[0] + 1 } else { (w[0] / 10 + 1) * 10 + 1 };
        if w[1] != next {
            gaps.push(format!("{} → {}", format_semester(w[0]), format_semester(w[1])));
        }
    }
    if !gaps.is_empty() {
        warnings.push(format!("buchi nella serie OMI: {}", gaps.join(", ")));
    }

    (errors, warnings)
}
