// Windows: GUI app, no console window (release builds).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod fire;
mod fire_ui;
mod import_csv;
mod import_fideuram;
mod inflation;
mod portfolio;
mod backtest;
mod screenshot;
mod yahoo;

use portfolio::{Asset, AssetKind, Portfolio};
use slint::{Model, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

slint::include_modules!();

// ---------------------------------------------------------------- formatting

/// Italian-style number: 1.234,56
fn fmt_num(v: f64, dec: usize) -> String {
    if !v.is_finite() {
        return "-".into();
    }
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((s.clone(), None));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    let neg = v < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0');
    format!("{}{}{}", if neg { "-" } else { "" }, grouped, frac.map(|f| format!(",{f}")).unwrap_or_default())
}

fn fmt_signed(v: f64, dec: usize) -> String {
    let s = fmt_num(v, dec);
    if v > 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("+{s}")
    } else {
        s
    }
}

fn fmt_eur(v: f64) -> String {
    format!("{} €", fmt_num(v, 2))
}

fn fmt_qty(v: f64) -> String {
    if v.fract().abs() < 1e-9 {
        fmt_num(v, 0)
    } else {
        fmt_num(v, 4)
    }
}

fn sign(v: f64) -> i32 {
    if v > 1e-9 {
        1
    } else if v < -1e-9 {
        -1
    } else {
        0
    }
}

fn parse_user_num(s: &str) -> Option<f64> {
    portfolio::parse_num(s)
}

// ---------------------------------------------------------------- computation

struct Computed {
    price: f64,
    change: f64,
    change_pct: f64,
    value: f64,
    cost: f64,
    gain: f64,
    gain_pct: f64,
    tax_unit: f64,
    tax_sale: f64,
    day_change: f64,
}

struct Totals {
    market: f64,
    cost: f64,
    gain: f64,
    tax: f64,
    day: f64,
    prev_market: f64,
    total: f64,
}

fn compute(p: &Portfolio) -> (Vec<Computed>, Totals) {
    let mut out = Vec::new();
    for a in &p.assets {
        let price = a.last_price;
        let prev = if a.prev_close > 0.0 { a.prev_close } else { price };
        let change = price - prev;
        let change_pct = if prev > 0.0 { change / prev * 100.0 } else { 0.0 };
        let value = price * a.quantity;
        let cost = a.pmc * a.quantity;
        let gain = value - cost;
        let gain_pct = if cost > 0.0 { gain / cost * 100.0 } else { 0.0 };
        // Capital gain tax is due only on positive gains.
        let tax_unit = ((price - a.pmc) * p.tax_rate(a)).max(0.0);
        let tax_sale = tax_unit * a.quantity;
        out.push(Computed {
            price,
            change,
            change_pct,
            value,
            cost,
            gain,
            gain_pct,
            tax_unit,
            tax_sale,
            day_change: change * a.quantity,
        });
    }
    let market: f64 = out.iter().map(|c| c.value).sum();
    let t = Totals {
        market,
        cost: out.iter().map(|c| c.cost).sum(),
        gain: out.iter().map(|c| c.gain).sum(),
        tax: out.iter().map(|c| c.tax_sale).sum(),
        day: out.iter().map(|c| c.day_change).sum(),
        prev_market: out.iter().map(|c| c.value - c.day_change).sum(),
        total: market + p.settings.cash,
    };
    (out, t)
}

