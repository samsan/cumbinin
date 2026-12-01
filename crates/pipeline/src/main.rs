//! `cumbinin-data`: pipeline dei dati open per la mappa Cumbinin.
//!
//! Procedura semestrale: `cumbinin-data update`
//! (check → fetch → ingest → build → validate → diff).

mod build;
mod check;
mod diff;
mod fetch;
mod geom;
mod istat;
mod lands;
mod ntn;
mod omi;
mod project;
mod terrain;
mod text;
mod validate;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

use project::Project;

#[derive(Parser)]
#[command(name = "cumbinin-data", version, about = "Pipeline dati open → mappa esagonale del Friuli Venezia Giulia")]
struct Cli {
    /// Cartella del progetto (default: risale dalla cartella corrente fino a data/sources.toml)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Controlla se le fonti hanno novità (nuovo semestre OMI, file aggiornati, inbox)
    Check,
    /// Scarica le fonti automatiche in data/raw/
    Fetch {
        /// Solo la fonte con questo id
        #[arg(long)]
        only: Option<String>,
        /// Ignora ETag/Last-Modified e riscarica
        #[arg(long)]
        force: bool,
    },
    /// Legge i file OMI (mirror, GEOPOI, inbox) e le compravendite (inbox/ntn), scrive data/normalized/
    Ingest,
    /// Costruisce web/assets/fvg.bin
    Build {
        /// Passo della griglia di campionamento in metri
        #[arg(long, default_value_t = 50.0)]
        step: f64,
    },
    /// Controlli di coerenza sul dataset (esce con 1 in caso di errori)
    Validate,
    /// Confronta l'ultima build con la precedente e scrive un report
    Diff,
    /// check → fetch → ingest → build → validate → diff
    Update {
        #[arg(long)]
        force: bool,
        #[arg(long, default_value_t = 50.0)]
        step: f64,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("✗ {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// `Ok(false)`: la validazione non è passata.
fn run(cli: Cli) -> Result<bool> {
    let p = Project::discover(cli.root)?;
    let mut lock = p.load_lock()?;
    match cli.cmd {
        Cmd::Check => check::run(&p, &mut lock)?,
        Cmd::Fetch { only, force } => fetch::run(&p, &mut lock, only.as_deref(), force)?,
        Cmd::Ingest => {
            omi::ingest(&p, &mut lock)?;
            ntn::ingest(&p)?;
        }
        Cmd::Build { step } => build::run(&p, &lock, step)?,
        Cmd::Validate => return validate::run(&p),
        Cmd::Diff => diff::run(&p)?,
        Cmd::Update { force, step } => {
            eprintln!("━━ 1/6 check");
            check::run(&p, &mut lock)?;
            eprintln!("━━ 2/6 fetch");
            fetch::run(&p, &mut lock, None, force)?;
            eprintln!("━━ 3/6 ingest");
            omi::ingest(&p, &mut lock)?;
            ntn::ingest(&p)?;
            eprintln!("━━ 4/6 build");
            build::run(&p, &lock, step)?;
            eprintln!("━━ 5/6 validate");
            let ok = validate::run(&p)?;
            eprintln!("━━ 6/6 diff");
            diff::run(&p)?;
            return Ok(ok);
        }
    }
    Ok(true)
}
