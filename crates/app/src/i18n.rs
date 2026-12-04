//! Testi dell'interfaccia in italiano, friulano (furlan) e inglese.
//! Ogni lingua è una [`T`] completa: un testo mancante non compila.
//! I segnaposto `{}` si riempiono in ordine con [`fill`].

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    It,
    Fur,
    En,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::It, Lang::Fur, Lang::En];

    pub fn code(self) -> &'static str {
        match self {
            Lang::It => "it",
            Lang::Fur => "fur",
            Lang::En => "en",
        }
    }

    /// Da un codice di lingua come "fur", "it-IT" o "en-GB".
    pub fn from_code(s: &str) -> Option<Lang> {
        let s = s.trim().to_ascii_lowercase();
        if s.starts_with("fur") {
            Some(Lang::Fur)
        } else if s.starts_with("it") {
            Some(Lang::It)
        } else if s.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }

    pub fn next(self) -> Lang {
        match self {
            Lang::It => Lang::Fur,
            Lang::Fur => Lang::En,
            Lang::En => Lang::It,
        }
    }

    pub fn t(self) -> &'static T {
        match self {
            Lang::It => &IT,
            Lang::Fur => &FUR,
            Lang::En => &EN,
        }
    }

    /// Nome di una terra attorno all'area per il suo codice nel dataset; per gli altri codici
    /// vale il nome italiano della fonte.
    pub fn land_name(self, code: &str) -> Option<&'static str> {
        LANDS.iter().find(|l| l.0 == code).map(|l| l.1[self as usize])
    }
}

/// Terre attorno all'area (codici di `Neighbour::code`): italiano, friulano, inglese.
const LANDS: [(&str, [&str; 3]); 5] = [
    ("AUT", ["Austria", "Austrie", "Austria"]),
    ("SVN", ["Slovenia", "Slovenie", "Slovenia"]),
    ("HRV", ["Croazia", "Cravuazie", "Croatia"]),
    ("IT05", ["Veneto", "Venit", "Veneto"]),
    ("SEA", ["Mare Adriatico", "Mâr Adriatic", "Adriatic Sea"]),
];

