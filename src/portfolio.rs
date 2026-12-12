//! Portfolio model and `portfolio.ini` persistence.

use std::fmt::Write as _;
use std::path::Path;

/// Whole words in an instrument name that mean gold or another raw material.
/// Uranium is left out on purpose: the UCITS uranium ETFs hold mining stocks.
const COMMODITY_WORDS: [&str; 29] = [
    "GOLD", "ORO", "SILVER", "ARGENTO", "PLATINO", "PLATINUM", "PALLADIO", "PALLADIUM", "RAME", "COPPER",
    "BRENT", "WTI", "PETROLIO", "SOIA", "MAIS", "CORN", "GRANO", "WHEAT", "CAFFE", "COFFEE", "CACAO",
    "COCOA", "COTONE", "COTTON", "ZUCCHERO", "SUGAR", "PHYSICAL", "ETC", "ETCS",
];
/// Word prefixes with the same meaning (SOYBEANS, COMMODITY, COMMODITIES...).
const COMMODITY_PREFIXES: [&str; 2] = ["COMMODIT", "SOY"];
const COMMODITY_PHRASES: [&str; 4] = ["MATERIE PRIME", "MATERIA PRIMA", "METALLI PREZIOSI", "PRECIOUS METALS"];
/// Words that make a commodity-sounding name an equity fund (miners) or a crypto product.
const NOT_COMMODITY_WORDS: [&str; 18] = [
    "MINER", "MINERS", "MINING", "MINES", "PRODUCER", "PRODUCERS", "EQUITY", "EQUITIES", "STOCKS", "AZIONI",
    "AZIONARIO", "BITCOIN", "BTC", "ETHEREUM", "ETH", "SOLANA", "XRP", "CARDANO",
];
/// Words of a Fideuram section title that mean gold or raw materials. A section such as
/// "ETF/ETC" also holds equity ETFs, so ETC and PHYSICAL do not count there.
const COMMODITY_SECTION_WORDS: [&str; 2] = ["GOLD", "ORO"];

/// Upper case without Italian accents, split into whole words.
fn upper_words(text: &str) -> (String, Vec<String>) {
    let t: String = text
        .to_uppercase()
        .chars()
        .map(|c| match c {
            'À' | 'Á' => 'A',
            'È' | 'É' => 'E',
            'Ì' | 'Í' => 'I',
            'Ò' | 'Ó' => 'O',
            'Ù' | 'Ú' => 'U',
            c => c,
        })
        .collect();
    let words = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    (t, words)
}

/// Lower case without accents, spaces or punctuation: "Materie prime" -> "materieprime".
pub fn norm_label(s: &str) -> String {
    upper_words(s).1.concat().to_lowercase()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Stock,
    Bond,
    Gold,
}

