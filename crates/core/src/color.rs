//! Scale colore delle lenti: per lo stile scuro "Civ" e per lo stile "mappa antica" su pergamena.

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
}

/// Colori delle lenti e del terreno: c'è una tavolozza normale e una per daltonici.
pub struct Palette {
    /// Prezzo: da economico a caro.
    pub price: &'static [Rgb],
    /// Epoca di costruzione, dalla classe più antica alla più recente.
    pub age: [Rgb; 9],
    /// Quota di edifici recenti: da nulla a molta.
    pub recent: &'static [Rgb],
    /// Compravendite ogni 100 abitazioni: da poche a molte.
    pub sales: &'static [Rgb],
    /// Rendimento lordo dell'affitto: da basso ad alto. Una sola tinta.
    pub rent_yield: &'static [Rgb],
    /// m² che il budget compra o affitta, per classe di superficie: da pochi a molti. Una sola tinta.
    pub budget: [Rgb; 5],
    /// Terreno sotto la nebbia, nell'ordine di [`crate::model::Relief`]: pianura, collina,
    /// montagna, alta montagna, acqua. Grigi (l'acqua grigio ardesia): sulla mappa il colore
    /// è riservato ai dati, il terreno si riconosce dall'ombreggiatura e dai simboli.
    pub terrain: [Rgb; 5],
    /// Celle abitate senza dato per la lente.
    pub nodata: Rgb,
    /// Fondo dietro la mappa: la nebbia attorno all'area sfuma verso questo colore.
    pub backdrop: Rgb,
    /// Verso cui scuriscono i versanti in ombra: nero sullo scuro, seppia sulla carta.
    pub shadow: Rgb,
    /// Colori dei confini comunali.
    pub civ: &'static [Rgb; 12],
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
    // Dal viola spento (poche) all'oro (molte).
    sales: &[Rgb::hex(0x3d2c66), Rgb::hex(0x7b3f86), Rgb::hex(0xc0517a), Rgb::hex(0xec7f58), Rgb::hex(0xf6c56f)],
    // Dal blu notte (basso) al celeste ghiaccio (alto).
    rent_yield: &[Rgb::hex(0x14284d), Rgb::hex(0x2a5596), Rgb::hex(0x4a8ccc), Rgb::hex(0x86bce8), Rgb::hex(0xcfe8fb)],
    // Dal verde bosco (pochi m²) al verde chiaro (molti).
    budget: [Rgb::hex(0x132a1b), Rgb::hex(0x2b6239), Rgb::hex(0x4f9a4f), Rgb::hex(0x93c96a), Rgb::hex(0xdcf2a6)],
    terrain: TERRAIN,
    nodata: NODATA,
    backdrop: OCEAN,
    shadow: Rgb(0, 0, 0),
    civ: &CIV_COLORS,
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
    sales: &VIRIDIS,
    rent_yield: &VIRIDIS,
    budget: VIRIDIS,
    terrain: [TERRAIN[0], TERRAIN[1], TERRAIN[2], TERRAIN[3], Rgb::hex(0x1c2630)],
    nodata: NODATA,
    backdrop: OCEAN,
    shadow: Rgb(0, 0, 0),
    civ: &CIV_COLORS,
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

/// "Mappa antica": terreno color pergamena.
const ANTICA_TERRAIN: [Rgb; 5] = [Rgb::hex(0xeadcb6), Rgb::hex(0xe1cf9f), Rgb::hex(0xd6c49b), Rgb::hex(0xe8e1cc), Rgb::hex(0xb3c4bd)];

/// Confini comunali in tinte da mappa colorata a mano.
const ANTICA_CIV: [Rgb; 12] = [
    Rgb::hex(0xa8452f),
    Rgb::hex(0x3f6a8a),
    Rgb::hex(0x5f8a3a),
    Rgb::hex(0xb5832a),
    Rgb::hex(0x7a4a86),
    Rgb::hex(0x2f7a6e),
    Rgb::hex(0x9a5a32),
    Rgb::hex(0x8a3654),
    Rgb::hex(0x4a5a94),
    Rgb::hex(0x8a7c26),
    Rgb::hex(0x4f8064),
    Rgb::hex(0xa85a64),
];

/// Sulla carta più inchiostro vuol dire di più: le rampe vanno dal chiaro allo scuro.
pub const ANTICA: Palette = Palette {
    // Dal verderame (economico) al sangue di bue (caro), con le tappe dello stile scuro.
    price: &[
        Rgb::hex(0x4e8a86),
        Rgb::hex(0x6f9a55),
        Rgb::hex(0xb0a440),
        Rgb::hex(0xd49a3c),
        Rgb::hex(0xc8692f),
        Rgb::hex(0xa33a2d),
        Rgb::hex(0x6b2343),
    ],
    // Dalla seppia (antico) al blu ardesia (recente).
    age: [
        Rgb::hex(0x6b4426),
        Rgb::hex(0x87582f),
        Rgb::hex(0xa3733c),
        Rgb::hex(0xbb924f),
        Rgb::hex(0xa7a062),
        Rgb::hex(0x7f9a70),
        Rgb::hex(0x5e8f80),
        Rgb::hex(0x4b7f8f),
        Rgb::hex(0x3d6b9a),
    ],
    // Dal verde pallido (nulla) al verde bosco (molto recente).
    recent: &[Rgb::hex(0xc4b987), Rgb::hex(0x9daa64), Rgb::hex(0x6c9450), Rgb::hex(0x3f7748), Rgb::hex(0x1f5640)],
    // Inchiostro violetto, dal rosato (poche) al violetto scuro (molte).
    sales: &[Rgb::hex(0xcfb3a6), Rgb::hex(0xb98f98), Rgb::hex(0x956a87), Rgb::hex(0x6f4670), Rgb::hex(0x4a2a56)],
    // Inchiostro blu di Prussia, dal grigio azzurro (basso) al blu scuro (alto).
    rent_yield: &[Rgb::hex(0x889eae), Rgb::hex(0x68879e), Rgb::hex(0x4a6d8c), Rgb::hex(0x2e5277), Rgb::hex(0x163759)],
    // Inchiostro verde, dal salvia (pochi m²) al verde scuro (molti).
    budget: [Rgb::hex(0x8ca275), Rgb::hex(0x6d8c5b), Rgb::hex(0x4e7546), Rgb::hex(0x335c35), Rgb::hex(0x1b4224)],
    terrain: ANTICA_TERRAIN,
    nodata: Rgb::hex(0x8f949c),
    backdrop: Rgb::hex(0xcdb78a),
    shadow: Rgb::hex(0x6b4a2a),
    civ: &ANTICA_CIV,
};

/// Rampa "cividis" (blu ardesia → paglia) attenuata: luminosità monotona, leggibile con ogni
/// discromatopsia e in tono con la pergamena.
const CIVIDIS: [Rgb; 9] = [
    Rgb::hex(0x2b3f6b),
    Rgb::hex(0x3c4a6d),
    Rgb::hex(0x4f586e),
    Rgb::hex(0x62666f),
    Rgb::hex(0x767570),
    Rgb::hex(0x8b8670),
    Rgb::hex(0xa1976b),
    Rgb::hex(0xbaab60),
    Rgb::hex(0xd6c24f),
];

/// Per daltonici sulla pergamena: le rampe vanno dalla paglia (poco) all'ardesia (molto).
pub const ANTICA_CB: Palette = Palette {
    price: &[CIVIDIS[8], CIVIDIS[7], CIVIDIS[5], CIVIDIS[4], CIVIDIS[3], CIVIDIS[1], CIVIDIS[0]],
    age: CIVIDIS,
    recent: &[CIVIDIS[8], CIVIDIS[6], CIVIDIS[4], CIVIDIS[2], CIVIDIS[0]],
    sales: &[CIVIDIS[8], CIVIDIS[6], CIVIDIS[4], CIVIDIS[2], CIVIDIS[0]],
    rent_yield: &[CIVIDIS[8], CIVIDIS[6], CIVIDIS[4], CIVIDIS[2], CIVIDIS[0]],
    budget: [CIVIDIS[8], CIVIDIS[6], CIVIDIS[4], CIVIDIS[2], CIVIDIS[0]],
    terrain: ANTICA_TERRAIN,
    nodata: Rgb::hex(0x8f949c),
    backdrop: Rgb::hex(0xcdb78a),
    shadow: Rgb::hex(0x6b4a2a),
    civ: &ANTICA_CIV,
};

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
