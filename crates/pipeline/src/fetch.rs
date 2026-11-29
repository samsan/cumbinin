//! Download delle fonti automatiche con richieste condizionali, retry e sha256.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};

use crate::check;
use crate::project::{now_rfc3339, FileLock, Lock, Project, Source};

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(600))
        .user_agent("cumbinin-data/0.1 (open data pipeline)")
        .build()
}

/// Scarica le fonti; le facoltative possono fallire, le obbligatorie no (errore alla fine).
pub fn run(p: &Project, lock: &mut Lock, only: Option<&str>, force: bool) -> Result<()> {
    let agent = agent();
    let mut required_failed = false;
    for src in p.cfg.sources.iter().filter(|s| only.is_none_or(|o| o == s.id)) {
        let res = match src.kind.as_str() {
            "http" => fetch_http_source(p, &agent, src, lock, force),
            "overpass" => fetch_overpass_source(p, &agent, src, lock, force),
            "manual" => Ok(()),
            k => Err(anyhow!("tipo di fonte sconosciuto: {k}")),
        };
        if let Err(e) = res {
            eprintln!("  {} {}: {e:#}", if src.optional { "⚠" } else { "✗" }, src.id);
            required_failed |= !src.optional;
        }
        p.save_lock(lock)?;
    }
    if required_failed {
        bail!("download obbligatori falliti");
    }
    Ok(())
}

fn fetch_http_source(p: &Project, agent: &ureq::Agent, src: &Source, lock: &mut Lock, force: bool) -> Result<()> {
    // Segnaposto {omi_latest}: l'ultimo semestre OMI pubblicato.
    let mut latest = String::new();
    if src.urls.iter().any(|u| u.contains("{omi_latest}")) {
        let s = lock
            .omi_latest_published
            .or_else(|| check::latest_published(p, agent))
            .context("ultimo semestre OMI sconosciuto: impossibile risolvere {omi_latest}")?;
        lock.omi_latest_published = Some(s);
        latest = s.to_string();
    }

    for (i, url) in src.urls.iter().enumerate() {
        let url = url.replace("{omi_latest}", &latest);
        let name = src.file_name(i, &url).replace("{omi_latest}", &latest);
        let dest = p.raw_file(&src.id, &name);
        let prev = lock.sources.get(&src.id).and_then(|m| m.get(&name)).cloned();
        eprint!("  ↓ {}/{name} … ", src.id);
        match fetch_http(agent, &url, &dest, prev.as_ref(), force)? {
            None => eprintln!("invariato"),
            Some(fl) => {
                eprintln!("{} ({:.1} MB)", if prev.is_some() { "aggiornato" } else { "scaricato" }, fl.bytes as f64 / 1e6);
                lock.sources.entry(src.id.clone()).or_default().insert(name, fl);
            }
        }
    }
    Ok(())
}

/// GET condizionale con 3 tentativi (backoff esponenziale) su errori di rete, 429 e 5xx.
/// `None`: il file locale è già aggiornato.
fn fetch_http(agent: &ureq::Agent, url: &str, dest: &Path, prev: Option<&FileLock>, force: bool) -> Result<Option<FileLock>> {
    let mut delay = Duration::from_secs(2);
    let mut last_err = anyhow!("download fallito");
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(delay);
            delay *= 2;
        }
        let mut req = agent.get(url);
        if let Some(pl) = prev.filter(|_| !force && dest.exists()) {
            if let Some(e) = &pl.etag {
                req = req.set("If-None-Match", e);
            }
            if let Some(lm) = &pl.last_modified {
                req = req.set("If-Modified-Since", lm);
            }
        }
        match req.call() {
            Ok(resp) if resp.status() == 304 => return Ok(None),
            Ok(resp) => {
                let etag = resp.header("ETag").map(str::to_string);
                let last_modified = resp.header("Last-Modified").map(str::to_string);
                let (sha256, bytes) = save_body(resp.into_reader(), dest)?;
                if prev.is_some_and(|pl| pl.sha256 == sha256) {
                    return Ok(None);
                }
                return Ok(Some(FileLock { url: url.to_string(), etag, last_modified, sha256, bytes, fetched_at: now_rfc3339() }));
            }
            Err(ureq::Error::Status(code, resp)) => {
                let body: String = resp.into_string().unwrap_or_default().chars().take(160).collect();
                last_err = anyhow!("HTTP {code}: {}", body.trim());
                if code != 429 && code < 500 {
                    break;
                }
            }
            Err(e) => last_err = anyhow!("{e}"),
        }
    }
    Err(last_err)
}

