//! importCSV: generic importer for a portfolio described in a CSV file with a header row.
//!
//! Expected header (case-insensitive, any column order, Italian or English names):
//!   nome;isin;ticker;tipo;quantita;pmc;prezzo
//! Required: `quantita` and at least one of `isin` / `ticker` on every position row.
//! `tipo` = Stock | Bond | BondGov | Gold (also Azioni / Obbligazioni / Bond corporate / Titoli di Stato /
//! Oro / Materie prime / Commodity / ETC); empty or unknown = guessed from the name. Gold covers gold and
//! the other raw materials. BondGov = government bonds (reduced tax), a generic Bond is split by name.
//! A row with `tipo` = Cash (or Liquidità) adds its `quantita` (euro) to the cash balance.
//! Separator: `;` or `,` (auto-detected from the header). Decimals: "1.234,56" or "1234.56";
//! with the `,` separator use the dot for decimals or quote the value ("1234,56").

use crate::portfolio::{parse_num, Asset, AssetKind, Portfolio, Settings};
use std::path::Path;

#[derive(Default)]
struct Cols {
    name: Option<usize>,
    isin: Option<usize>,
    ticker: Option<usize>,
    kind: Option<usize>,
    qty: Option<usize>,
    pmc: Option<usize>,
    price: Option<usize>,
}