fn update_dashboard(ui: &AppWindow, p: &Portfolio) {
    let (rows, t) = compute(p);
    let mut items: Vec<(f64, PositionRow)> = p
        .assets
        .iter()
        .zip(rows.iter())
        .map(|(a, c)| {
            let w = if t.total > 0.0 { c.value / t.total } else { 0.0 };
            (
                c.value,
                PositionRow {
                    name: a.name.clone().into(),
                    ticker: a.ticker.clone().into(),
                    isin: a.isin.clone().into(),
                    kind: a.type_key().into(),
                    price: fmt_num(c.price, 3).into(),
                    change: fmt_signed(c.change, 3).into(),
                    change_pct: format!("{}%", fmt_signed(c.change_pct, 2)).into(),
                    change_sign: sign(c.change),
                    qty: fmt_qty(a.quantity).into(),
                    pmc: fmt_num(a.pmc, 3).into(),
                    value: fmt_num(c.value, 2).into(),
                    gain: fmt_signed(c.gain, 2).into(),
                    gain_pct: format!("{}%", fmt_signed(c.gain_pct, 2)).into(),
                    gain_sign: sign(c.gain),
                    tax_unit: fmt_num(c.tax_unit, 3).into(),
                    tax_sale: fmt_num(c.tax_sale, 2).into(),
                    weight: format!("{}%", fmt_num(w * 100.0, 2)).into(),
                    weight_f: w as f32,
                    live: a.live,
                },
            )
        })
        .collect();
    items.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut list: Vec<PositionRow> = items.into_iter().map(|(_, r)| r).collect();

    let cw = if t.total > 0.0 { p.settings.cash / t.total } else { 0.0 };
    list.push(PositionRow {
        name: "Liquidità".into(),
        kind: "Cash".into(),
        value: fmt_num(p.settings.cash, 2).into(),
        weight: format!("{}%", fmt_num(cw * 100.0, 2)).into(),
        weight_f: cw as f32,
        live: true,
        ..Default::default()
    });
    ui.set_rows(ModelRc::new(VecModel::from(list)));

    let gain_pct = if t.cost > 0.0 { t.gain / t.cost * 100.0 } else { 0.0 };
    let day_pct = if t.prev_market > 0.0 { t.day / t.prev_market * 100.0 } else { 0.0 };
    ui.set_total(PositionRow {
        name: "TOTAL".into(),
        change: fmt_signed(t.day, 2).into(),
        change_pct: format!("{}%", fmt_signed(day_pct, 2)).into(),
        change_sign: sign(t.day),
        value: fmt_num(t.total, 2).into(),
        gain: fmt_signed(t.gain, 2).into(),
        gain_pct: format!("{}%", fmt_signed(gain_pct, 2)).into(),
        gain_sign: sign(t.gain),
        tax_sale: fmt_num(t.tax, 2).into(),
        weight: "100,00%".into(),
        weight_f: 1.0,
        live: true,
        ..Default::default()
    });
    ui.set_s_market(fmt_eur(t.market).into());
    ui.set_s_cash(fmt_eur(p.settings.cash).into());
    ui.set_s_total(fmt_eur(t.total).into());
    ui.set_s_cost(fmt_eur(t.cost).into());
    ui.set_s_gain(format!("{} €", fmt_signed(t.gain, 2)).into());
    ui.set_s_gain_pct(format!("{}%", fmt_signed(gain_pct, 2)).into());
    ui.set_s_gain_sign(sign(t.gain));
    ui.set_s_day(format!("{} €", fmt_signed(t.day, 2)).into());
    ui.set_s_day_pct(format!("{}%", fmt_signed(day_pct, 2)).into());
    ui.set_s_day_sign(sign(t.day));
    ui.set_s_tax(fmt_eur(t.tax).into());
    ui.set_s_net(fmt_eur(t.total - t.tax).into());
    ui.set_last_update(p.settings.last_update.clone().into());
}

fn fill_config(ui: &AppWindow, p: &Portfolio) {
    let rows: Vec<EditRow> = p
        .assets
        .iter()
        .map(|a| EditRow {
            name: a.name.clone().into(),
            isin: a.isin.clone().into(),
            ticker: a.ticker.clone().into(),
            kind: a.type_key().into(),
            qty: a.quantity.to_string().into(),
            pmc: a.pmc.to_string().into(),
        })
        .collect();
    ui.set_edit_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_cfg_cash(p.settings.cash.to_string().into());
    ui.set_cfg_tax_stock(p.settings.tax_stock.to_string().into());
    ui.set_cfg_tax_bond(p.settings.tax_bond.to_string().into());
    ui.set_cfg_tax_bond_gov(p.settings.tax_bond_gov.to_string().into());
    ui.set_cfg_tax_gold(p.settings.tax_gold.to_string().into());
    fire_ui::fill_config(ui, &p.fire);
    // The page now mirrors what is saved: Save stays disabled until the next edit.
    ui.set_cfg_dirty(false);
}

/// Build a new portfolio from the configuration page, keeping cached prices.
fn read_config(ui: &AppWindow, old: &Portfolio) -> Result<Portfolio, String> {
    let num = |label: &str, s: SharedString| parse_user_num(&s).ok_or_else(|| format!("Invalid number for {label}: '{s}'"));
    let mut p = old.clone();
    p.settings.cash = num("cash", ui.get_cfg_cash())?;
    p.settings.tax_stock = num("tax on stocks", ui.get_cfg_tax_stock())?;
    p.settings.tax_bond = num("tax on corporate bonds", ui.get_cfg_tax_bond())?;
    p.settings.tax_bond_gov = num("tax on government bonds", ui.get_cfg_tax_bond_gov())?;
    p.settings.tax_gold = num("tax on gold", ui.get_cfg_tax_gold())?;
    let mut assets = Vec::new();
    for (i, r) in ui.get_edit_rows().iter().enumerate() {
        let name = r.name.trim().to_string();
        let isin = r.isin.trim().to_uppercase();
        if name.is_empty() && isin.is_empty() && r.ticker.trim().is_empty() {
            continue;
        }
        let label = if name.is_empty() { format!("row {}", i + 1) } else { name.clone() };
        let quantity = num(&format!("quantity of {label}"), r.qty.clone())?;
        let pmc = num(&format!("PMC of {label}"), r.pmc.clone())?;
        let ticker = r.ticker.trim().to_uppercase();
        let prev = old.assets.iter().find(|a| (!isin.is_empty() && a.isin == isin) || (!ticker.is_empty() && a.ticker == ticker));
        let same_ticker = prev.map(|a| a.ticker == ticker || ticker.is_empty()).unwrap_or(false);
        assets.push(Asset {
            name: if name.is_empty() { isin.clone() } else { name },
            isin,
            ticker: if same_ticker && ticker.is_empty() { prev.unwrap().ticker.clone() } else { ticker },
            kind: AssetKind::parse(&r.kind),
            gov: AssetKind::bond_label(&r.kind) == Some(true),
            quantity,
            pmc,
            last_price: if same_ticker { prev.unwrap().last_price } else { pmc },
            prev_close: if same_ticker { prev.unwrap().prev_close } else { 0.0 },
            currency: prev.map(|a| a.currency.clone()).unwrap_or_default(),
            live: same_ticker && prev.unwrap().live,
        });
    }
    p.assets = assets;
    Ok(p)
}