/// Salva il corpo della risposta in `dest` (passando da un file temporaneo); restituisce sha256 e byte.
fn save_body(mut r: impl Read, dest: &Path) -> Result<(String, u64)> {
    if let Some(d) = dest.parent() {
        fs::create_dir_all(d)?;
    }
    let tmp = dest.with_extension("part~");
    let mut f = File::create(&tmp).with_context(|| format!("creazione {}", tmp.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut head = Vec::new();
    let mut total = 0u64;
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if head.len() < 512 {
            head.extend_from_slice(&buf[..n.min(512 - head.len())]);
        }
        h.update(&buf[..n]);
        f.write_all(&buf[..n])?;
        total += n as u64;
    }
    f.sync_all()?;
    drop(f);
    if let Err(e) = check_payload(&head, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, dest)?;
    Ok((format!("{:x}", h.finalize()), total))
}

/// Evita di salvare pagine d'errore HTML (o risposte vuote) al posto di ZIP/TIFF/CSV/KML.
fn check_payload(head: &[u8], dest: &Path) -> Result<()> {
    if head.is_empty() {
        bail!("risposta vuota");
    }
    let ext = dest.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let ok = match ext.as_str() {
        "zip" | "kmz" => head.starts_with(b"PK"),
        "tif" => head.starts_with(b"II*\0") || head.starts_with(b"MM\0*"),
        _ => {
            let s = String::from_utf8_lossy(head).trim_start().to_ascii_lowercase();
            !(s.starts_with("<!doctype html") || s.starts_with("<html"))
        }
    };
    if !ok {
        bail!("contenuto inatteso per .{ext} (pagina d'errore?)");
    }
    Ok(())
}

fn fetch_overpass_source(p: &Project, agent: &ureq::Agent, src: &Source, lock: &mut Lock, force: bool) -> Result<()> {
    let name = src.files.first().cloned().unwrap_or_else(|| "overpass.json".into());
    let dest = p.raw_file(&src.id, &name);
    let key = format!("{}/{}", src.id, name);
    // OSM cambia di continuo: riscarichiamo al più una volta ogni 30 giorni.
    if let Some(pl) = lock.sources.get(&src.id).and_then(|m| m.get(&name)).filter(|_| !force && dest.exists()) {
        let recent = humantime::parse_rfc3339(&pl.fetched_at).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 30 * 86_400));
        if recent {
            eprintln!("  = {key} recente ({}), salto", pl.fetched_at);
            return Ok(());
        }
    }
    let [south, west, north, east] = src.bbox[..] else { bail!("bbox mancante per {}", src.id) };
    let query = src.query.replace("{bbox}", &format!("{south},{west},{north},{east}"));
    let mut last_err = anyhow!("nessun endpoint Overpass configurato");
    for ep in &src.endpoints {
        let mut delay = Duration::from_secs(5);
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(delay);
                delay *= 2;
            }
            eprint!("  ↓ {key} da {ep} … ");
            let body = match agent.post(ep).send_form(&[("data", query.as_str())]) {
                Ok(resp) => resp.into_string()?,
                Err(ureq::Error::Status(code, _)) => {
                    eprintln!("HTTP {code}");
                    last_err = anyhow!("HTTP {code} da {ep}");
                    continue;
                }
                Err(e) => {
                    eprintln!("errore di rete");
                    last_err = anyhow!("{e}");
                    continue;
                }
            };
            let n = match serde_json::from_str::<serde_json::Value>(&body) {
                Ok(v) => v.get("elements").and_then(|e| e.as_array()).map_or(0, |a| a.len()),
                Err(e) => {
                    eprintln!("risposta non JSON");
                    last_err = anyhow!("risposta non JSON: {e}");
                    continue;
                }
            };
            if n == 0 {
                eprintln!("nessun elemento");
                last_err = anyhow!("nessun elemento restituito");
                continue;
            }
            let (sha256, bytes) = save_body(body.as_bytes(), &dest)?;
            eprintln!("{n} elementi");
            let fl = FileLock { url: ep.clone(), etag: None, last_modified: None, sha256, bytes, fetched_at: now_rfc3339() };
            lock.sources.entry(src.id.clone()).or_default().insert(name, fl);
            return Ok(());
        }
    }
    Err(last_err)
}