/// Split one CSV line, honouring double quotes ("" inside quotes = literal quote).
fn split_line(line: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn norm(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace(['à', 'á'], "a")
        .replace(['è', 'é'], "e")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn header_cols(cells: &[String]) -> Cols {
    let mut c = Cols::default();
    for (i, h) in cells.iter().enumerate() {
        match norm(h).as_str() {
            "nome" | "titolo" | "descrizione" | "name" | "strumento" => c.name = Some(i),
            "isin" => c.isin = Some(i),
            "ticker" | "simbolo" | "symbol" => c.ticker = Some(i),
            "tipo" | "type" | "classe" | "asset" | "assetclass" => c.kind = Some(i),
            "quantita" | "qta" | "quantity" | "qty" | "quote" => c.qty = Some(i),
            "pmc" | "prezzomedio" | "prezzomediodicarico" | "prezzocarico" | "costomedio" | "avgprice" => c.pmc = Some(i),
            "prezzo" | "prezzomercato" | "prezzodimercato" | "price" | "ultimoprezzo" => c.price = Some(i),
            _ => {}
        }
    }
    c
}

/// Class and government-bond flag from the `tipo` cell (None = cash row).
fn kind_of(s: &str, name: &str) -> Option<(AssetKind, bool)> {
    match norm(s).as_str() {
        "cash" | "liquidita" | "contanti" | "conto" => None,
        _ => {
            let kind = AssetKind::from_label(s).unwrap_or_else(|| AssetKind::guess(name, ""));
            // A generic "Bond" (or no type) is split by name, BondGov / Bond corporate are explicit.
            let gov = kind == AssetKind::Bond && AssetKind::bond_label(s).unwrap_or_else(|| AssetKind::guess_gov(name, ""));
            Some((kind, gov))
        }
    }
}

/// importCSV: build a fresh portfolio from a CSV with a header row (tax rates are taken from `base`).
pub fn import_csv(path: &Path, base: &Settings, fire: &crate::fire::Fire) -> Result<Portfolio, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    parse(text, base, fire)
}

fn parse(text: &str, base: &Settings, fire: &crate::fire::Fire) -> Result<Portfolio, String> {
    let mut lines = text.lines().enumerate().filter(|(_, l)| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with('#')
    });
    let (_, header) = lines.next().ok_or("Il file CSV è vuoto")?;
    let sep = if header.matches(';').count() >= header.matches(',').count() { ';' } else { ',' };
    let cols = header_cols(&split_line(header, sep));
    let qty_col = cols.qty.ok_or("Intestazione CSV senza la colonna 'quantita'")?;
    if cols.isin.is_none() && cols.ticker.is_none() {
        return Err("Intestazione CSV senza la colonna 'isin' né 'ticker'".into());
    }

    let mut assets = Vec::new();
    let mut cash: Option<f64> = None;
    for (ln, line) in lines {
        let row = split_line(line, sep);
        let get = |c: Option<usize>| c.and_then(|i| row.get(i)).map(|s| s.as_str()).unwrap_or("");
        let name = get(cols.name).to_string();
        let Some((kind, gov)) = kind_of(get(cols.kind), &name) else {
            let v = parse_num(get(Some(qty_col))).or_else(|| parse_num(get(cols.price))).unwrap_or(0.0);
            cash = Some(cash.unwrap_or(0.0) + v);
            continue;
        };
        let isin = get(cols.isin).to_uppercase();
        let ticker = get(cols.ticker).to_uppercase();
        if isin.is_empty() && ticker.is_empty() {
            return Err(format!("Riga {}: manca sia l'ISIN sia il ticker", ln + 1));
        }
        let quantity = parse_num(get(Some(qty_col))).ok_or_else(|| format!("Riga {}: quantità non valida '{}'", ln + 1, get(Some(qty_col))))?;
        if quantity == 0.0 {
            continue;
        }
        let price = parse_num(get(cols.price)).unwrap_or(0.0);
        let pmc = parse_num(get(cols.pmc)).unwrap_or(price);
        assets.push(Asset {
            name: if name.is_empty() { if isin.is_empty() { ticker.clone() } else { isin.clone() } } else { name },
            isin,
            ticker,
            kind,
            quantity,
            pmc,
            last_price: if price > 0.0 { price } else { pmc },
            prev_close: 0.0,
            currency: "EUR".into(),
            live: false,
            gov,
        });
    }

    if assets.is_empty() {
        return Err("Nessuna posizione trovata nel CSV".into());
    }
    let mut settings = base.clone();
    if let Some(c) = cash {
        settings.cash = c;
    }
    settings.last_update.clear();
    Ok(Portfolio { settings, assets, fire: fire.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semicolon_italian_numbers() {
        let csv = "nome;isin;ticker;tipo;quantita;pmc;prezzo\n\
                   ETF Mondo;IE00B4L5Y983;SWDA.MI;Stock;120;80,50;\n\
                   # commento\n\
                   ETF Bond;IE00B4WXJJ64;;Obbligazioni;1000;130,25;131,00\n\
                   Liquidità;;;Cash;12.500,00;;\n";
        let p = parse(csv, &Settings::default(), &Default::default()).unwrap();
        assert_eq!(p.assets.len(), 2);
        assert_eq!(p.assets[0].kind, AssetKind::Stock);
        assert_eq!(p.assets[0].last_price, 80.5);
        assert_eq!(p.assets[1].kind, AssetKind::Bond);
        assert_eq!(p.assets[1].quantity, 1000.0);
        assert_eq!(p.settings.cash, 12500.0);
    }

    #[test]
    fn comma_separator_and_guess() {
        let csv = "Name,ISIN,Quantity,PMC\n\"Invesco Physical Gold\",IE00B579F325,10,\"150,5\"\n";
        let p = parse(csv, &Settings::default(), &Default::default()).unwrap();
        assert_eq!(p.assets[0].kind, AssetKind::Gold);
        assert_eq!(p.assets[0].pmc, 150.5);
    }

    #[test]
    fn missing_columns() {
        assert!(parse("nome;isin\nX;IE00B4L5Y983\n", &Settings::default(), &Default::default()).is_err());
    }

    #[test]
    fn commodities() {
        let csv = "nome;isin;tipo;quantita\n\
                   Argento fisico;IE00B4NCWG09;Materie prime;100\n\
                   WisdomTree Soybeans;IE00B15K6612;;50\n\
                   Goldman Sachs;US38141G1040;;10\n";
        let p = parse(csv, &Settings::default(), &Default::default()).unwrap();
        assert_eq!(p.assets[0].kind, AssetKind::Gold);
        assert_eq!(p.assets[1].kind, AssetKind::Gold);
        assert_eq!(p.assets[2].kind, AssetKind::Stock);
    }
}
