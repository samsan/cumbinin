//! Cumbinin – mappa esagonale "stile Civilization" del mercato casa in Friuli Venezia Giulia.
//!
//! Punto d'ingresso WebAssembly: carica `assets/fvg.bin`, crea lo stato e collega
//! gli eventi del DOM. Il disegno è in [`render`] e [`minimap`], i pannelli in [`ui`], i testi
//! in [`i18n`].

pub mod fmt;
pub mod i18n;
pub mod minimap;
pub mod state;
pub mod theme;
pub mod ui;

#[cfg(target_arch = "wasm32")]
mod render;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_arch = "wasm32")]
pub use web::start;