// ---------------------------------------------------------------- import

/// Import formats: 0 = importFideuram (.xls/.xlsx "patrimonio"), 1 = importCSV (generic CSV with header).
const IMPORT_FIDEURAM: i32 = 0;
const IMPORT_CSV: i32 = 1;

fn import_kind_for(path: &str) -> i32 {
    if path.trim().to_ascii_lowercase().ends_with(".csv") {
        IMPORT_CSV
    } else {
        IMPORT_FIDEURAM
    }
}

fn import_file(kind: i32, path: &Path, base: &portfolio::Settings, fire: &fire::Fire) -> Result<Portfolio, String> {
    if kind == IMPORT_CSV {
        import_csv::import_csv(path, base, fire)
    } else {
        import_fideuram::import_fideuram(path, base, fire)
    }
}

// ---------------------------------------------------------------- price fetch

struct FetchResult {
    isin: String,
    ticker: String,
    quote: Result<yahoo::Quote, String>,
}

fn fetch_all(targets: Vec<(String, String)>) -> Vec<FetchResult> {
    let mut client = yahoo::Client::new();
    targets
        .into_iter()
        .map(|(isin, ticker)| {
            let ticker = if ticker.is_empty() {
                match client.resolve_isin(&isin) {
                    Ok(t) => t,
                    Err(e) => return FetchResult { isin, ticker: String::new(), quote: Err(e) },
                }
            } else {
                ticker
            };
            let quote = client.quote(&ticker);
            FetchResult { isin, ticker, quote }
        })
        .collect()
}

/// Apply fetch results. Returns list of errors.
fn apply_results(p: &mut Portfolio, results: Vec<FetchResult>) -> Vec<String> {
    let mut errors = Vec::new();
    for r in results {
        let Some(a) = p.assets.iter_mut().find(|a| a.isin == r.isin && (a.ticker.is_empty() || a.ticker == r.ticker)) else {
            continue;
        };
        if a.ticker.is_empty() {
            a.ticker = r.ticker.clone();
        }
        match r.quote {
            Ok(q) => {
                a.last_price = q.price;
                a.prev_close = q.prev_close;
                a.currency = q.currency;
                a.live = true;
            }
            Err(e) => errors.push(format!("{}: {e}", if a.ticker.is_empty() { &a.isin } else { &a.ticker })),
        }
    }
    p.settings.last_update = chrono::Local::now().format("%d/%m/%Y %H:%M:%S").to_string();
    errors
}

struct App {
    portfolio: Arc<Mutex<Portfolio>>,
    ini: PathBuf,
    fetching: Arc<AtomicBool>,
    fire_fetching: Arc<AtomicBool>,
    inflation: Arc<Mutex<Option<inflation::Inflation>>>,
    data_status: Arc<Mutex<String>>,
}

/// Refresh every view from the portfolio.
fn update_all(ui: &AppWindow, p: &Portfolio, data_status: &str) {
    update_dashboard(ui, p);
    fire_ui::update_fire_view(ui, p, data_status);
}

impl App {
    fn save(&self) -> Result<(), String> {
        self.portfolio.lock().unwrap().save(&self.ini)
    }

    fn redraw(&self, ui: &AppWindow) {
        let st = self.data_status.lock().unwrap().clone();
        update_all(ui, &self.portfolio.lock().unwrap(), &st);
    }

