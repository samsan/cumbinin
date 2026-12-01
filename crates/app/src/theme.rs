//! I due stili del sito: "Civ" (scuro, il primo) e "mappa antica" (pergamena e inchiostro).
//! Qui l'aspetto della mappa disegnata su canvas; i colori dei dati sono in
//! `cumbinin_core::color`, quelli della pagina in `style.css` (`[data-theme="antica"]`).

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme {
    #[default]
    Civ,
    Antica,
}

impl Theme {
    pub const ALL: [Theme; 2] = [Theme::Civ, Theme::Antica];

    /// Nome nei link (`#stile=antica`), nella memoria del browser e in `data-theme`.
    pub fn code(self) -> &'static str {
        ["civ", "antica"][self as usize]
    }

    pub fn from_code(s: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.code() == s)
    }

    pub fn style(self) -> &'static MapStyle {
        match self {
            Theme::Civ => &CIV,
            Theme::Antica => &ANTICA,
        }
    }
}

/// Font e colori del disegno della mappa.
pub struct MapStyle {
    /// Colore della barra del browser (`<meta name="theme-color">`).
    pub chrome: &'static str,
    pub name_font: &'static str,
    pub value_font: &'static str,
    pub place_font: &'static str,
    /// Famiglia dei €/m² sugli esagoni.
    pub number_family: &'static str,
    /// Alone del confine dell'area: (spessore relativo, colore), dal più largo.
    pub outline: [(f64, &'static str); 3],
    /// Reticolo con esagoni grandi e piccoli.
    pub grid: (&'static str, &'static str),
    /// Lati superiori più chiari ("tessera"); niente sulla carta.
    pub bevel: Option<&'static str>,
    pub zone_edge: &'static str,
    pub border_shadow: &'static str,
    /// Monti: lato in luce, lato in ombra, contorno a inchiostro (facoltativo), neve.
    pub mount: (&'static str, &'static str, Option<&'static str>, &'static str),
    pub hills: &'static str,
    pub waves: &'static str,
    /// Trasparenza dei simboli del terreno nella nebbia.
    pub fog_glyphs: f64,
    /// Confini delle terre attorno all'area, nella nebbia (pieni per gli Stati, a trattini per le
    /// regioni): filo e bordo in contrasto sotto.
    pub frontier: (&'static str, &'static str),
    /// Nomi delle terre attorno all'area, per Stati, regioni e mare: (font, corpo px, spaziatura px).
    pub realm_font: [(&'static str, f64, f64); 3],
    /// Inchiostro dei nomi di terre e mare, e loro alone.
    pub realm_ink: (&'static str, &'static str),
    pub realm_halo: &'static str,
    /// Minimappa (il riquadro della vista ha i colori del mirino, `crosshair`).
    pub minimap: MiniStyle,
    pub banner_shadow: &'static str,
    pub banner_bg: &'static str,
    pub banner_ink: &'static str,
    pub flag_ring: &'static str,
    /// Testo scuro e chiaro sulla capsula del valore e sugli esagoni.
    pub cap_text: (&'static str, &'static str),
    pub number_text: (&'static str, &'static str),
    pub place_halo: &'static str,
    /// Località maggiori e minori.
    pub place_ink: (&'static str, &'static str),
    pub hover: &'static str,
    /// Selezione: contorno, alone, velo.
    pub select: (&'static str, &'static str, &'static str),
    /// Impulso della selezione (cerchio d'oro che si allarga e svanisce): anello e alone.
    pub pulse: (&'static str, &'static str),
    /// Mirino: (colore, spessore), dal sotto al sopra.
    pub crosshair: [(&'static str, f64); 2],
}

/// Colori della minimappa: sagoma, contorno, capoluoghi e velo del riquadro della vista.
#[derive(Clone, Copy)]
pub struct MiniStyle {
    pub land: &'static str,
    pub edge: &'static str,
    pub city: &'static str,
    pub fill: &'static str,
}

/// Selezione e suo impulso: lo stesso oro in tutti e due gli stili.
const SELECT: (&str, &str, &str) = ("#ffe68a", "rgba(255,220,120,1)", "rgba(255,240,190,0.25)");
const PULSE: (&str, &str) = ("#ffd35c", "rgba(255,205,90,0.9)");

pub const CIV: MapStyle = MapStyle {
    chrome: "#0a1622",
    name_font: "600 11.5px Cinzel, Georgia, serif",
    value_font: "700 11px system-ui, sans-serif",
    place_font: "italic 500 12px Georgia, 'Times New Roman', serif",
    number_family: "system-ui, sans-serif",
    outline: [(4.0, "rgba(150,205,240,0.08)"), (2.2, "rgba(150,205,240,0.16)"), (1.0, "rgba(150,205,240,0.45)")],
    grid: ("rgba(10,14,20,0.42)", "rgba(10,14,20,0.28)"),
    bevel: Some("rgba(255,250,235,0.10)"),
    zone_edge: "rgba(255,248,225,0.55)",
    border_shadow: "rgba(5,8,12,0.65)",
    mount: ("#857b6c", "#4b443a", None, "#dfe4e8"),
    hills: "rgba(30,36,20,0.55)",
    waves: "rgba(170,215,235,0.32)",
    fog_glyphs: 0.4,
    frontier: ("#e2c47e", "rgba(5,8,12,0.55)"),
    realm_font: [
        ("600 15px Cinzel, Georgia, serif", 15.0, 6.0),
        ("600 12px Cinzel, Georgia, serif", 12.0, 4.0),
        ("italic 500 15px Georgia, 'Times New Roman', serif", 15.0, 3.0),
    ],
    realm_ink: ("rgba(236,224,196,0.82)", "rgba(170,215,235,0.8)"),
    realm_halo: "rgba(6,9,14,0.75)",
    minimap: MiniStyle { land: "rgba(150,205,240,0.22)", edge: "rgba(150,205,240,0.7)", city: "#efe6cf", fill: "rgba(255,211,92,0.18)" },
    banner_shadow: "rgba(0,0,0,0.4)",
    banner_bg: "rgba(13,19,28,0.92)",
    banner_ink: "#f4ead0",
    flag_ring: "rgba(244,234,208,0.7)",
    cap_text: ("#14161a", "#fbf6ea"),
    number_text: ("rgba(20,22,26,0.85)", "rgba(251,246,234,0.92)"),
    place_halo: "rgba(6,9,14,0.85)",
    place_ink: ("#fff4d6", "#e6e0cf"),
    hover: "rgba(255,255,255,0.9)",
    select: SELECT,
    pulse: PULSE,
    crosshair: [("rgba(5,8,12,0.8)", 4.0), ("#ffd35c", 2.0)],
};

/// Pergamena, inchiostro seppia e rosso, lettere onciali e corsivo da libro.
pub const ANTICA: MapStyle = MapStyle {
    chrome: "#e6d5ad",
    name_font: "400 12px 'Uncial Antiqua', Georgia, serif",
    value_font: "700 12px 'EB Garamond', Georgia, serif",
    place_font: "italic 500 13.5px 'EB Garamond', Georgia, serif",
    number_family: "'EB Garamond', Georgia, serif",
    outline: [(5.0, "rgba(120,86,44,0.10)"), (2.6, "rgba(90,62,30,0.18)"), (1.0, "rgba(58,38,20,0.8)")],
    grid: ("rgba(92,64,34,0.22)", "rgba(92,64,34,0.14)"),
    bevel: None,
    zone_edge: "rgba(58,38,20,0.55)",
    border_shadow: "rgba(58,38,20,0.55)",
    mount: ("#f1e6c8", "#a1825a", Some("#3d2b1a"), "#fbf6e8"),
    hills: "rgba(70,48,24,0.7)",
    waves: "rgba(46,84,96,0.55)",
    fog_glyphs: 0.5,
    frontier: ("rgba(140,28,19,0.85)", "rgba(250,242,220,0.45)"),
    realm_font: [
        ("400 16px 'Uncial Antiqua', Georgia, serif", 16.0, 6.0),
        ("400 13px 'Uncial Antiqua', Georgia, serif", 13.0, 4.0),
        ("italic 500 16px 'EB Garamond', Georgia, serif", 16.0, 3.0),
    ],
    realm_ink: ("rgba(58,38,20,0.82)", "rgba(46,84,96,0.9)"),
    realm_halo: "rgba(244,234,208,0.75)",
    minimap: MiniStyle { land: "rgba(140,104,60,0.25)", edge: "rgba(58,38,20,0.75)", city: "#3a2716", fill: "rgba(140,28,19,0.12)" },
    banner_shadow: "rgba(58,38,20,0.35)",
    banner_bg: "rgba(246,237,212,0.95)",
    banner_ink: "#3a2716",
    flag_ring: "rgba(58,38,20,0.7)",
    cap_text: ("#2a1c0f", "#fbf4e2"),
    number_text: ("rgba(42,28,15,0.9)", "rgba(251,244,226,0.95)"),
    place_halo: "rgba(244,234,208,0.85)",
    place_ink: ("#2f1f10", "#5a4630"),
    hover: "rgba(40,26,12,0.85)",
    select: SELECT,
    pulse: PULSE,
    crosshair: [("rgba(250,242,220,0.9)", 4.0), ("#8c1c13", 2.0)],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_code(t.code()), Some(t));
        }
        assert_eq!(Theme::from_code("tolkien"), None);
    }
}
