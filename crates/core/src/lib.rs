//! Cumbinin core: tipi e algoritmi condivisi tra la pipeline dati (nativa)
//! e l'applicazione WebAssembly.
//!
//! - [`proj`]: trasversa di Mercatore: UTM 32N (ISTAT) e WGS84 → sistema di lavoro centrato a 13°E.
//! - [`hex`]: griglia esagonale "pointy-top" in coordinate assiali.
//! - [`model`]: il dataset serializzato (postcard) letto dall'app.
//! - [`color`]: scale colore delle "lenti".

pub mod color;
pub mod hex;
pub mod model;
pub mod proj;

pub use model::Dataset;