/// Sostituisce in ordine i segnaposto `{}` di `s` con `args`.
pub fn fill(s: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(s.len() + 24);
    let mut rest = s;
    for a in args {
        let Some(i) = rest.find("{}") else { break };
        out.push_str(&rest[..i]);
        out.push_str(a);
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// Tipologia OMI: nome breve (pulsante), nome completo e spiegazione.
pub struct Tip {
    pub code: u8,
    pub short: &'static str,
    pub name: &'static str,
    pub help: &'static str,
}

pub struct T {
    /// Nome della lingua, nella lingua stessa.
    pub name: &'static str,
    pub area: &'static str,
    pub map_label: &'static str,
    pub lenses: &'static str,
    /// Lenti (prezzo, rendimento, budget, età, nuove costruzioni, compravendite): nome breve,
    /// seguito su schermi larghi.
    pub lens: [&'static str; 6],
    pub lens_long: [&'static str; 6],
    pub lens_title: [&'static str; 6],
    /// Gruppo delle lenti dopo il separatore (censimento e compravendite).
    pub more_lenses: &'static str,
    /// Sezioni (compra, affitta) e nome del gruppo.
    pub market: &'static str,
    pub markets: [&'static str; 2],
    pub tip_label: &'static str,
    /// Tipologie OMI (abitazioni e pertinenze), per codice.
    pub tips: [Tip; 8],
    /// Titolo del gruppo delle pertinenze nel menu delle tipologie.
    pub tip_parking: &'static str,
    /// Cursore del budget: nome, importo per la compravendita (€) e per l'affitto (€ al mese).
    pub budget: &'static str,
    pub budget_money: [&'static str; 2],
    /// Linea del tempo: semestri OMI o anni, secondo la lente.
    pub sem: &'static str,
    pub sem_prev: &'static str,
    pub sem_next: &'static str,
    pub info: &'static str,
    pub keys: &'static str,
    pub cvd: &'static str,
    /// Pulsante dello stile "mappa antica".
    pub theme: &'static str,
    pub lang: &'static str,
    pub search_ph: &'static str,
    pub search: &'static str,
    pub close: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub zoom_home: &'static str,
    /// Pulsante del telefono che nasconde barra e linea del tempo.
    pub map_only: &'static str,
    pub minimap: &'static str,
    pub legend: &'static str,
    pub disclaimer: &'static str,
    pub data: &'static str,
    pub boot_error: &'static str,

    pub omi_range: &'static str,
    pub omi_none: &'static str,
    pub omi_new: &'static str,
    pub omi_new_title: &'static str,

    pub comune_of: &'static str,
    pub comune: &'static str,
    pub hex_sub: &'static str,
    pub inhabited: &'static str,
    pub uninhabited: &'static str,
    /// Terreno, nell'ordine di `Relief`.
    pub relief: [&'static str; 5],
    pub asl: &'static str,
    pub price_range: &'static str,
    pub stato: &'static str,
    pub stati: [&'static str; 3],
    pub rent: &'static str,
    pub rent_range: &'static str,
    pub per_month: &'static str,
    pub buy_line: &'static str,
    pub no_rent_quote: &'static str,
    pub coverage: &'static str,
    pub no_quote: &'static str,
    pub last_data: &'static str,
    /// Riga del box nel pannello: nome, minimo, massimo; poi l'affitto, se c'è.
    pub garage: &'static str,
    pub garage_rent: &'static str,
    /// Lente rendimento: anni di affitto per pagare il prezzo, i due valori, dato mancante.
    pub years_to_buy: &'static str,
    pub yield_prices: &'static str,
    pub no_yield: &'static str,
    /// Lente budget: m² (minimo, massimo) con il budget `{}`, quotazione usata (valore, unità).
    pub budget_range: &'static str,
    pub budget_value: &'static str,
    /// Avviso sotto il valore quando l'OMI lo ripete da anni; `{}` è l'anno dell'ultima revisione.
    pub stale: &'static str,
    pub or_earlier: &'static str,
    pub omi_zones: &'static str,
    /// Fasce OMI B, C, D, E, R.
    pub fasce: [&'static str; 5],
    pub zone: &'static str,
    pub trend: &'static str,
    pub chart_label: &'static str,
    pub trend_rent: &'static str,
    pub chart_empty: &'static str,
    pub age_title: &'static str,
    pub census11: &'static str,
    pub median_age: &'static str,
    pub age_long: [&'static str; 9],
    pub no_buildings_2011: &'static str,
    pub stock: &'static str,
    /// Edifici 2021, abitazioni 2021, residenti 2021, dopo il 2000, prima del 1971, stato, crescita.
    pub kv: [&'static str; 7],
    pub growth_note: &'static str,
    pub no_buildings: &'static str,
    /// Volumi di compravendita: titolo, (compravendite nell'anno `{}`, in % delle abitazioni),
    /// grafico, nota e assenza di dati (catasto tavolare).
    pub sales_title: &'static str,
    pub sales_kv: [&'static str; 2],
    pub sales_chart: &'static str,
    pub sales_note: &'static str,
    pub sales_none: &'static str,
    pub panel_sources: &'static str,

    pub leg_price: &'static str,
    pub leg_rent: &'static str,
    pub leg_age: &'static str,
    pub leg_age_sub: &'static str,
    pub leg_recent: &'static str,
    pub leg_recent_sub: &'static str,
    pub leg_sales: &'static str,
    /// `{}` è l'anno.
    pub leg_sales_sub: &'static str,
    pub leg_sales_help: &'static str,
    pub leg_yield: &'static str,
    pub leg_yield_help: &'static str,
    /// `{}` è il budget; per compravendita e affitto.
    pub leg_budget: [&'static str; 2],
    pub leg_budget_help: &'static str,
    pub leg_nodata: &'static str,
    pub leg_note: &'static str,

    pub built_on: &'static str,
    pub license: &'static str,
    /// Bandiere sui banner: titolo, fonti del disegno, autori e licenze (HTML con link).
    pub flags_src: &'static str,
    pub flags_basis: &'static str,
    pub flags_art: &'static str,

    pub s_capoluogo: &'static str,
    pub s_locality: &'static str,
    pub s_zone: &'static str,

    /// Scorciatoie da tastiera: (tasti, azione).
    pub key_list: [(&'static str, &'static str); 17],
}

impl T {
    pub fn tip(&self, code: u8) -> Option<&Tip> {
        self.tips.iter().find(|t| t.code == code)
    }

    pub fn fascia(&self, f: &str) -> &'static str {
        match f {
            "B" => self.fasce[0],
            "C" => self.fasce[1],
            "D" => self.fasce[2],
            "E" => self.fasce[3],
            "R" => self.fasce[4],
            _ => self.zone,
        }
    }
}

pub static IT: T = T {
    name: "Italiano",
    area: "Friuli Venezia Giulia",
    map_label: "Mappa esagonale del Friuli Venezia Giulia: frecce per spostarsi, Invio per aprire l'esagono al centro, ? per le scorciatoie",
    lenses: "Lenti",
    lens: ["Prezzo", "Budget", "Rendimento", "Età", "Nuove", "Volumi"],
    lens_long: [" €/m²", " in m²", " lordo", " edifici", " costruzioni", " di compravendita"],
    lens_title: ["Prezzo al metro quadro", "Quanti m² con il tuo budget", "Rendimento lordo dell'affitto", "Epoca degli edifici", "Edilizia recente", "Volumi di compravendita"],
    more_lenses: "Rendimento, edifici e compravendite",
    market: "Compra o affitta",
    markets: ["Compra", "Affitta"],
    tip_label: "Tipologia",
    tips: [
        Tip { code: 20, short: "Civili", name: "Abitazioni civili", help: "finiture medie, le più diffuse (cat. A/2)" },
        Tip { code: 21, short: "Economiche", name: "Abitazioni di tipo economico", help: "finiture e impianti semplici (A/3)" },
        Tip { code: 1, short: "Ville", name: "Ville e villini", help: "case indipendenti con giardino (A/7, A/8)" },
        Tip { code: 19, short: "Signorili", name: "Abitazioni signorili", help: "finiture di pregio (A/1)" },
        Tip { code: 22, short: "Tipiche", name: "Abitazioni tipiche dei luoghi", help: "case rurali o tradizionali (A/11)" },
        Tip { code: 13, short: "Box", name: "Box auto", help: "garage chiuso di pertinenza (C/6)" },
        Tip { code: 14, short: "Posti coperti", name: "Posti auto coperti", help: "sotto una tettoia o in un'autorimessa comune" },
        Tip { code: 15, short: "Posti scoperti", name: "Posti auto scoperti", help: "all'aperto, in cortile o in un parcheggio privato" },
    ],
    tip_parking: "Garage e posti auto",
    budget: "Budget",
    budget_money: ["{} €", "{} € al mese"],
    sem: "Periodo",
    sem_prev: "Periodo precedente",
    sem_next: "Periodo successivo",
    info: "Fonti",
    keys: "Scorciatoie da tastiera",
    cvd: "Colori per daltonici",
    theme: "Mappa antica",
    lang: "Lingua",
    search_ph: "Cerca comune, frazione o zona OMI…  ( / )",
    search: "Cerca",
    close: "Chiudi",
    zoom_in: "Avvicina",
    zoom_out: "Allontana",
    zoom_home: "Vista iniziale",
    map_only: "Solo la mappa",
    minimap: "Minimappa: dove sei nella regione (tocca o trascina per spostarti)",
    legend: "Legenda",
    disclaimer: "⚠ Esperimento non ufficiale, dati indicativi: verifica sempre i dati ufficiali prima di decidere.",
    data: "Dati:",
    boot_error: "Impossibile avviare la mappa: {}",

    omi_range: "OMI {}–{}",
    omi_none: "OMI: nessun dato",
    omi_new: " · nuovo {}",
    omi_new_title: "L'Agenzia ha pubblicato le quotazioni fino al {}: vedi «i» per aggiornare i dati",

    comune_of: "Comune di {}",
    comune: "Comune",
    hex_sub: "Esagono di {} m · {} km²",
    inhabited: "abitato",
    uninhabited: "senza edifici residenziali",
    relief: ["pianura", "collina", "montagna", "alta montagna", "acqua"],
    asl: "m s.l.m.",
    price_range: "da {} a {} €/m²",
    stato: "stato {}",
    stati: ["normale", "ottimo", "scadente"],
    rent: "Affitto {} €/m² al mese · rendimento lordo ≈ {}",
    rent_range: "da {} a {} €/m² al mese",
    per_month: "€/m² al mese",
    buy_line: "Acquisto {} €/m² · rendimento lordo ≈ {}",
    no_rent_quote: "Nessun affitto OMI per «{}» nel {}",
    coverage: "Quotazione presente per il {} dell'esagono.",
    no_quote: "Nessuna quotazione OMI per «{}» nel {}",
    last_data: " · ultimo dato {}",
    garage: "{}: {}–{} €/m²",
    garage_rent: " · affitto {} €/m² al mese",
    years_to_buy: "≈ {} anni di affitto per pagare il prezzo",
    yield_prices: "Compra {} €/m² · affitta {} €/m² al mese",
    no_yield: "Servono sia il prezzo sia l'affitto OMI per «{}» nel {}",
    budget_range: "da {} a {} m² con {}",
    budget_value: "Quotazione media qui: {} {}",
    stale: "Dato non recente: l'OMI ripete lo stesso valore dal {}. Il mercato di oggi può essere diverso.",
    or_earlier: "{} o prima",
    omi_zones: "Zone OMI",
    fasce: ["Centrale", "Semicentrale", "Periferica", "Suburbana", "Extraurbana"],
    zone: "Zona",
    trend: "Andamento €/m²",
    chart_label: "Andamento del prezzo al metro quadro",
    trend_rent: "Andamento affitto €/m² al mese",
    chart_empty: "Nessuna quotazione per questa tipologia.",
    age_title: "Epoca degli edifici",
    census11: "Censimento 2011",
    median_age: "Epoca mediana",
    age_long: ["prima del 1919", "1919–1945", "1946–1960", "1961–1970", "1971–1980", "1981–1990", "1991–2000", "2001–2005", "dopo il 2005"],
    no_buildings_2011: "Nessun edificio residenziale censito nel 2011.",
    stock: "Patrimonio edilizio",
    kv: [
        "Edifici residenziali 2021",
        "Abitazioni 2021",
        "Residenti 2021",
        "Costruiti dopo il 2000",
        "Costruiti prima del 1971",
        "Stato ottimo o buono (2011)",
        "Crescita edifici 2011→21 vs media regionale*",
    ],
    growth_note: "* Stima: i due censimenti contano gli edifici con criteri diversi; il valore è normalizzato sulla media regionale.",
    no_buildings: "Nessun edificio residenziale censito in quest'area (nebbia di guerra).",
    sales_title: "Compravendite di abitazioni",
    sales_kv: ["Compravendite {}", "In % delle abitazioni"],
    sales_chart: "Compravendite di abitazioni per anno",
    sales_note: "NTN, numero di transazioni normalizzate: ogni vendita conta per la quota di proprietà ceduta. Dato del comune, uguale su tutti i suoi esagoni; abitazioni dal Censimento 2021.",
    sales_none: "Nessun dato: nel catasto tavolare (Trieste, Gorizia e parte della provincia di Udine) l'OMI non conta le compravendite.",
    panel_sources: "Fonti: Agenzia delle Entrate – OMI · ISTAT, Censimenti 2011 e 2021 · © OpenStreetMap contributors · terreno: Copernicus DEM, ESA WorldCover",

    leg_price: "Prezzo medio €/m²",
    leg_rent: "Affitto medio €/m² al mese",
    leg_age: "Epoca di costruzione mediana",
    leg_age_sub: "edifici residenziali · Censimento 2011",
    leg_recent: "Edifici costruiti dopo il 2000",
    leg_recent_sub: "quota sul totale · Censimento 2011",
    leg_sales: "Compravendite di abitazioni",
    leg_sales_sub: "in % delle abitazioni del comune · {}",
    leg_sales_help: "TS, GO e parte di UD: catasto tavolare, senza dati",
    leg_yield: "Rendimento lordo dell'affitto",
    leg_yield_help: "affitto di un anno ÷ prezzo: alto, comprare conviene; basso, affittare costa poco",
    leg_budget: ["Quanti m² compri con {}", "Quanti m² affitti con {}"],
    leg_budget_help: "superficie = budget ÷ quotazione media; cambia il budget col cursore in alto",
    leg_nodata: "abitato, senza dato",
    leg_note: "terreno = senza edifici residenziali · fuori regione: nebbia",

    built_on: "Dataset generato il {}.",
    license: "licenza",
    flags_src: "Bandiere di Udine, Trieste, Gorizia e Pordenone",
    flags_basis: "Statuto del Comune di Udine, art. 3 · Centro Italiano Studi Vessillologici, «Vexilla Italica» 1977",
    flags_art: "Disegni: Udine e Pordenone di Cumbinin; Trieste dallo <a href=\"https://commons.wikimedia.org/wiki/File:Trieste-Stemma.svg\" target=\"_blank\" rel=\"noopener\">stemma</a> di Neq00 (CC0) e SajoR (CC BY-SA 2.5); Gorizia dalla <a href=\"https://commons.wikimedia.org/wiki/File:Flag_of_Gorizia.svg\" target=\"_blank\" rel=\"noopener\">bandiera</a> di Ddurbmonnejg e MostEpic (CC BY-SA 4.0), Wikimedia Commons. Ritagli a cerchio: <a href=\"https://creativecommons.org/licenses/by-sa/4.0/\" target=\"_blank\" rel=\"noopener\">CC BY-SA 4.0</a>.",

    s_capoluogo: "Capoluogo",
    s_locality: "Località · {}",
    s_zone: "{} · zona {}",

    key_list: [
        ("Tab · Maiusc+Tab", "passa da un comando all'altro"),
        ("← → ↑ ↓", "sposta la mappa (con Maiusc più veloce)"),
        ("Invio · Spazio", "apri l'esagono sotto il mirino al centro"),
        ("+ · −", "avvicina · allontana"),
        ("0 · H", "vista iniziale"),
        ("1 … 6", "lenti: prezzo, budget, rendimento, età, nuove costruzioni, compravendite"),
        ("[ · ,", "periodo precedente"),
        ("] · .", "periodo successivo"),
        ("T", "tipologia successiva"),
        ("M", "compra · affitta"),
        ("/", "cerca"),
        ("C", "colori per daltonici"),
        ("P", "stile: mappa antica o scuro"),
        ("L", "lingua: italiano, furlan, English"),
        ("I", "fonti"),
        ("?", "questo elenco"),
        ("Esc", "chiudi pannello, elenco o finestra"),
    ],
};

pub static FUR: T = T {
    name: "Furlan",
    area: "Friûl-Vignesie Julie",
    map_label: "Mape a esagons dal Friûl-Vignesie Julie: frecis par movisi, Invio par vierzi l'esagon tal mieç, ? pes scurtis",
    lenses: "Lints",
    lens: ["Presit", "Budget", "Rindiment", "Etât", "Gnovis", "Volums"],
    lens_long: [" €/m²", " in m²", " lort", " dai edificis", " costruzions", " di compravendite"],
    lens_title: ["Presit al metri cuadri", "Trops m² cul to budget", "Rindiment lort dal fit", "Epoche dai edificis", "Edilizie resinte", "Volums di compravendite"],
    more_lenses: "Rindiment, edificis e compravenditis",
    market: "Comprâ o fitâ",
    markets: ["Comprâ", "Fitâ"],
    tip_label: "Tipologjie",
    tips: [
        Tip { code: 20, short: "Civîls", name: "Abitazions civîls", help: "finiduris medis, lis plui difusis (cat. A/2)" },
        Tip { code: 21, short: "Economichis", name: "Abitazions di gjenar economic", help: "finiduris e implants sempliçs (A/3)" },
        Tip { code: 1, short: "Vilis", name: "Vilis e vilins", help: "cjasis indipendentis cun zardin (A/7, A/8)" },
        Tip { code: 19, short: "Siorilis", name: "Abitazions siorilis", help: "finiduris di pregji (A/1)" },
        Tip { code: 22, short: "Tipichis", name: "Abitazions tipichis dal lûc", help: "cjasis rurâls o tradizionâls (A/11)" },
        Tip { code: 13, short: "Box", name: "Box pe machine", help: "garage sierât de cjase (C/6)" },
        Tip { code: 14, short: "Puescj cuvierts", name: "Puescj machine cuvierts", help: "sot di une tetoie o intun garage comun" },
        Tip { code: 15, short: "Puescj discuvierts", name: "Puescj machine discuvierts", help: "a l'aviert, te cort o intun parcheç privât" },
    ],
    tip_parking: "Garage e puescj machine",
    budget: "Budget",
    budget_money: ["{} €", "{} € al mês"],
    sem: "Periodi",
    sem_prev: "Periodi precedent",
    sem_next: "Periodi sucessîf",
    info: "Fonts",
    keys: "Scurtis di tastiere",
    cvd: "Colôrs pai daltonics",
    theme: "Mape antighe",
    lang: "Lenghe",
    search_ph: "Cîr comun, frazion o zone OMI…  ( / )",
    search: "Cîr",
    close: "Siere",
    zoom_in: "Ingrandìs",
    zoom_out: "Impiçulìs",
    zoom_home: "Viodude iniziâl",
    map_only: "Dome la mape",
    minimap: "Mape piçule: dulà che tu sês te regjon (tocje o strissine par movi la mape)",
    legend: "Leiende",
    disclaimer: "⚠ Esperiment no uficiâl, dâts indicatîfs: controle simpri i dâts uficiâi prime di decidi.",
    data: "Dâts:",
    boot_error: "No si rive a fâ partî la mape: {}",

    omi_range: "OMI {}–{}",
    omi_none: "OMI: nissun dât",
    omi_new: " · gnûf {}",
    omi_new_title: "L'Agjenzie e à publicât lis cuotazions fin al {}: viôt «i» par inzornâ i dâts",

    comune_of: "Comun di {}",
    comune: "Comun",
    hex_sub: "Esagon di {} m · {} km²",
    inhabited: "abitât",
    uninhabited: "cence edificis residenziâi",
    relief: ["planure", "culine", "mont", "alte mont", "aghe"],
    asl: "m sul mâr",
    price_range: "di {} a {} €/m²",
    stato: "stât {}",
    stati: ["normâl", "otim", "scjars"],
    rent: "Fit {} €/m² al mês · rindiment lort ≈ {}",
    rent_range: "di {} a {} €/m² al mês",
    per_month: "€/m² al mês",
    buy_line: "Compre {} €/m² · rindiment lort ≈ {}",
    no_rent_quote: "Nissun fit OMI par «{}» tal {}",
    coverage: "Cuotazion presinte pal {} dal esagon.",
    no_quote: "Nissune cuotazion OMI par «{}» tal {}",
    last_data: " · ultin dât {}",
    garage: "{}: {}–{} €/m²",
    garage_rent: " · fit {} €/m² al mês",
    years_to_buy: "≈ {} agns di fit par paiâ il presit",
    yield_prices: "Comprâ {} €/m² · fitâ {} €/m² al mês",
    no_yield: "A coventin sedi il presit sedi il fit OMI par «{}» tal {}",
    budget_range: "di {} a {} m² cun {}",
    budget_value: "Cuotazion medie achì: {} {}",
    stale: "Dât no resint: l'OMI al ripet il stes valôr dal {}. Il marcjât di vuê al pues jessi diferent.",
    or_earlier: "{} o prime",
    omi_zones: "Zonis OMI",
    fasce: ["Centrâl", "Semicentrâl", "Periferiche", "Suburbane", "Estraurbane"],
    zone: "Zone",
    trend: "Andament €/m²",
    chart_label: "Andament dal presit al metri cuadri",
    trend_rent: "Andament dal fit €/m² al mês",
    chart_empty: "Nissune cuotazion par cheste tipologjie.",
    age_title: "Epoche dai edificis",
    census11: "Censiment dal 2011",
    median_age: "Epoche mediane",
    age_long: ["prime dal 1919", "1919–1945", "1946–1960", "1961–1970", "1971–1980", "1981–1990", "1991–2000", "2001–2005", "dopo dal 2005"],
    no_buildings_2011: "Nissun edifici residenziâl censît tal 2011.",
    stock: "Patrimoni edilizi",
    kv: [
        "Edificis residenziâi 2021",
        "Abitazions 2021",
        "Residents 2021",
        "Costruîts dopo dal 2000",
        "Costruîts prime dal 1971",
        "Stât otim o bon (2011)",
        "Cressite dai edificis 2011→21 rispiet ae medie regjonâl*",
    ],
    growth_note: "* Stime: i doi censiments a contin i edificis cun criteris diferents; il valôr al è normalizât su la medie regjonâl.",
    no_buildings: "Nissun edifici residenziâl censît in cheste aree (fumate di vuere).",
    sales_title: "Compravenditis di abitazions",
    sales_kv: ["Compravenditis {}", "In % des abitazions"],
    sales_chart: "Compravenditis di abitazions par an",
    sales_note: "NTN, numar di transazions normalizadis: ogni vendite e conte pe cuote di proprietât vendude. Dât dal comun, compagn su ducj i siei esagons; abitazions dal Censiment dal 2021.",
    sales_none: "Nissun dât: tal catast tavolâr (Triest, Gurize e part de provincie di Udin) l'OMI no al conte lis compravenditis.",
    panel_sources: "Fonts: Agenzia delle Entrate – OMI · ISTAT, censiments dal 2011 e dal 2021 · © OpenStreetMap contributors (ancje i nons furlans) · teren: Copernicus DEM, ESA WorldCover",

    leg_price: "Presit medi €/m²",
    leg_rent: "Fit medi €/m² al mês",
    leg_age: "Epoche di costruzion mediane",
    leg_age_sub: "edificis residenziâi · Censiment dal 2011",
    leg_recent: "Edificis costruîts dopo dal 2000",
    leg_recent_sub: "part sul totâl · Censiment dal 2011",
    leg_sales: "Compravenditis di abitazions",
    leg_sales_sub: "in % des abitazions dal comun · {}",
    leg_sales_help: "TS, GO e part di UD: catast tavolâr, cence dâts",
    leg_yield: "Rindiment lort dal fit",
    leg_yield_help: "fit di un an ÷ presit: alt, comprâ al conven; bas, fitâ al coste pôc",
    leg_budget: ["Trops m² che tu compris cun {}", "Trops m² che tu fitis cun {}"],
    leg_budget_help: "superficie = budget ÷ cuotazion medie; cambie il budget cul cursôr in alt",
    leg_nodata: "abitât, cence dâts",
    leg_note: "teren = cence edificis residenziâi · fûr de regjon: fumate",

    built_on: "Dâts preparâts ai {}.",
    license: "licence",
    flags_src: "Bandieris di Udin, Triest, Gurize e Pordenon",
    flags_basis: "Statût dal Comun di Udin, art. 3 · Centro Italiano Studi Vessillologici, «Vexilla Italica» 1977",
    flags_art: "Dissens: Udin e Pordenon di Cumbinin; Triest de <a href=\"https://commons.wikimedia.org/wiki/File:Trieste-Stemma.svg\" target=\"_blank\" rel=\"noopener\">steme</a> di Neq00 (CC0) e SajoR (CC BY-SA 2.5); Gurize de <a href=\"https://commons.wikimedia.org/wiki/File:Flag_of_Gorizia.svg\" target=\"_blank\" rel=\"noopener\">bandiere</a> di Ddurbmonnejg e MostEpic (CC BY-SA 4.0), Wikimedia Commons. Ritais a cercli: <a href=\"https://creativecommons.org/licenses/by-sa/4.0/\" target=\"_blank\" rel=\"noopener\">CC BY-SA 4.0</a>.",

    s_capoluogo: "Capolûc",
    s_locality: "Localitât · {}",
    s_zone: "{} · zone {}",

    key_list: [
        ("Tab · Maiusc+Tab", "passe di un comant a chel altri"),
        ("← → ↑ ↓", "môf la mape (cun Maiusc plui svelt)"),
        ("Invio · Spazi", "vierç l'esagon sot de mire tal mieç"),
        ("+ · −", "ingrandìs · impiçulìs"),
        ("0 · H", "viodude iniziâl"),
        ("1 … 6", "lints: presit, budget, rindiment, etât, gnovis costruzions, compravenditis"),
        ("[ · ,", "periodi precedent"),
        ("] · .", "periodi sucessîf"),
        ("T", "tipologjie sucessive"),
        ("M", "comprâ · fitâ"),
        ("/", "cîr"),
        ("C", "colôrs pai daltonics"),
        ("P", "stîl: mape antighe o scûr"),
        ("L", "lenghe: italiano, furlan, English"),
        ("I", "fonts"),
        ("?", "cheste liste"),
        ("Esc", "siere il panel, la liste o il barcon"),
    ],
};

pub static EN: T = T {
    name: "English",
    area: "Friuli Venezia Giulia",
    map_label: "Hexagon map of Friuli Venezia Giulia: arrow keys to move, Enter to open the centre hexagon, ? for shortcuts",
    lenses: "Lenses",
    lens: ["Price", "Budget", "Yield", "Age", "New", "Sales"],
    lens_long: [" €/m²", " in m²", " gross", " of buildings", " buildings", " volume"],
    lens_title: ["Price per square metre", "How many m² your budget gets", "Gross rental yield", "Age of buildings", "Recent construction", "Sales volume"],
    more_lenses: "Yield, buildings and sales",
    market: "Buy or rent",
    markets: ["Buy", "Rent"],
    tip_label: "Property type",
    tips: [
        Tip { code: 20, short: "Standard", name: "Standard homes", help: "average finish, the most common (cat. A/2)" },
        Tip { code: 21, short: "Economy", name: "Economy homes", help: "basic finish and fittings (A/3)" },
        Tip { code: 1, short: "Villas", name: "Villas and detached houses", help: "detached houses with a garden (A/7, A/8)" },
        Tip { code: 19, short: "Luxury", name: "Luxury homes", help: "high-end finish (A/1)" },
        Tip { code: 22, short: "Traditional", name: "Traditional local homes", help: "rural or traditional houses (A/11)" },
        Tip { code: 13, short: "Garages", name: "Lock-up garages", help: "private closed garage (C/6)" },
        Tip { code: 14, short: "Covered spaces", name: "Covered parking spaces", help: "under a canopy or in a shared garage" },
        Tip { code: 15, short: "Open spaces", name: "Open parking spaces", help: "outdoors, in a courtyard or private car park" },
    ],
    tip_parking: "Garages and parking",
    budget: "Budget",
    budget_money: ["€{}", "€{} per month"],
    sem: "Period",
    sem_prev: "Previous period",
    sem_next: "Next period",
    info: "Sources",
    keys: "Keyboard shortcuts",
    cvd: "Colour-blind palette",
    theme: "Old map",
    lang: "Language",
    search_ph: "Search municipality, village or OMI zone…  ( / )",
    search: "Search",
    close: "Close",
    zoom_in: "Zoom in",
    zoom_out: "Zoom out",
    zoom_home: "Home view",
    map_only: "Map only",
    minimap: "Minimap: where you are in the region (tap or drag to move)",
    legend: "Legend",
    disclaimer: "⚠ Unofficial experiment, indicative figures: always check the official data before deciding.",
    data: "Data:",
    boot_error: "The map could not start: {}",

    omi_range: "OMI {}–{}",
    omi_none: "OMI: no data",
    omi_new: " · new {}",
    omi_new_title: "The Agenzia has published prices up to {}: see “i” to update the data",

    comune_of: "Municipality of {}",
    comune: "Municipality",
    hex_sub: "{} m hexagon · {} km²",
    inhabited: "inhabited",
    uninhabited: "no residential buildings",
    relief: ["plain", "hills", "mountains", "high mountains", "water"],
    asl: "m a.s.l.",
    price_range: "from {} to {} €/m²",
    stato: "{} condition",
    stati: ["normal", "excellent", "poor"],
    rent: "Rent {} €/m² per month · gross yield ≈ {}",
    rent_range: "from {} to {} €/m² per month",
    per_month: "€/m² per month",
    buy_line: "Purchase {} €/m² · gross yield ≈ {}",
    no_rent_quote: "No OMI rent for “{}” in {}",
    coverage: "Prices cover {} of the hexagon.",
    no_quote: "No OMI price for “{}” in {}",
    last_data: " · latest data {}",
    garage: "{}: {}–{} €/m²",
    garage_rent: " · rent {} €/m² per month",
    years_to_buy: "≈ {} years of rent to pay the price",
    yield_prices: "Buy {} €/m² · rent {} €/m² per month",
    no_yield: "Needs both the OMI price and rent for “{}” in {}",
    budget_range: "{} to {} m² with {}",
    budget_value: "Average OMI value here: {} {}",
    stale: "Not a recent figure: OMI has repeated the same value since {}. Today's market may differ.",
    or_earlier: "{} or earlier",
    omi_zones: "OMI zones",
    fasce: ["Central", "Semi-central", "Outskirts", "Suburban", "Rural"],
    zone: "Zone",
    trend: "Price trend €/m²",
    chart_label: "Price per square metre over time",
    trend_rent: "Rent trend €/m² per month",
    chart_empty: "No prices for this property type.",
    age_title: "Age of buildings",
    census11: "2011 census",
    median_age: "Median period",
    age_long: ["before 1919", "1919–1945", "1946–1960", "1961–1970", "1971–1980", "1981–1990", "1991–2000", "2001–2005", "after 2005"],
    no_buildings_2011: "No residential buildings recorded in 2011.",
    stock: "Housing stock",
    kv: [
        "Residential buildings 2021",
        "Dwellings 2021",
        "Residents 2021",
        "Built after 2000",
        "Built before 1971",
        "Excellent or good condition (2011)",
        "Building growth 2011→21 vs regional average*",
    ],
    growth_note: "* Estimate: the two censuses count buildings differently; the value is normalised to the regional average.",
    no_buildings: "No residential buildings recorded here (fog of war).",
    sales_title: "Home sales",
    sales_kv: ["Sales in {}", "As % of homes"],
    sales_chart: "Home sales per year",
    sales_note: "NTN, normalised number of transactions: each sale counts for the share of the property sold. One figure per municipality, the same on all its hexagons; homes from the 2021 census.",
    sales_none: "No data: in the land-register (tavolare) areas, Trieste, Gorizia and part of the province of Udine, the OMI does not count sales.",
    panel_sources: "Sources: Agenzia delle Entrate – OMI · ISTAT, 2011 and 2021 censuses · © OpenStreetMap contributors · terrain: Copernicus DEM, ESA WorldCover",

    leg_price: "Average price €/m²",
    leg_rent: "Average rent €/m² per month",
    leg_age: "Median construction period",
    leg_age_sub: "residential buildings · 2011 census",
    leg_recent: "Buildings built after 2000",
    leg_recent_sub: "share of total · 2011 census",
    leg_sales: "Home sales",
    leg_sales_sub: "as % of the municipality's homes · {}",
    leg_sales_help: "TS, GO and part of UD: land register (tavolare), no data",
    leg_yield: "Gross rental yield",
    leg_yield_help: "a year's rent ÷ price: high, buying pays off; low, renting is cheap",
    leg_budget: ["How many m² {} buys", "How many m² {} rents"],
    leg_budget_help: "area = budget ÷ average OMI value; change the budget with the slider at the top",
    leg_nodata: "inhabited, no data",
    leg_note: "terrain = no residential buildings · outside the region: fog",

    built_on: "Dataset built on {}.",
    license: "licence",
    flags_src: "Flags of Udine, Trieste, Gorizia and Pordenone",
    flags_basis: "Statute of the Comune of Udine, art. 3 · Centro Italiano Studi Vessillologici, «Vexilla Italica» 1977",
    flags_art: "Drawings: Udine and Pordenone by Cumbinin; Trieste from the <a href=\"https://commons.wikimedia.org/wiki/File:Trieste-Stemma.svg\" target=\"_blank\" rel=\"noopener\">coat of arms</a> by Neq00 (CC0) and SajoR (CC BY-SA 2.5); Gorizia from the <a href=\"https://commons.wikimedia.org/wiki/File:Flag_of_Gorizia.svg\" target=\"_blank\" rel=\"noopener\">flag</a> by Ddurbmonnejg and MostEpic (CC BY-SA 4.0), Wikimedia Commons. Circle crops: <a href=\"https://creativecommons.org/licenses/by-sa/4.0/\" target=\"_blank\" rel=\"noopener\">CC BY-SA 4.0</a>.",

    s_capoluogo: "Main town",
    s_locality: "Locality · {}",
    s_zone: "{} · zone {}",

    key_list: [
        ("Tab · Shift+Tab", "move between controls"),
        ("← → ↑ ↓", "move the map (faster with Shift)"),
        ("Enter · Space", "open the hexagon under the centre crosshair"),
        ("+ · −", "zoom in · out"),
        ("0 · H", "home view"),
        ("1 … 6", "lenses: price, budget, yield, age, new buildings, sales"),
        ("[ · ,", "previous period"),
        ("] · .", "next period"),
        ("T", "next property type"),
        ("M", "buy · rent"),
        ("/", "search"),
        ("C", "colour-blind palette"),
        ("P", "style: old map or dark"),
        ("L", "language: italiano, furlan, English"),
        ("I", "sources"),
        ("?", "this list"),
        ("Esc", "close panel, list or dialog"),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_placeholders() {
        assert_eq!(fill("da {} a {} €/m²", &["800", "1.000"]), "da 800 a 1.000 €/m²");
        assert_eq!(fill("{} · zona {}", &["Sacile"]), "Sacile · zona {}");
        assert_eq!(fill("senza", &["x"]), "senza");
    }

    #[test]
    fn codes_and_tips() {
        assert_eq!(Lang::from_code("it-IT"), Some(Lang::It));
        assert_eq!(Lang::from_code("fur"), Some(Lang::Fur));
        assert_eq!(Lang::from_code("en-GB"), Some(Lang::En));
        assert_eq!(Lang::from_code("de"), None);
        for l in Lang::ALL {
            let t = l.t();
            for code in [20, 21, 1, 19, 22, 13, 14, 15] {
                assert!(t.tip(code).is_some(), "{}: tipologia {code}", t.name);
            }
            assert_eq!(Lang::from_code(l.code()), Some(l));
        }
    }
}
