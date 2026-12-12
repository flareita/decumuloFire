//! importFideuram: importer for the Fideuram (Intesa Sanpaolo group) "patrimonio" export (.xls / .xlsx / HTML-as-xls).

use crate::portfolio::{parse_num, Asset, AssetKind, Portfolio, Settings};
use calamine::{open_workbook_auto, Data, Reader};
use std::path::Path;

fn cell_str(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn read_grid(path: &Path) -> Result<Vec<Vec<String>>, String> {
    match open_workbook_auto(path) {
        Ok(mut wb) => {
            let range = wb
                .worksheet_range_at(0)
                .ok_or("The workbook has no sheets")?
                .map_err(|e| e.to_string())?;
            Ok(range.rows().map(|r| r.iter().map(cell_str).collect()).collect())
        }
        Err(e) => {
            // Some bank "xls" exports are really HTML tables.
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&bytes);
            if text.to_ascii_lowercase().contains("<table") {
                Ok(parse_html_tables(&text))
            } else {
                Err(format!("Cannot read {}: {e}", path.display()))
            }
        }
    }
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&euro;", "€")
        .replace("&#8364;", "€")
        .replace("&agrave;", "à")
        .replace("&#224;", "à")
        .trim()
        .to_string()
}

fn parse_html_tables(html: &str) -> Vec<Vec<String>> {
    let lower = html.to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut pos = 0;
    while let Some(start) = lower[pos..].find("<tr") {
        let s = pos + start;
        let e = lower[s..].find("</tr").map(|x| s + x).unwrap_or(lower.len());
        let row_l = &lower[s..e];
        let row_o = &html[s..e];
        let mut cells = Vec::new();
        let mut p = 0;
        loop {
            let td = row_l[p..].find("<td").map(|x| (x, 3));
            let th = row_l[p..].find("<th").map(|x| (x, 3));
            let next = match (td, th) {
                (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
                (a, b) => a.or(b),
            };
            let Some((off, _)) = next else { break };
            let cs = p + off;
            let Some(gt) = row_l[cs..].find('>') else { break };
            let content_start = cs + gt + 1;
            let ce = [row_l[content_start..].find("</td"), row_l[content_start..].find("</th"), row_l[content_start..].find("<td"), row_l[content_start..].find("<th")]
                .into_iter()
                .flatten()
                .min()
                .map(|x| content_start + x)
                .unwrap_or(row_l.len());
            cells.push(strip_tags(&row_o[content_start..ce]));
            p = ce;
        }
        rows.push(cells);
        pos = e + 1;
    }
    rows
}

fn looks_like_isin(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 12
        && b[0].is_ascii_alphabetic()
        && b[1].is_ascii_alphabetic()
        && b.iter().all(|c| c.is_ascii_alphanumeric())
}

fn norm_header(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// importFideuram: import the Fideuram "patrimonio" export. Returns a fresh portfolio (tax rates are taken from `base`).
pub fn import_fideuram(path: &Path, base: &Settings, fire: &crate::fire::Fire) -> Result<Portfolio, String> {
    let grid = read_grid(path)?;
    let mut assets: Vec<Asset> = Vec::new();
    let mut cash: Option<f64> = None;

    // Column indexes, updated every time a header row is found.
    let (mut c_name, mut c_isin, mut c_qty, mut c_pmc, mut c_price) = (0usize, 1usize, 2usize, 3usize, 4usize);
    let mut in_table = false;
    let mut pending: Vec<usize> = Vec::new(); // assets in current section (for section-based kind)

    for (ri, row) in grid.iter().enumerate() {
        let get = |i: usize| row.get(i).map(|s| s.as_str()).unwrap_or("");
        let first = get(0);

        if row.iter().any(|c| norm_header(c) == "isin") {
            for (i, c) in row.iter().enumerate() {
                let h = norm_header(c);
                if h == "descrizione" || h == "titolo" {
                    c_name = i
                } else if h == "isin" {
                    c_isin = i
                } else if h.starts_with("quantit") {
                    c_qty = i
                } else if h.contains("prezzo medio") || h == "pmc" {
                    c_pmc = i
                } else if h.contains("prezzo mercato") || h.contains("prezzo di mercato") {
                    c_price = i
                }
            }
            in_table = true;
            pending.clear();
            continue;
        }

        let up = first.to_uppercase();
        if up.starts_with("TOT") && in_table {
            // Section total: refine classification for section-based types.
            for &i in &pending {
                let a: &mut Asset = &mut assets[i];
                if a.kind == AssetKind::Stock {
                    a.kind = AssetKind::guess(&a.name, &up);
                }
                if a.kind == AssetKind::Bond {
                    a.gov = AssetKind::guess_gov(&a.name, &up);
                }
            }
            pending.clear();
            in_table = false;
            continue;
        }

        if up.starts_with("LIQUIDIT") {
            // Cash total: last numeric cell in this row, or the following "Conto" rows.
            cash = row.iter().rev().find_map(|c| if c.is_empty() { None } else { parse_num(c) });
            if cash.is_none() {
                let mut sum = 0.0;
                for r in grid.iter().skip(ri + 1) {
                    let f = r.first().map(|s| s.to_uppercase()).unwrap_or_default();
                    if !f.starts_with("CONTO") {
                        break;
                    }
                    sum += r.iter().rev().find_map(|c| if c.is_empty() { None } else { parse_num(c) }).unwrap_or(0.0);
                }
                cash = Some(sum);
            }
            continue;
        }

        if in_table {
            let isin = get(c_isin).trim().to_uppercase();
            if !looks_like_isin(&isin) {
                continue;
            }
            let qty = parse_num(get(c_qty)).unwrap_or(0.0);
            if qty == 0.0 {
                continue;
            }
            let name = get(c_name).to_string();
            let price = parse_num(get(c_price)).unwrap_or(0.0);
            assets.push(Asset {
                kind: AssetKind::guess(&name, ""),
                name,
                isin,
                ticker: String::new(),
                quantity: qty,
                pmc: parse_num(get(c_pmc)).unwrap_or(0.0),
                last_price: price,
                prev_close: 0.0,
                currency: "EUR".into(),
                live: false,
                gov: false,
            });
            if assets[assets.len() - 1].kind == AssetKind::Bond {
                let a = assets.last_mut().unwrap();
                a.gov = AssetKind::guess_gov(&a.name, "");
            }
            pending.push(assets.len() - 1);
        }
    }

    if assets.is_empty() {
        return Err("No positions found in the file (expected the Fideuram 'patrimonio' export)".into());
    }
    let mut settings = base.clone();
    if let Some(c) = cash {
        settings.cash = c;
    }
    settings.last_update.clear();
    Ok(Portfolio { settings, assets, fire: fire.clone() })
}