impl AssetKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AssetKind::Stock => "Stock",
            AssetKind::Bond => "Bond",
            AssetKind::Gold => "Gold",
        }
    }
    /// Asset class from a label typed by the user (CSV `tipo`, portfolio.ini `type`),
    /// None if the label is not a known class name.
    pub fn from_label(s: &str) -> Option<AssetKind> {
        if Self::bond_label(s).is_some() {
            return Some(AssetKind::Bond);
        }
        match norm_label(s).as_str() {
            "stock" | "stocks" | "azioni" | "azione" | "azionario" | "equity" => Some(AssetKind::Stock),
            "bond" | "bonds" | "obbligazione" | "obbligazioni" | "obbligazionario" | "btp" => Some(AssetKind::Bond),
            "gold" | "oro" | "etc" | "commodity" | "commodities" | "materiaprima" | "materieprime"
            | "oroematerieprime" | "oromp" => Some(AssetKind::Gold),
            _ => None,
        }
    }
    pub fn parse(s: &str) -> AssetKind {
        Self::from_label(s).unwrap_or(AssetKind::Stock)
    }
    /// Bond labels that say the tax treatment: Some(true) = government bonds (BondGov),
    /// Some(false) = corporate bonds. None for any other label, the generic "Bond" included.
    pub fn bond_label(s: &str) -> Option<bool> {
        match norm_label(s).as_str() {
            "bondgov" | "bondgovt" | "bondgovernativi" | "bondgovernativo" | "governativi" | "governativo" | "titolidistato"
            | "government" | "govt" => Some(true),
            "bondcorp" | "bondcorporate" | "corporate" | "corp" | "obbligazionisocietarie" | "societari" | "societarie" => Some(false),
            _ => None,
        }
    }
    /// Whether a bond is a government bond (12,5% tax in Italy), guessed from its name and the
    /// report section. Corporate or mixed bonds (aggregate, high yield) pay the full rate.
    pub fn guess_gov(name: &str, section: &str) -> bool {
        let (t, words) = upper_words(&format!("{name} {section}"));
        let has = |w: &str| words.iter().any(|x| x == w);
        let corporate = has("CORP")
            || has("CORPORATE")
            || has("CORPORATES")
            || has("CREDIT")
            || has("HY")
            || t.contains("HIGH YIELD")
            || words.iter().any(|w| w.starts_with("AGGREG"));
        if corporate {
            return false;
        }
        words.iter().any(|w| w.starts_with("GOV") || w.starts_with("TREASUR") || w.starts_with("SOVEREIGN"))
            || ["BTP", "BOT", "CCT", "CTZ", "BUND", "BUNDS", "OAT", "GILT", "GILTS", "TBILL", "TBILLS", "STATO", "INFLATION"]
                .iter()
                .any(|w| has(w))
            || t.contains("T-BILL")
    }
    fn is_commodity_name(name: &str) -> bool {
        let (t, words) = upper_words(name);
        if words.iter().any(|w| NOT_COMMODITY_WORDS.contains(&w.as_str()) || w.starts_with("CRYPTO")) {
            return false;
        }
        words.iter().any(|w| COMMODITY_WORDS.contains(&w.as_str()) || COMMODITY_PREFIXES.iter().any(|p| w.starts_with(p)))
            || COMMODITY_PHRASES.iter().any(|p| t.contains(p))
    }
    fn is_commodity_section(section: &str) -> bool {
        let (t, words) = upper_words(section);
        words.iter().any(|w| COMMODITY_SECTION_WORDS.contains(&w.as_str()) || w.starts_with("COMMODIT"))
            || COMMODITY_PHRASES.iter().any(|p| t.contains(p))
    }
    /// Heuristic classification from the instrument description / section.
    pub fn guess(name: &str, section: &str) -> AssetKind {
        let n = name.to_uppercase();
        let s = section.to_uppercase();
        if Self::is_commodity_name(name) || Self::is_commodity_section(section) {
            return AssetKind::Gold;
        }
        let bond_words = [
            "GOVT", "GOV ", "BOND", "BTP", "BOT ", "CCT", "TREASUR", "OBBL", "AGGREG", "CORP ", "T-BILL",
            "TBILL", "INFLATION",
        ];
        if bond_words.iter().any(|w| n.contains(w))
            || s.contains("OBBLIG")
            || s.contains("TITOLI DI STATO")
        {
            return AssetKind::Bond;
        }
        AssetKind::Stock
    }
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub isin: String,
    /// Yahoo Finance symbol (auto-resolved from ISIN if empty).
    pub ticker: String,
    pub kind: AssetKind,
    pub quantity: f64,
    /// Prezzo medio di carico
    pub pmc: f64,
    /// Last known price (from import or last Yahoo fetch).
    pub last_price: f64,
    /// Previous close (from last Yahoo fetch), 0 if unknown.
    pub prev_close: f64,
    /// Currency conversion note / currency of quote.
    pub currency: String,
    /// Price fetched live in this session (not persisted).
    pub live: bool,
    /// Government bond (BondGov): reduced tax rate. Only meaningful for `AssetKind::Bond`.
    pub gov: bool,
}

