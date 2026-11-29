//! Scale colore delle lenti, pensate per lo sfondo scuro "stile Civ".

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    pub fn css(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    pub fn css_alpha(&self, a: f32) -> String {
        format!("rgba({},{},{},{:.3})", self.0, self.1, self.2, a)
    }

    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(l(self.0, o.0), l(self.1, o.1), l(self.2, o.2))
    }

    pub fn lighten(self, t: f32) -> Rgb {
        self.mix(Rgb(255, 255, 255), t)
    }

    pub fn darken(self, t: f32) -> Rgb {
        self.mix(Rgb(0, 0, 0), t)
    }
}

/// Colori delle lenti e del terreno: c'è una tavolozza normale e una per daltonici.
pub struct Palette {
    /// Prezzo: da economico a caro.
    pub price: &'static [Rgb],
    /// Epoca di costruzione, dalla classe più antica alla più recente.
    pub age: [Rgb; 9],
    /// Quota di edifici recenti: da nulla a molta.
    pub recent: &'static [Rgb],
    /// Terreno sotto la nebbia, nell'ordine di [`crate::model::Relief`]: pianura, collina,
    /// montagna, alta montagna, acqua. Grigi (l'acqua grigio ardesia): sulla mappa il colore
    /// è riservato ai dati, il terreno si riconosce dall'ombreggiatura e dai simboli.
    pub terrain: [Rgb; 5],
}

const TERRAIN: [Rgb; 5] = [Rgb::hex(0x5d5e5a), Rgb::hex(0x565752), Rgb::hex(0x5d5955), Rgb::hex(0x6c6a67), Rgb::hex(0x2b3a47)];

pub const STANDARD: Palette = Palette {
    // Dal verde-acqua (economico) al porpora (caro).
    price: &[
        Rgb::hex(0x2a7f86),
        Rgb::hex(0x4aa35a),
        Rgb::hex(0xa9c94a),
        Rgb::hex(0xf0c043),
        Rgb::hex(0xe98a3a),
        Rgb::hex(0xc94a4a),
        Rgb::hex(0x8e2f6b),
    ],
    // Dal seppia (antico) al ciano brillante (recente).
    age: [
        Rgb::hex(0x7a4a2a),
        Rgb::hex(0x9a6234),
        Rgb::hex(0xb88443),
        Rgb::hex(0xc9a75a),
        Rgb::hex(0xb7b86a),
        Rgb::hex(0x86b77a),
        Rgb::hex(0x58ad8d),
        Rgb::hex(0x3aa6b3),
        Rgb::hex(0x46c6e6),
    ],
    // Dall'indaco (nulla) al giallo-lime (molto recente).
    recent: &[Rgb::hex(0x3b4d7a), Rgb::hex(0x3f7f8f), Rgb::hex(0x5fae6e), Rgb::hex(0xa8d65a), Rgb::hex(0xf2f07a)],
    terrain: TERRAIN,
};

const VIRIDIS: [Rgb; 5] = [Rgb::hex(0x414487), Rgb::hex(0x2a788e), Rgb::hex(0x22a884), Rgb::hex(0x7ad151), Rgb::hex(0xfde725)];

/// Per daltonici: rampe "viridis" (blu-viola → verde → giallo) con luminosità sempre
/// crescente, leggibili con ogni discromatopsia; acqua più scura, per non confondersi
/// con i valori bassi.
pub const COLORBLIND: Palette = Palette {
    price: &VIRIDIS,
    age: [
        Rgb::hex(0x414487),
        Rgb::hex(0x355f8d),
        Rgb::hex(0x2a788e),
        Rgb::hex(0x21918c),
        Rgb::hex(0x22a884),
        Rgb::hex(0x44bf70),
        Rgb::hex(0x7ad151),
        Rgb::hex(0xbddf26),
        Rgb::hex(0xfde725),
    ],
    recent: &VIRIDIS,
    terrain: [TERRAIN[0], TERRAIN[1], TERRAIN[2], TERRAIN[3], Rgb::hex(0x1c2630)],
};

/// Celle abitate senza dato per la lente: grigio più chiaro del terreno, per distinguerle.
pub const NODATA: Rgb = Rgb::hex(0x858a91);

/// "Mare" dietro la mappa: la nebbia attorno all'area sfuma verso questo colore.
pub const OCEAN: Rgb = Rgb::hex(0x10293b);

/// Colori "civiltà" per i confini comunali.
pub const CIV_COLORS: [Rgb; 12] = [
    Rgb::hex(0xe6c35c),
    Rgb::hex(0x5cb8e6),
    Rgb::hex(0xe66c5c),
    Rgb::hex(0x8ee65c),
    Rgb::hex(0xc65ce6),
    Rgb::hex(0xe69a5c),
    Rgb::hex(0x5ce6c0),
    Rgb::hex(0xe65ca8),
    Rgb::hex(0xb4b4ff),
    Rgb::hex(0xffe9a8),
    Rgb::hex(0x9fd8a0),
    Rgb::hex(0xff9f9f),
];

/// Interpolazione lineare lungo una rampa (almeno due colori), `t` in 0..1.
pub fn ramp(stops: &[Rgb], t: f32) -> Rgb {
    if !t.is_finite() {
        return NODATA;
    }
    let t = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (t.floor() as usize).min(stops.len() - 2);
    stops[i].mix(stops[i + 1], t - i as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_endpoints() {
        let p = STANDARD.price;
        assert_eq!(ramp(p, 0.0), p[0]);
        assert_eq!(ramp(p, 1.0), p[6]);
        assert_eq!(ramp(p, 2.0), p[6]);
        assert_eq!(ramp(p, f32::NAN), NODATA);
    }

    #[test]
    fn css_format() {
        assert_eq!(Rgb::hex(0x0a0b0c).css(), "#0a0b0c");
    }
}