    fn refresh_prices(self: &Rc<Self>, ui: &AppWindow, then_fire_data: bool) {
        if self.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let targets: Vec<(String, String)> = {
            let p = self.portfolio.lock().unwrap();
            p.assets.iter().map(|a| (a.isin.clone(), a.ticker.clone())).collect()
        };
        if targets.is_empty() {
            self.fetching.store(false, Ordering::SeqCst);
            return;
        }
        ui.set_busy(true);
        ui.set_status(format!("Scarico {} quotazioni da Yahoo Finance…", targets.len()).into());
        let weak = ui.as_weak();
        let portfolio = self.portfolio.clone();
        let fetching = self.fetching.clone();
        let data_status = self.data_status.clone();
        let ini = self.ini.clone();
        std::thread::spawn(move || {
            let results = fetch_all(targets);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let msg = {
                    let mut p = portfolio.lock().unwrap();
                    let errors = apply_results(&mut p, results);
                    fire_ui::track_ath(&mut p);
                    let fire_msg = fire_ui::auto_advance(&mut p);
                    let save_err = p.save(&ini).err();
                    update_all(&ui, &p, &data_status.lock().unwrap());
                    let mut msg = if errors.is_empty() {
                        format!("Prezzi aggiornati alle {}", p.settings.last_update)
                    } else {
                        format!("Aggiornato con {} errori: {}", errors.len(), errors.join(" | "))
                    };
                    if let Some(m) = fire_msg {
                        msg = format!("{m} · {msg}");
                    }
                    if let Some(e) = save_err {
                        msg.push_str(&format!(" — impossibile salvare portfolio.ini: {e}"));
                    }
                    msg
                };
                ui.set_status(msg.into());
                ui.set_busy(false);
                fetching.store(false, Ordering::SeqCst);
                if then_fire_data {
                    ui.invoke_fire_refresh();
                }
            });
        });
    }

    /// Fetch inflation (ECB) and 5y weekly history (Yahoo) for ATH / 12-month return.
    fn refresh_fire_data(self: &Rc<Self>, ui: &AppWindow) {
        if self.fire_fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let tickers: Vec<(usize, String)> =
            self.portfolio.lock().unwrap().assets.iter().enumerate().map(|(i, a)| (i, a.ticker.clone())).collect();
        *self.data_status.lock().unwrap() = "Scarico inflazione BCE e storico prezzi…".into();
        self.redraw(ui);
        ui.set_busy(true);
        let weak = ui.as_weak();
        let portfolio = self.portfolio.clone();
        let fetching = self.fire_fetching.clone();
        let data_status = self.data_status.clone();
        let cache = self.inflation.clone();
        let ini = self.ini.clone();
        std::thread::spawn(move || {
            let data = fire_ui::fetch(tickers);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let mut p = portfolio.lock().unwrap();
                let (st, errors) = fire_ui::apply(&mut p, data, &mut cache.lock().unwrap());
                let fire_msg = fire_ui::auto_advance(&mut p);
                let _ = p.save(&ini);
                let st = if errors.is_empty() { st } else { format!("{st} · errori: {}", errors.join(" | ")) };
                if let Some(m) = fire_msg {
                    ui.set_status(m.into());
                }
                *data_status.lock().unwrap() = st.clone();
                update_all(&ui, &p, &st);
                ui.set_busy(false);
                fetching.store(false, Ordering::SeqCst);
            });
        });
    }
}

// ---------------------------------------------------------------- zoom & theme

const ZOOM_STEPS: [f32; 9] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.4, 1.5, 1.75, 2.0];

/// Interface zoom, implemented in the UI by scaling every length (fonts, paddings,
/// columns) through the `Theme.z()` helper. The window scale factor is never touched:
/// dispatching `ScaleFactorChanged` from the app crashes the macOS backend.
struct Zoom {
    zoom: Cell<f32>,
}

impl Zoom {
    fn apply(&self, ui: &AppWindow) {
        let z = self.zoom.get().clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1]);
        self.zoom.set(z);
        ui.global::<Theme>().set_zoom(z);
        ui.set_zoom_label(format!("{}%", (z * 100.0).round()).into());
    }

    fn step(&self, dir: i32) -> f32 {
        let z = self.zoom.get();
        let next = if dir > 0 {
            ZOOM_STEPS.iter().copied().find(|s| *s > z + 1e-3).unwrap_or(*ZOOM_STEPS.last().unwrap())
        } else if dir < 0 {
            ZOOM_STEPS.iter().rev().copied().find(|s| *s < z - 1e-3).unwrap_or(ZOOM_STEPS[0])
        } else {
            1.0
        };
        self.zoom.set(next);
        next
    }
}

/// Append panics to a log next to portfolio.ini so a crash can be diagnosed.
fn install_panic_hook(ini: &Path) {
    use std::io::Write;
    let path = ini.parent().unwrap_or(Path::new(".")).join("decumulofire-crash.log");
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!(
            "[{}] decumuloFire crash: {info}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        );
        eprintln!("{msg}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(msg.as_bytes());
            let _ = f.flush();
        }
        default_hook(info);
    }));
}

fn default_csv_path() -> String {
    let home = home_dir().display().to_string();
    for c in ["portafoglio.csv".to_string(), format!("{home}/Downloads/portafoglio.csv"), "esempi/portafoglio_esempio.csv".to_string()] {
        let p = Path::new(&c);
        if p.exists() {
            return std::fs::canonicalize(p).map(|p| p.display().to_string()).unwrap_or(c.clone());
        }
    }
    format!("{home}/Downloads/portafoglio.csv")
}

fn default_import_path() -> String {
    let home = home_dir().display().to_string();
    let candidates = [
        "patrimonio.xls".to_string(),
        "patrimonio.xlsx".to_string(),
        "../patrimonio.xls".to_string(),
        "../patrimonio.xlsx".to_string(),
        format!("{home}/Downloads/patrimonio.xls"),
        format!("{home}/Downloads/patrimonio.xlsx"),
    ];
    for c in &candidates {
        let p = Path::new(c);
        if p.exists() {
            return std::fs::canonicalize(p).map(|p| p.display().to_string()).unwrap_or(c.clone());
        }
    }
    format!("{home}/Downloads/patrimonio.xls")
}

