//! Percorsi del progetto e lettura del registro fonti / lockfile.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct SourcesFile {
    pub area: Area,
    pub omi: OmiCfg,
    #[serde(rename = "source")]
    pub sources: Vec<Source>,
}

/// Area coperta dalla mappa: una regione, o alcune sue province.
#[derive(Deserialize)]
pub struct Area {
    pub region_istat: u32,
    pub provinces: Vec<Province>,
}

#[derive(Deserialize)]
pub struct Province {
    pub sigla: String,
    pub istat: u32,
}

impl Area {
    pub fn has_province(&self, istat: u32) -> bool {
        self.provinces.iter().any(|p| p.istat == istat)
    }
}

#[derive(Deserialize)]
pub struct OmiCfg {
    pub announcement_url: String,
    pub semesters_url: String,
    pub download_url: String,
}

/// Voce `[[source]]` di `sources.toml` (i campi solo descrittivi, come `cadence`, non servono al codice).
#[derive(Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub endpoints: Vec<String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub bbox: Vec<f64>,
    pub license: String,
    pub attribution: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub instructions: String,
}

impl Source {
    /// Nome del file locale per l'URL i-esimo (dopo la sostituzione dei segnaposto).
    pub fn file_name(&self, i: usize, url: &str) -> String {
        if let Some(f) = self.files.get(i) {
            return f.clone();
        }
        let base = url.split(['?', '#']).next().unwrap_or(url);
        base.rsplit('/').next().unwrap_or("download").to_string()
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Lock {
    /// Ultimo semestre OMI pubblicato secondo l'ultimo `check` (es. 20261).
    pub omi_latest_published: Option<u16>,
    pub checked_at: Option<String>,
    pub sources: BTreeMap<String, BTreeMap<String, FileLock>>,
    /// sha256 dei file della inbox già importati. Solo l'impronta, non il nome: i file
    /// scaricati dall'area riservata contengono nel nome il codice fiscale di chi li scarica.
    pub inbox_ingested: BTreeSet<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct FileLock {
    pub url: String,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    pub sha256: String,
    pub bytes: u64,
    pub fetched_at: String,
}

pub struct Project {
    pub root: PathBuf,
    pub cfg: SourcesFile,
}

impl Project {
    /// Risale dalla cartella corrente fino a trovare `data/sources.toml`.
    pub fn discover(root: Option<PathBuf>) -> Result<Project> {
        let root = match root {
            Some(r) => r,
            None => {
                let mut dir = std::env::current_dir()?;
                loop {
                    if dir.join("data/sources.toml").is_file() {
                        break dir;
                    }
                    if !dir.pop() {
                        bail!("data/sources.toml non trovato: lancia il comando dalla cartella del progetto o usa --root");
                    }
                }
            }
        };
        let path = root.join("data/sources.toml");
        let text = fs::read_to_string(&path).with_context(|| format!("lettura {}", path.display()))?;
        let cfg: SourcesFile = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        Ok(Project { root, cfg })
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.cfg.sources.iter().find(|s| s.id == id)
    }

    pub fn raw_dir(&self, id: &str) -> PathBuf {
        self.root.join("data/raw").join(id)
    }

    pub fn raw_file(&self, id: &str, name: &str) -> PathBuf {
        self.raw_dir(id).join(name)
    }

    pub fn normalized(&self, name: &str) -> PathBuf {
        self.root.join("data/normalized").join(name)
    }

    pub fn build_dir(&self) -> PathBuf {
        self.root.join("data/build")
    }

    pub fn reports_dir(&self) -> PathBuf {
        self.root.join("data/reports")
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("web/assets")
    }

    /// File OMI scaricati a mano (fonte `omi_inbox`).
    pub fn inbox_dir(&self) -> PathBuf {
        self.root.join("data/inbox/omi")
    }

    /// Volumi di compravendita OMI scaricati a mano (fonte `ntn_inbox`).
    pub fn ntn_inbox_dir(&self) -> PathBuf {
        self.root.join("data/inbox/ntn")
    }

    fn lock_path(&self) -> PathBuf {
        self.root.join("data/sources.lock.json")
    }

    pub fn load_lock(&self) -> Result<Lock> {
        let p = self.lock_path();
        if !p.exists() {
            return Ok(Lock::default());
        }
        serde_json::from_str(&fs::read_to_string(&p)?).with_context(|| format!("parsing {}", p.display()))
    }

    pub fn save_lock(&self, lock: &Lock) -> Result<()> {
        write_atomic(&self.lock_path(), serde_json::to_string_pretty(lock)?.as_bytes())
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp~");
    fs::write(&tmp, bytes).with_context(|| format!("scrittura {}", tmp.display()))?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn now_rfc3339() -> String {
    humantime::format_rfc3339_seconds(std::time::SystemTime::now()).to_string()
}

/// Elenca ricorsivamente i file di una cartella (ordinati, nascosti esclusi).
pub fn list_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.')) {
                continue; // nascosto
            }
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}
