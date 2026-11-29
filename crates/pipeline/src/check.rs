//! `check`: cosa c'è di nuovo nelle fonti, senza scaricare.

use std::fs;

use anyhow::Result;
use cumbinin_core::model::format_semester;
use regex::Regex;

use crate::omi;
use crate::project::{list_files, now_rfc3339, Lock, Project};

/// Ultimo semestre OMI pubblicato, dalla pagina di annuncio e dall'elenco GEOPOI.
pub fn latest_published(p: &Project, agent: &ureq::Agent) -> Option<u16> {
    let pages = [
        // "2° semestre 2025", "1 ° semestre del 2026"
        (&p.cfg.omi.announcement_url, r"(?i)\b(?<half>[12])\s*°\s*semestre\s*(?:del\s+)?(?<year>20\d\d)"),
        // "SEMESTRE":"20261"
        (&p.cfg.omi.semesters_url, r#""SEMESTRE"\s*:\s*"(?<year>20\d\d)(?<half>[12])""#),
    ];
    let mut best = None;
    for (url, re) in pages {
        let Some(text) = agent.get(url).call().ok().and_then(|r| r.into_string().ok()) else { continue };
        for c in Regex::new(re).unwrap().captures_iter(&text) {
            best = best.max(Some(omi::semester(&c["year"], &c["half"])));
        }
    }
    best
}

pub fn run(p: &Project, lock: &mut Lock) -> Result<()> {
    let agent = crate::fetch::agent();

    eprintln!("• Fonti scaricabili");
    for src in p.cfg.sources.iter().filter(|s| s.kind == "http") {
        for (i, url) in src.urls.iter().enumerate() {
            if url.contains("{omi_latest}") {
                continue;
            }
            let name = src.file_name(i, url);
            let prev = lock.sources.get(&src.id).and_then(|m| m.get(&name));
            let status = match agent.head(url).call() {
                Ok(r) => {
                    let etag = r.header("ETag").map(str::to_string);
                    let lm = r.header("Last-Modified").map(str::to_string);
                    match prev {
                        None => "da scaricare".to_string(),
                        Some(pl) if etag.is_some() && etag == pl.etag => "invariata".into(),
                        Some(pl) if lm.is_some() && lm == pl.last_modified => "invariata".into(),
                        Some(_) if etag.is_none() && lm.is_none() => "sconosciuto (nessun ETag/Last-Modified)".into(),
                        Some(_) => "AGGIORNATA alla fonte".into(),
                    }
                }
                Err(ureq::Error::Status(c, _)) => format!("HTTP {c}"),
                Err(_) => "irraggiungibile".into(),
            };
            eprintln!("  {:<28} {:<28} {}", src.id, name, status);
        }
    }

    eprintln!("• OMI (Agenzia delle Entrate)");
    let published = latest_published(p, &agent);
    lock.omi_latest_published = published.or(lock.omi_latest_published);
    lock.checked_at = Some(now_rfc3339());
    p.save_lock(lock)?;
    let ingested = omi::latest_ingested(p)?;
    let fmt = |s: Option<u16>| s.map(format_semester).unwrap_or_else(|| "—".into());
    eprintln!("  ultimo semestre pubblicato: {}", fmt(published));
    eprintln!("  ultimo semestre importato:  {}", fmt(ingested));

    let mut new_inbox = Vec::new();
    for f in list_files(&p.inbox_dir()) {
        if !lock.inbox_ingested.contains(&omi::sha256(&fs::read(&f)?)) {
            new_inbox.push(f.strip_prefix(&p.root).unwrap_or(&f).display().to_string());
        }
    }
    if !new_inbox.is_empty() {
        eprintln!("  file nuovi in inbox da importare: {}", new_inbox.join(", "));
    }

    // `None < Some(_)`: anche "pubblicato, ma niente importato" è un ritardo.
    if published > ingested {
        let instructions = p.source("omi_inbox").map(|s| s.instructions.as_str()).unwrap_or("");
        eprintln!(
            "\n  ➜ È disponibile un semestre OMI più recente ({}).\n    Scaricalo da {}\n    e copialo in data/inbox/omi.\n{instructions}",
            fmt(published),
            p.cfg.omi.download_url,
        );
    }
    Ok(())
}
