//! `diff`: confronto tra la build corrente e la precedente, con report Markdown.

use std::fmt::Write as _;
use std::fs;

use anyhow::Result;
use cumbinin_core::model::format_semester;

use crate::build::BuildSummary;
use crate::project::{write_atomic, Project};

pub fn run(p: &Project) -> Result<()> {
    let dir = p.build_dir();
    let cur: BuildSummary = match fs::read_to_string(dir.join("summary.json")) {
        Ok(t) => serde_json::from_str(&t)?,
        Err(_) => {
            eprintln!("  nessuna build da confrontare: esegui `build`");
            return Ok(());
        }
    };
    let prev: Option<BuildSummary> = fs::read_to_string(dir.join("summary.prev.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());

    let fmt = |s: Option<u16>| s.map(format_semester).unwrap_or_else(|| "—".into());
    let mut md = String::new();
    writeln!(md, "# Cumbinin – differenze tra build\n")?;
    writeln!(md, "- Build corrente: {} (ultimo semestre OMI {})", cur.built_at, fmt(cur.latest_semester))?;
    let Some(prev) = prev else {
        writeln!(md, "- Nessuna build precedente: questo è il primo riepilogo.\n")?;
        writeln!(md, "## Prezzo medio per comune (abitazioni civili, €/m²)\n")?;
        writeln!(md, "| Comune | €/m² |\n|---|---:|")?;
        for (c, v) in &cur.comune_price {
            writeln!(md, "| {c} | {v:.0} |")?;
        }
        return save(p, &cur, md);
    };
    writeln!(md, "- Build precedente: {} (ultimo semestre OMI {})\n", prev.built_at, fmt(prev.latest_semester))?;

    let added: Vec<_> = cur.semesters.iter().filter(|s| !prev.semesters.contains(s)).map(|s| format_semester(*s)).collect();
    if !added.is_empty() {
        writeln!(md, "**Semestri aggiunti:** {}\n", added.join(", "))?;
    }

    let mut changes: Vec<(String, f32, f32)> = cur
        .comune_price
        .iter()
        .filter_map(|(c, v)| prev.comune_price.get(c).map(|o| (c.clone(), *o, *v)))
        .filter(|(_, o, v)| (v - o).abs() >= 1.0)
        .collect();
    changes.sort_by(|a, b| ((b.2 - b.1) / b.1).abs().total_cmp(&((a.2 - a.1) / a.1).abs()));
    writeln!(md, "## Variazioni di prezzo per comune ({} comuni cambiati)\n", changes.len())?;
    if !changes.is_empty() {
        writeln!(md, "| Comune | prima | ora | Δ |\n|---|---:|---:|---:|")?;
        for (c, o, v) in &changes {
            writeln!(md, "| {c} | {o:.0} | {v:.0} | {:+.1}% |", (v - o) / o * 100.0)?;
        }
    }

    let new_z: Vec<_> = cur.zone_price.keys().filter(|k| !prev.zone_price.contains_key(*k)).collect();
    let gone_z: Vec<_> = prev.zone_price.keys().filter(|k| !cur.zone_price.contains_key(*k)).collect();
    writeln!(md, "\n## Zone OMI\n\n- nuove o di nuovo quotate: {}\n- non più quotate: {}", new_z.len(), gone_z.len())?;
    for z in new_z.iter().take(30) {
        writeln!(md, "  - + {z}")?;
    }
    for z in gone_z.iter().take(30) {
        writeln!(md, "  - − {z}")?;
    }

    for (c, o, v) in changes.iter().take(10) {
        eprintln!("  {c:<40} {o:>6.0} → {v:>6.0} €/m² ({:+.1}%)", (v - o) / o * 100.0);
    }
    save(p, &cur, md)
}

fn save(p: &Project, cur: &BuildSummary, md: String) -> Result<()> {
    let sem = cur.latest_semester.map(|s| format!("{}-{}", s / 10, s % 10)).unwrap_or_else(|| "nosem".into());
    let stamp = cur.built_at.get(..10).unwrap_or("data");
    let path = p.reports_dir().join(format!("diff-{sem}-{stamp}.md"));
    write_atomic(&path, md.as_bytes())?;
    eprintln!("  report: {}", path.strip_prefix(&p.root).unwrap_or(&path).display());
    Ok(())
}