/// User home: $HOME, on Windows %USERPROFILE%.
fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Location of portfolio.ini: $DECUMULOFIRE_PORTFOLIO, else ./portfolio.ini if present,
/// else the per-user data dir (macOS: ~/Library/Application Support/decumuloFire,
/// Windows: %APPDATA%\decumuloFire, Linux: ~/.local/share/decumulofire).
fn ini_path() -> PathBuf {
    if let Ok(p) = std::env::var("DECUMULOFIRE_PORTFOLIO").or_else(|_| std::env::var("FIRE_PORTFOLIO")) {
        return PathBuf::from(p);
    }
    let local = PathBuf::from("portfolio.ini");
    if local.exists() {
        return local;
    }
    if cfg!(windows) {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join("AppData/Roaming"));
        let dir = base.join("decumuloFire");
        let _ = std::fs::create_dir_all(&dir);
        return dir.join("portfolio.ini");
    }
    let home = home_dir();
    let dir = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/decumuloFire")
    } else if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        PathBuf::from(x).join("decumulofire")
    } else {
        home.join(".local/share/decumulofire")
    };
    // One-time migration from the old FireSim data dir.
    if !dir.exists() {
        let old = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/FireSim")
        } else if let Ok(x) = std::env::var("XDG_DATA_HOME") {
            PathBuf::from(x).join("firesim")
        } else {
            home.join(".local/share/firesim")
        };
        if old.is_dir() {
            let _ = std::fs::rename(&old, &dir);
        }
    }
    let _ = std::fs::create_dir_all(&dir);
    dir.join("portfolio.ini")
}

/// `fire --check`: headless import (optional) + fetch + print. Useful for scripting / debugging.
fn run_check(import: Option<String>) -> Result<(), String> {
    let ini = ini_path();
    let mut p = Portfolio::load(&ini).unwrap_or_default();
    if let Some(path) = import {
        p = import_file(import_kind_for(&path), Path::new(&path), &p.settings, &p.fire)?;
        p.fire.last_import = Some(fire_ui::today());
    }
    let targets = p.assets.iter().map(|a| (a.isin.clone(), a.ticker.clone())).collect();
    let errs = apply_results(&mut p, fetch_all(targets));
    let tickers = p.assets.iter().enumerate().map(|(i, a)| (i, a.ticker.clone())).collect();
    let mut cache = None;
    let (fire_status, fire_errs) = fire_ui::apply(&mut p, fire_ui::fetch(tickers), &mut cache);
    fire_ui::init_targets(&mut p);
    let fire_msg = fire_ui::auto_advance(&mut p);
    p.save(&ini)?;
    let (rows, t) = compute(&p);
    println!(
        "{:<24} {:<10} {:<5} {:>9} {:>8} {:>7} {:>8} {:>9} {:>11} {:>11} {:>8} {:>8} {:>10} {:>7}",
        "NAME", "TICKER", "TYPE", "PRICE", "VAR", "VAR%", "QTY", "PMC", "VALUE", "GAIN", "GAIN%", "TAX/U", "TAX SALE", "%PORT"
    );
    for (a, c) in p.assets.iter().zip(rows.iter()) {
        println!(
            "{:<24} {:<10} {:<5} {:>9.3} {:>8.3} {:>6.2}% {:>8} {:>9.3} {:>11.2} {:>11.2} {:>7.2}% {:>8.3} {:>10.2} {:>6.2}%",
            a.name, a.ticker, a.kind.as_str(), c.price, c.change, c.change_pct, a.quantity, a.pmc, c.value, c.gain,
            c.gain_pct, c.tax_unit, c.tax_sale, c.value / t.total * 100.0
        );
    }
    println!("Cash {:.2}  Investments {:.2}  Total {:.2}  Gain {:.2}  Tax {:.2}  Today {:.2}", p.settings.cash, t.market, t.total, t.gain, t.tax, t.day);
    println!("\n{fire_status}");
    if let Some(m) = fire_msg {
        println!("{m}");
    }
    let today = fire_ui::today();
    let rv = fire::review(&p.fire, &p, t.total, today);
    for r in &rv.rules {
        println!("  [{:>2}] {}: {}", r.state, r.title, r.detail);
    }
    println!("  {}", rv.summary);
    let cur = fire::current(&p.fire, t.total, today);
    println!("  In vigore: spesa {:.2}, pensione {:.2}, dal portafoglio {:.2}", cur.spending, cur.pension, cur.withdrawal);
    let need = cur.withdrawal / p.fire.frequency.periods();
    let plan = fire::plan(&p, need);
    println!("\nRata {} {:.2}: cash {:.2}, da vendere {:.2} — {}", p.fire.frequency.label(), need, plan.cash_used, plan.to_raise, plan.note);
    for s in &plan.sales {
        println!("  vendi {:>5} {:<22} lordo {:>10.2} tasse {:>8.2} netto {:>10.2} ({})", s.units, p.assets[s.index].name, s.gross, s.tax, s.net, s.reason);
    }
    println!("\n--- Revisione dinamica ---\n{}", fire_ui::method_review(&p, &fire_status));
    for e in errs.iter().chain(fire_errs.iter()) {
        eprintln!("error: {e}");
    }
    Ok(())
}