impl Asset {
    /// Type as written in portfolio.ini and shown in the interface: Stock, Bond, BondGov, Gold.
    pub fn type_key(&self) -> &'static str {
        match self.kind {
            AssetKind::Bond if self.gov => "BondGov",
            k => k.as_str(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub cash: f64,
    pub tax_stock: f64,
    /// Corporate bonds (type Bond).
    pub tax_bond: f64,
    /// Government bonds (type BondGov).
    pub tax_bond_gov: f64,
    pub tax_gold: f64,
    pub last_update: String,
    /// UI zoom factor (1.0 = 100%).
    pub zoom: f64,
    /// Dark theme (false = light).
    pub dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            cash: 0.0,
            tax_stock: 26.0,
            tax_bond: 26.0,
            tax_bond_gov: 12.5,
            tax_gold: 26.0,
            last_update: String::new(),
            zoom: 1.0,
            dark: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Portfolio {
    pub settings: Settings,
    pub assets: Vec<Asset>,
    pub fire: crate::fire::Fire,
}

impl Portfolio {
    pub fn tax_rate(&self, a: &Asset) -> f64 {
        (match a.kind {
            AssetKind::Stock => self.settings.tax_stock,
            AssetKind::Bond if a.gov => self.settings.tax_bond_gov,
            AssetKind::Bond => self.settings.tax_bond,
            AssetKind::Gold => self.settings.tax_gold,
        }) / 100.0
    }

    pub fn load(path: &Path) -> Result<Portfolio, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self::from_ini(&text))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let tmp = path.with_extension("ini.tmp");
        std::fs::write(&tmp, self.to_ini()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn from_ini(text: &str) -> Portfolio {
        let mut p = Portfolio::default();
        let mut section = String::new();
        let mut cur: Option<Asset> = None;
        // Up to 1.3 there was a single "Bond" type taxed with tax_bond (12,5%).
        let mut old_bonds = true;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                if let Some(a) = cur.take() {
                    p.assets.push(a);
                }
                section = line[1..line.len() - 1].trim().to_string();
                if section.starts_with("asset") {
                    cur = Some(Asset {
                        name: String::new(),
                        isin: String::new(),
                        ticker: String::new(),
                        kind: AssetKind::Stock,
                        quantity: 0.0,
                        pmc: 0.0,
                        last_price: 0.0,
                        prev_close: 0.0,
                        currency: String::new(),
                        live: false,
                        gov: false,
                    });
                }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
            let num = || v.replace(',', ".").parse::<f64>().unwrap_or(0.0);
            if section == "settings" {
                match k.as_str() {
                    "cash" => p.settings.cash = num(),
                    "tax_stock" => p.settings.tax_stock = num(),
                    "tax_bond" => p.settings.tax_bond = num(),
                    "tax_bond_gov" => {
                        p.settings.tax_bond_gov = num();
                        old_bonds = false;
                    }
                    "tax_gold" => p.settings.tax_gold = num(),
                    "last_update" => p.settings.last_update = v,
                    "zoom" => p.settings.zoom = num().clamp(0.5, 3.0),
                    "theme" => p.settings.dark = v.trim() != "light",
                    _ => {}
                }
            } else if section == "fire" {
                p.fire.set_ini(&k, &v);
            } else if let Some(a) = cur.as_mut() {
                match k.as_str() {
                    "name" => a.name = v,
                    "isin" => a.isin = v,
                    "ticker" => a.ticker = v,
                    "type" => {
                        a.kind = AssetKind::parse(&v);
                        a.gov = AssetKind::bond_label(&v) == Some(true);
                    }
                    "quantity" => a.quantity = num(),
                    "pmc" => a.pmc = num(),
                    "last_price" => a.last_price = num(),
                    "prev_close" => a.prev_close = num(),
                    "currency" => a.currency = v,
                    _ => {}
                }
            }
        }
        if let Some(a) = cur.take() {
            p.assets.push(a);
        }
        if old_bonds {
            // The old tax_bond was the government rate. Bonds are split by name: government
            // bonds keep the reduced rate, the others pay the full one.
            p.settings.tax_bond_gov = if text.contains("tax_bond=") { p.settings.tax_bond } else { 12.5 };
            p.settings.tax_bond = 26.0;
            for a in p.assets.iter_mut().filter(|a| a.kind == AssetKind::Bond) {
                a.gov = AssetKind::guess_gov(&a.name, "");
            }
        }
        p
    }

    pub fn to_ini(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "; Portfolio file generated by decumuloFire");
        let _ = writeln!(s, "; type = Stock | Bond (corporate) | BondGov (government) | Gold ; tax rates in percent\n");
        let _ = writeln!(s, "[settings]");
        let _ = writeln!(s, "cash={}", self.settings.cash);
        let _ = writeln!(s, "tax_stock={}", self.settings.tax_stock);
        let _ = writeln!(s, "tax_bond={}", self.settings.tax_bond);
        let _ = writeln!(s, "tax_bond_gov={}", self.settings.tax_bond_gov);
        let _ = writeln!(s, "tax_gold={}", self.settings.tax_gold);
        let _ = writeln!(s, "last_update={}", self.settings.last_update);
        let _ = writeln!(s, "zoom={}", self.settings.zoom);
        let _ = writeln!(s, "theme={}", if self.settings.dark { "dark" } else { "light" });
        self.fire.write_ini(&mut s);
        for (i, a) in self.assets.iter().enumerate() {
            let _ = writeln!(s, "\n[asset{}]", i + 1);
            let _ = writeln!(s, "name={}", a.name);
            let _ = writeln!(s, "isin={}", a.isin);
            let _ = writeln!(s, "ticker={}", a.ticker);
            let _ = writeln!(s, "type={}", a.type_key());
            let _ = writeln!(s, "quantity={}", a.quantity);
            let _ = writeln!(s, "pmc={}", a.pmc);
            let _ = writeln!(s, "last_price={}", a.last_price);
            let _ = writeln!(s, "prev_close={}", a.prev_close);
            let _ = writeln!(s, "currency={}", a.currency);
        }
        s
    }
}

/// Parse a number that may be in Italian format ("6.575,76 €", "+48,83%") or plain ("1069.0").
pub fn parse_num(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€' && *c != '%' && *c != '\u{a0}')
        .collect();
    let t = t.trim_start_matches('+');
    if t.is_empty() || t == "-" {
        return None;
    }
    let norm = if t.contains(',') {
        t.replace('.', "").replace(',', ".")
    } else {
        // "1.069" / "12.345.678" -> thousands separators only
        let parts: Vec<&str> = t.trim_start_matches('-').split('.').collect();
        if parts.len() > 2 {
            t.replace('.', "")
        } else {
            t.to_string()
        }
    };
    norm.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nums() {
        assert_eq!(parse_num("6.575,76 €"), Some(6575.76));
        assert_eq!(parse_num("+48,83%"), Some(48.83));
        assert_eq!(parse_num("1069.0"), Some(1069.0));
        assert_eq!(parse_num("40.733973"), Some(40.733973));
        assert_eq!(parse_num("-"), None);
    }
    #[test]
    fn commodities() {
        assert_eq!(AssetKind::guess("Invesco Physical Gold", ""), AssetKind::Gold);
        assert_eq!(AssetKind::guess("iShares Physical Silver", ""), AssetKind::Gold);
        assert_eq!(AssetKind::guess("WisdomTree Soybeans", ""), AssetKind::Gold);
        assert_eq!(AssetKind::guess("Lyxor Commodities", ""), AssetKind::Gold);
        assert_eq!(AssetKind::guess("Xtrackers II Eurozone Govt Bond 1C", ""), AssetKind::Bond);
        assert_eq!(AssetKind::guess("Goldman Sachs", ""), AssetKind::Stock);
        assert_eq!(AssetKind::guess("Buoni del Tesoro", ""), AssetKind::Stock);
        assert_eq!(AssetKind::parse("Materie prime"), AssetKind::Gold);
        assert_eq!(AssetKind::parse("Oro e materie prime"), AssetKind::Gold);
        assert_eq!(AssetKind::parse("ETC"), AssetKind::Gold);
        assert_eq!(AssetKind::parse("Bond"), AssetKind::Bond);
        assert_eq!(AssetKind::parse("Materia prima"), AssetKind::Gold);
        assert_eq!(AssetKind::parse("Obbligazionario"), AssetKind::Bond);
        assert_eq!(AssetKind::from_label("boh"), None);
    }
    #[test]
    fn government_bonds() {
        assert!(AssetKind::guess_gov("iShares Core Euro Govt Bond", ""));
        assert!(AssetKind::guess_gov("Xtrackers II Eurozone Government Bond", ""));
        assert!(AssetKind::guess_gov("BTP 1,5% 2029", ""));
        assert!(AssetKind::guess_gov("iShares $ Treasury Bond 7-10yr", ""));
        assert!(AssetKind::guess_gov("Lyxor Euro Inflation Linked", ""));
        assert!(AssetKind::guess_gov("Fondo XY", "TOTALE TITOLI DI STATO"));
        assert!(!AssetKind::guess_gov("iShares Core Euro Corporate Bond", ""));
        assert!(!AssetKind::guess_gov("Vanguard Global Aggregate Bond", ""));
        assert!(!AssetKind::guess_gov("iShares Euro High Yield Corp Bond", ""));
        assert!(!AssetKind::guess_gov("Intesa Sanpaolo 3% 2028", "TOTALE OBBLIGAZIONI"));
        assert_eq!(AssetKind::bond_label("BondGov"), Some(true));
        assert_eq!(AssetKind::bond_label("Bond corporate"), Some(false));
        assert_eq!(AssetKind::bond_label("Bond"), None);
        assert_eq!(AssetKind::parse("BondGov"), AssetKind::Bond);
    }
    #[test]
    fn old_ini_splits_bonds() {
        let old = "[settings]\ntax_bond=12.5\n[asset1]\nname=iShares Core Euro Govt Bond\ntype=Bond\n\
                   [asset2]\nname=iShares Core Euro Corporate Bond\ntype=Bond\n";
        let p = Portfolio::from_ini(old);
        assert!(p.assets[0].gov && !p.assets[1].gov);
        assert_eq!(p.settings.tax_bond_gov, 12.5);
        assert_eq!(p.settings.tax_bond, 26.0);
        assert!((p.tax_rate(&p.assets[0]) - 0.125).abs() < 1e-12);
        assert!((p.tax_rate(&p.assets[1]) - 0.26).abs() < 1e-12);
        // Written again, the types are explicit and no longer guessed.
        let q = Portfolio::from_ini(&p.to_ini());
        assert!(q.assets[0].gov && !q.assets[1].gov);
        let mut r = q.clone();
        r.assets[0].name = "Something".into();
        let r = Portfolio::from_ini(&r.to_ini());
        assert!(r.assets[0].gov);
    }
    #[test]
    fn commodity_look_alikes() {
        // Equity funds on miners stay stocks.
        assert_eq!(AssetKind::guess("VanEck Gold Miners UCITS ETF", ""), AssetKind::Stock);
        assert_eq!(AssetKind::guess("Global X Copper Miners UCITS ETF", ""), AssetKind::Stock);
        assert_eq!(AssetKind::guess("iShares Gold Producers UCITS ETF", ""), AssetKind::Stock);
        assert_eq!(AssetKind::guess("Global X Uranium UCITS ETF", ""), AssetKind::Stock);
        // Crypto products are not commodities.
        assert_eq!(AssetKind::guess("Invesco Physical Bitcoin", ""), AssetKind::Stock);
        assert_eq!(AssetKind::guess("WisdomTree Physical Ethereum", ""), AssetKind::Stock);
        assert_eq!(AssetKind::guess("21Shares Crypto Basket ETC", ""), AssetKind::Stock);
        // A mixed ETF/ETC section does not turn equity ETFs into commodities.
        assert_eq!(AssetKind::guess("iShares Core MSCI World", "TOTALE ETF/ETC"), AssetKind::Stock);
        assert_eq!(AssetKind::guess("Xtrackers Physical Gold ETC", "TOTALE ETF/ETC"), AssetKind::Gold);
        assert_eq!(AssetKind::guess("Fondo XY", "TOTALE MATERIE PRIME"), AssetKind::Gold);
        assert_eq!(AssetKind::guess("Fondo XY", "TOTALE ORO"), AssetKind::Gold);
    }
}