/// Windows GUI apps have no console: `--check` writes to the terminal it was started from.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_console() {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let import_arg = args.iter().position(|a| a == "--import").and_then(|i| args.get(i + 1).cloned());
    if args.iter().any(|a| a == "--backtest") {
        attach_console();
        print!("{}", backtest::report());
        return Ok(());
    }
    if args.iter().any(|a| a == "--check") {
        attach_console();
        return run_check(import_arg).map_err(|e| e.into());
    }

    let ini = ini_path();
    install_panic_hook(&ini);
    let mut status = String::new();
    let mut portfolio = match Portfolio::load(&ini) {
        Ok(p) => {
            status = format!("Caricate {} posizioni da {}", p.assets.len(), ini.display());
            p
        }
        Err(_) => {
            status.push_str("Nessun portfolio.ini — usa File › Importa Fideuram… o File › Importa CSV generico…");
            Portfolio::default()
        }
    };
    if let Some(path) = &import_arg {
        match import_file(import_kind_for(path), Path::new(path), &portfolio.settings, &portfolio.fire) {
            Ok(p) => {
                status = format!("Importate {} posizioni da {path}", p.assets.len());
                portfolio = p;
            }
            Err(e) => status = format!("Importazione fallita: {e}"),
        }
    }
    fire_ui::init_targets(&mut portfolio);
    let _ = portfolio.save(&ini);

    let shot = args.iter().position(|a| a == "--screenshot").map(|i| {
        (args.get(i + 1).cloned().unwrap_or("shot.rgba".into()), args.get(i + 2).and_then(|p| p.parse::<i32>().ok()).unwrap_or(0))
    });
    let shot_window = shot.as_ref().map(|_| screenshot::install());

    let ui = AppWindow::new()?;
    let app = Rc::new(App {
        portfolio: Arc::new(Mutex::new(portfolio)),
        ini,
        fetching: Arc::new(AtomicBool::new(false)),
        fire_fetching: Arc::new(AtomicBool::new(false)),
        inflation: Arc::new(Mutex::new(None)),
        data_status: Arc::new(Mutex::new(String::new())),
    });

    {
        let p = app.portfolio.lock().unwrap();
        update_all(&ui, &p, "");
        fill_config(&ui, &p);
    }
    // First opening, missing profile, review day or FIRE start day: ask now.
    fire_ui::ask_next(&ui, &app.portfolio.lock().unwrap());
    fire_ui::profile_preview(&ui, &app.portfolio.lock().unwrap().fire);
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_choose_profile(move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(profile) = fire::Profile::from_index(i) else { return };
            {
                let mut p = app.portfolio.lock().unwrap();
                p.fire.profile = Some(profile);
                let started = fire_ui::auto_advance(&mut p);
                fill_config(&ui, &p);
                fire_ui::ask_next(&ui, &p);
                let mut msg = format!("Profilo di decumulo: {}", profile.label());
                if let Some(m) = started {
                    msg = format!("{msg} · {m}");
                }
                ui.set_status(msg.into());
            }
            let _ = app.save();
            app.redraw(&ui);
        });
    }
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_answer_phase(move |in_fire| {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_show_phase_question(false);
            if in_fire {
                // Already in FIRE: choose the profile, FIRE starts from today's portfolio.
                ui.set_show_profile(true);
                return;
            }
            app.portfolio.lock().unwrap().fire.pre_fire = true;
            let _ = app.save();
            ui.set_status("Prima del FIRE: la Dashboard segue il portafoglio, il FIRE parte dalla data di inizio".into());
            app.redraw(&ui);
        });
    }
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_start_fire(move || {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut p = app.portfolio.lock().unwrap();
                p.fire.pre_fire = true;
                p.fire.start_date = Some(fire_ui::today());
                if let Some(m) = fire_ui::auto_advance(&mut p) {
                    ui.set_status(m.into());
                }
                fill_config(&ui, &p);
                fire_ui::ask_next(&ui, &p);
            }
            let _ = app.save();
            app.redraw(&ui);
        });
    }
    // Theme and zoom from settings.
    let (zoom0, dark0) = {
        let p = app.portfolio.lock().unwrap();
        (p.settings.zoom as f32, p.settings.dark)
    };
    ui.invoke_apply_theme(dark0);
    let zoom = Rc::new(Zoom { zoom: Cell::new(zoom0.clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1])) });
    zoom.apply(&ui);
    for dir in [1, -1, 0] {
        let (app, weak, zoom) = (app.clone(), ui.as_weak(), zoom.clone());
        let handler = move || {
            let Some(ui) = weak.upgrade() else { return };
            let z = zoom.step(dir);
            zoom.apply(&ui);
            app.portfolio.lock().unwrap().settings.zoom = z as f64;
            let _ = app.save();
        };
        match dir {
            1 => ui.on_zoom_in(handler),
            -1 => ui.on_zoom_out(handler),
            _ => ui.on_zoom_reset(handler),
        }
    }
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_toggle_theme(move || {
            let Some(ui) = weak.upgrade() else { return };
            let dark = {
                let mut p = app.portfolio.lock().unwrap();
                p.settings.dark = !p.settings.dark;
                p.settings.dark
            };
            ui.invoke_apply_theme(dark);
            let _ = app.save();
        });
    }

    ui.set_status(status.into());
    match &import_arg {
        Some(a) if import_kind_for(a) == IMPORT_CSV => {
            ui.set_import_kind(IMPORT_CSV);
            ui.set_import_path(default_import_path().into());
            ui.set_import_path_csv(a.clone().into());
        }
        Some(a) => {
            ui.set_import_path(a.clone().into());
            ui.set_import_path_csv(default_csv_path().into());
        }
        None => {
            ui.set_import_path(default_import_path().into());
            ui.set_import_path_csv(default_csv_path().into());
        }
    }

    ui.on_quit(|| {
        let _ = slint::quit_event_loop();
    });

    ui.on_open_url(|url| {
        let url = url.to_string();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&url).spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        { let _ = url; }
    });

    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                app.refresh_prices(&ui, false);
            }
        });
    }

    {
        // "Sfoglia…": native file dialog, filtered by the import kind, starting from the current path.
        let weak = ui.as_weak();
        ui.on_browse_import(move || {
            let Some(ui) = weak.upgrade() else { return };
            let csv = ui.get_import_kind() == IMPORT_CSV;
            let current = if csv { ui.get_import_path_csv() } else { ui.get_import_path() };
            let mut dialog = rfd::FileDialog::new().set_title(if csv { "Importa CSV generico" } else { "Importa Fideuram" });
            dialog = if csv {
                dialog.add_filter("CSV", &["csv", "CSV", "txt"])
            } else {
                dialog.add_filter("Export Fideuram", &["xls", "xlsx", "XLS", "XLSX"])
            };
            let dir = Path::new(current.as_str()).parent().filter(|d| d.is_dir()).map(Path::to_path_buf);
            if let Some(dir) = dir.or_else(|| Some(home_dir().join("Downloads")).filter(|d| d.is_dir())) {
                dialog = dialog.set_directory(dir);
            }
            match dialog.pick_file() {
                Some(file) => {
                    let file: SharedString = file.display().to_string().into();
                    if csv {
                        ui.set_import_path_csv(file);
                    } else {
                        ui.set_import_path(file);
                    }
                }
                // Cancelled, or no file dialog available (Linux without xdg-desktop-portal).
                None => ui.set_status("Nessun file scelto: se la finestra di ricerca non si è aperta il percorso si può scrivere a mano.".into()),
            }
        });
    }

    {
        // Drag and drop (Windows and macOS: winit does not deliver dropped files on Wayland).
        // The file only fills the import dialog: importing replaces the portfolio, so it waits for "Importa".
        use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        let weak = ui.as_weak();
        ui.window().on_winit_window_event(move |_, event| {
            if let WindowEvent::DroppedFile(path) = event {
                if let Some(ui) = weak.upgrade() {
                    let file = path.display().to_string();
                    let kind = import_kind_for(&file);
                    ui.set_import_kind(kind);
                    if kind == IMPORT_CSV {
                        ui.set_import_path_csv(file.into());
                    } else {
                        ui.set_import_path(file.into());
                    }
                    ui.set_show_import(true);
                }
                return EventResult::PreventDefault;
            }
            EventResult::Propagate
        });
        ui.set_can_drop(cfg!(not(target_os = "linux")));
    }

    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_do_import(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            let path = path.trim().trim_matches('"').to_string();
            let (settings, fire) = {
                let p = app.portfolio.lock().unwrap();
                (p.settings.clone(), p.fire.clone())
            };
            match import_file(ui.get_import_kind(), Path::new(&path), &settings, &fire) {
                Ok(mut p) => {
                    let n = p.assets.len();
                    p.fire.last_import = Some(fire_ui::today());
                    fire_ui::init_targets(&mut p);
                    *app.portfolio.lock().unwrap() = p;
                    let saved = app.save();
                    app.redraw(&ui);
                    fill_config(&ui, &app.portfolio.lock().unwrap());
                    ui.set_show_import(false);
                    ui.set_page(0);
                    ui.set_status(match saved {
                        Ok(()) => format!("Importate {n} posizioni da {path} — salvate in {}", app.ini.display()),
                        Err(e) => format!("Importate {n} posizioni ma il salvataggio è fallito: {e}"),
                    }
                    .into());
                    app.refresh_prices(&ui, true);
                }
                Err(e) => ui.set_status(format!("Importazione fallita: {e}").into()),
            }
        });
    }

    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_revert_config(move || {
            if let Some(ui) = weak.upgrade() {
                fill_config(&ui, &app.portfolio.lock().unwrap());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_add_row(move || {
            let Some(ui) = weak.upgrade() else { return };
            let rows = ui.get_edit_rows();
            let mut v: Vec<EditRow> = rows.iter().collect();
            v.push(EditRow { kind: "Stock".into(), qty: "0".into(), pmc: "0".into(), ..Default::default() });
            ui.set_edit_rows(ModelRc::new(VecModel::from(v)));
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_remove_row(move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let mut v: Vec<EditRow> = ui.get_edit_rows().iter().collect();
            if (i as usize) < v.len() {
                v.remove(i as usize);
            }
            ui.set_edit_rows(ModelRc::new(VecModel::from(v)));
        });
    }

    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_save_config(move || {
            let Some(ui) = weak.upgrade() else { return };
            let new = {
                let old = app.portfolio.lock().unwrap();
                read_config(&ui, &old).and_then(|mut p| {
                    let changed = (p.settings.cash - old.settings.cash).abs() > 0.005
                        || p.assets.len() != old.assets.len()
                        || p.assets.iter().zip(old.assets.iter()).any(|(a, b)| a.isin != b.isin || (a.quantity - b.quantity).abs() > 1e-9);
                    if changed {
                        p.fire.last_import = Some(fire_ui::today());
                    }
                    let (_, t) = compute(&p);
                    let inf = app.inflation.lock().unwrap();
                    fire_ui::read_config(&ui, &mut p.fire, t.total, inf.as_ref())?;
                    Ok(p)
                })
            };
            match new {
                Ok(mut p) => {
                    let needs_fetch = p.assets.iter().any(|a| !a.live);
                    let fire_msg = fire_ui::auto_advance(&mut p);
                    *app.portfolio.lock().unwrap() = p;
                    let saved = app.save();
                    let mut msg = match &saved {
                        Ok(()) => format!("Configurazione salvata in {}", app.ini.display()),
                        Err(e) => format!("Impossibile salvare: {e}"),
                    };
                    if let Some(m) = fire_msg {
                        msg = format!("{msg} · {m}");
                    }
                    if let Some(w) = app.portfolio.lock().unwrap().fire.iwr_warning() {
                        msg = format!("{msg} · Attenzione: {w}");
                    }
                    if let Some(w) = app.portfolio.lock().unwrap().fire.floor_warning() {
                        msg = format!("{msg} · Attenzione: {w}");
                    }
                    app.redraw(&ui);
                    fill_config(&ui, &app.portfolio.lock().unwrap());
                    {
                        // Before FIRE with a start date that has come: ask the profile or the import now.
                        let p = app.portfolio.lock().unwrap();
                        if p.fire.start_reached(fire_ui::today()) {
                            fire_ui::ask_next(&ui, &p);
                        }
                    }
                    // Write failed: keep Save enabled so the user can retry.
                    ui.set_cfg_dirty(saved.is_err());
                    ui.set_status(msg.into());
                    if needs_fetch {
                        app.refresh_prices(&ui, true);
                    }
                }
                Err(e) => ui.set_status(format!("Non salvato — {e}").into()),
            }
        });
    }

    // ---- FIRE callbacks
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_fire_freq_changed(move |i| {
            let Some(ui) = weak.upgrade() else { return };
            app.portfolio.lock().unwrap().fire.frequency = fire::Frequency::from_index(i);
            let _ = app.save();
            app.redraw(&ui);
        });
    }
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        ui.on_fire_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                app.refresh_fire_data(&ui);
            }
        });
    }

    if let (Some((path, page)), Some(win)) = (shot, shot_window) {
        if page == 11 {
            ui.set_show_profile(true);
            ui.set_page(0);
        } else if page == 12 {
            ui.set_import_title("È il momento della revisione annuale".into());
            ui.set_import_text("La revisione del 01/06/2026 decide la spesa del prossimo anno e parte dal portafoglio reale di oggi. Importa l'export aggiornato oppure, se preferisci, aggiorna a mano quantità e liquidità in Configurazione e salva. Gli import fatti prima di quella data non valgono per la revisione.".into());
            ui.set_show_profile(false);
            ui.set_show_review_import(true);
            ui.set_page(0);
        } else if page == 13 {
            ui.set_show_profile(false);
            ui.set_show_phase_question(true);
            ui.set_page(0);
        } else if page == 14 {
            ui.set_show_profile(false);
            ui.set_show_phase_question(false);
            ui.set_pre_fire(true);
            ui.set_pre_fire_can_start(true);
            ui.set_pre_fire_text("Inizio previsto il 01/03/2027. Quel giorno l'app chiede il profilo di decumulo e il portafoglio aggiornato, poi decide la spesa del primo anno. Puoi cambiare la data in Configurazione oppure iniziare adesso.".into());
            ui.set_page(2);
        } else if page == 9 || page == 10 {
            ui.set_import_kind(if page == 10 { IMPORT_CSV } else { IMPORT_FIDEURAM });
            ui.set_show_import(true);
        } else if page == 8 {
            ui.set_page(2);
            ui.set_show_method(true);
        } else if page == 15 {
            ui.set_show_profile(false);
            ui.set_show_phase_question(false);
            ui.set_show_review_import(false);
            ui.set_pre_fire(false);
            ui.set_show_about(true);
            ui.set_page(0);
        } else {
            ui.set_page(page);
        }
        zoom.apply(&ui);
        ui.show()?;
        screenshot::render(&win, 1380, 840, &path);
        return Ok(());
    }

    // Initial fetch (prices, then inflation + history) and periodic price refresh every 5 minutes.
    app.refresh_prices(&ui, true);
    let timer = slint::Timer::default();
    {
        let (app, weak) = (app.clone(), ui.as_weak());
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(300), move || {
            if let Some(ui) = weak.upgrade() {
                app.refresh_prices(&ui, false);
            }
        });
    }

    ui.run()?;
    Ok(())
}
