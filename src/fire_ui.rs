//! FIRE page: view model, market data job (inflation + history) and config fields.

use crate::fire::{self, Branch, Fire};
use crate::inflation::Inflation;
use crate::portfolio::{AssetKind, Portfolio};
use crate::{compute, fmt_eur, fmt_num, fmt_qty, fmt_signed, yahoo, AppWindow, FireView, RuleRow, SaleRow};
use chrono::{Local, NaiveDate};
use slint::{ModelRc, VecModel};
use std::collections::BTreeMap;

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn pct(v: f64) -> String {
    format!("{}%", fmt_num(v * 100.0, 1))
}
fn pct2(v: f64) -> String {
    if v.is_finite() {
        format!("{}%", fmt_num(v * 100.0, 2))
    } else {
        "—".into()
    }
}
fn spct(v: f64) -> String {
    format!("{}%", fmt_signed(v * 100.0, 1))
}
fn d(dt: &Option<NaiveDate>) -> String {
    dt.map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or("—".into())
}

/// Initialise target allocation from the current allocation (rounded) if not set.
pub fn init_targets(p: &mut Portfolio) {
    if p.fire.targets_set() || p.assets.is_empty() {
        return;
    }
    let total: f64 = p.assets.iter().map(|a| a.last_price * a.quantity).sum();
    if total <= 0.0 {
        return;
    }
    let share = |k: AssetKind| {
        (p.assets.iter().filter(|a| a.kind == k).map(|a| a.last_price * a.quantity).sum::<f64>() / total * 100.0).round() + 0.0
    };
    p.fire.target_stock = share(AssetKind::Stock);
    p.fire.target_bond = share(AssetKind::Bond);
    p.fire.target_gold = share(AssetKind::Gold);
}

/// Figures shown under each profile in the profile choice (per 100 € of first-year spending).
pub fn profile_preview(ui: &AppWindow, f: &Fire) {
    let today = today();
    let start_age = f.age(today).unwrap_or(55).clamp(18, f.max_age - 1);
    let iwr = f.iwr / 100.0;
    let facts: Vec<slint::SharedString> = fire::Profile::CHOOSABLE
        .iter()
        .map(|&p| {
            let v = crate::backtest::preview(p, iwr, start_age, f.max_age);
            format!(
                "Su 100 € di spesa iniziale:\n• crisi nei primi anni: scende fino a {} €\n• mercati asfittici: in media {} €, a {} anni resta il {}% del capitale\n• mercati buoni: sale fino a {} €",
                fmt_num(v.crisis_min * 100.0, 0),
                fmt_num(v.stagnant_avg * 100.0, 0),
                f.max_age,
                fmt_num(v.stagnant_capital * 100.0, 0),
                fmt_num(v.good_max * 100.0, 0)
            )
            .into()
        })
        .collect();
    ui.set_profile_facts(ModelRc::new(VecModel::from(facts)));
    ui.set_profile_note(
        format!(
            "Cifre in euro di oggi dal backtest del README (sezione 1.10), con prelievo iniziale {}% e piano dai {} ai {} anni. \
             Non contano il minimo di spesa e la pensione: con il minimo la spesa non scende mai sotto la soglia che imposti.",
            fmt_num(f.iwr, 2),
            start_age,
            f.max_age
        )
        .into(),
    );
}

/// FIRE is always running: start it automatically and apply the yearly review on its fixed date,
/// but only once the portfolio has been re-imported and market data refreshed after that date.
/// Only acts on live prices. Returns a status message when something changed.
pub fn auto_advance(p: &mut Portfolio) -> Option<String> {
    if p.assets.is_empty() || p.assets.iter().any(|a| !a.live) {
        return None;
    }
    let today = today();
    let (_, t) = compute(p);
    if !p.fire.started() {
        if t.total <= 0.0 || p.fire.profile.is_none() {
            return None;
        }
        // Before FIRE: start only from the planned date, with a portfolio imported on or after it.
        if p.fire.pre_fire && (!p.fire.start_reached(today) || p.fire.start_import_needed(today).is_some()) {
            return None;
        }
        p.fire.pre_fire = false;
        let start = p.fire.start_date.unwrap_or(today);
        let cap = if p.fire.initial_capital > 0.0 { p.fire.initial_capital } else { t.total };
        fire::start(&mut p.fire, cap, start);
        p.fire.last_review = Some(fire::anniversary(start, today));
        return Some(format!(
            "FIRE in corso dal {}: capitale iniziale {}, spesa del primo anno {}",
            start.format("%d/%m/%Y"),
            fmt_eur(cap),
            fmt_eur(p.fire.spending)
        ));
    }
    if p.fire.review_due(today) && p.fire.review_blocker(today).is_none() {
        let rv = fire::review(&p.fire, p, t.total, today);
        fire::commit(&mut p.fire, &rv, today);
        return Some(format!("Revisione annuale applicata: {}", rv.summary));
    }
    None
}

/// Track the all-time-high of the total portfolio value.
pub fn track_ath(p: &mut Portfolio) {
    let (_, t) = compute(p);
    if t.total > p.fire.ath {
        p.fire.ath = t.total;
        p.fire.ath_date = today().format("%Y-%m-%d").to_string();
    }
}

/// Open the dialog the user has to answer now, if any: "already in FIRE?" on a fresh setup, the
/// profile when FIRE runs (or starts today) without one, then the import of the review or of the start.
pub fn ask_next(ui: &AppWindow, p: &Portfolio) {
    let f = &p.fire;
    let today = today();
    let question = !f.started() && !f.pre_fire && f.profile.is_none();
    let profile = !question && f.profile.is_none() && (f.started() || f.start_reached(today));
    ui.set_show_phase_question(question);
    ui.set_show_profile(profile);
    let fmt = |d: NaiveDate| d.format("%d/%m/%Y").to_string();
    let import = if question || profile {
        None
    } else if let Some(due) = f.import_needed(today) {
        Some((
            "È il momento della revisione annuale",
            format!(
                "La revisione del {} decide la spesa del prossimo anno e parte dal portafoglio reale di oggi. Importa \
                 l'export aggiornato oppure, se preferisci, aggiorna a mano quantità e liquidità in Configurazione e salva. \
                 Gli import fatti prima di quella data non valgono per la revisione.",
                fmt(due)
            ),
        ))
    } else {
        f.start_import_needed(today).map(|start| {
            (
                "È il momento di iniziare il FIRE",
                format!(
                    "Il FIRE inizia il {}: il capitale iniziale è il valore del portafoglio reale. Importa l'export \
                     aggiornato oppure, se preferisci, aggiorna a mano quantità e liquidità in Configurazione e salva. \
                     Gli import fatti prima di quella data non valgono.",
                    fmt(start)
                ),
            )
        })
    };
    ui.set_show_review_import(import.is_some());
    if let Some((title, text)) = import {
        ui.set_import_title(title.into());
        ui.set_import_text(text.into());
    }
}

/// Text of the FIRE page before FIRE.
fn pre_fire_text(f: &Fire, today: NaiveDate) -> String {
    match f.start_date {
        Some(d) if d > today => format!(
            "Inizio previsto il {}. Quel giorno l'app chiede il profilo di decumulo e il portafoglio aggiornato, poi \
             decide la spesa del primo anno. Puoi cambiare la data in Configurazione oppure iniziare adesso.",
            d.format("%d/%m/%Y")
        ),
        Some(d) => format!(
            "Il FIRE inizia il {}: scegli il profilo e importa il portafoglio aggiornato per partire.",
            d.format("%d/%m/%Y")
        ),
        None => "Quando sei pronto premi Inizia il FIRE oppure imposta in Configurazione la data di inizio, anche futura \
                 o passata (con una data passata indica anche il capitale iniziale)."
            .into(),
    }
}

pub fn update_fire_view(ui: &AppWindow, p: &Portfolio, data_status: &str) {
    let today = today();
    let (_, t) = compute(p);
    let value = t.total;
    let f = &p.fire;
    ui.set_pre_fire(f.pre_fire && !f.started());
    ui.set_pre_fire_text(pre_fire_text(f, today).into());
    ui.set_pre_fire_can_start(f.pre_fire && !f.started() && !f.start_date.is_some_and(|d| d <= today));
    let rv = fire::review(f, p, value, today);
    let cur = fire::current(f, value, today);
    let w_port = cur.withdrawal;
    let periods = f.frequency.periods();
    let period_need = w_port / periods;
    let plan = fire::plan(p, period_need);
    let started = f.started();
    let due = rv.due;

    let (age, age_sub) = match f.age(today) {
        None => ("—".to_string(), "imposta anno di nascita".to_string()),
        Some(a) if a >= f.pension_age => (format!("{a} anni"), "in pensione".to_string()),
        Some(a) => (format!("{a} anni"), format!("pensione tra {} anni ({})", f.pension_age - a, f.pension_age)),
    };

    let wr = rv.decision.wr;
    let params = f.params().for_year(f.age(today).unwrap_or(0), value, rv.cpi);
    let wr_sign = if !wr.is_finite() || wr > params.cut_line() {
        if started { -1 } else { 0 }
    } else if wr < params.raise_line() {
        1
    } else {
        0
    };
    let ath_sub = format!("ATH {}", fmt_eur(f.ath.max(value)));

    let inflation_sub = if f.inflation_override.is_some() {
        format!("manuale · dall'ultima revisione {}", spct(rv.infl))
    } else if f.inflation_period.is_empty() {
        "dato BCE non disponibile".into()
    } else {
        format!("HICP {} · dall'ultima rev. {}", f.inflation_period, spct(rv.infl))
    };

    let (ret, ret_sub, ret_sign): (String, String, i32) = match f.return_12m {
        Some(r) => (
            spct(r),
            match f.return_12m_stock {
                Some(s) => format!("azioni {}", spct(s)),
                None => "azioni n.d.".into(),
            },
            crate::sign(r),
        ),
        None => ("—".into(), "storico non disponibile".into(), 0),
    };

    let withdrawal_sub = if cur.pension > 0.0 {
        format!("spesa {} − pensione {}", fmt_eur(cur.spending), fmt_eur(cur.pension))
    } else {
        format!("spesa {} · {} del portafoglio", fmt_eur(cur.spending), pct(if value > 0.0 { w_port / value } else { 0.0 }))
    };

    let review_header = if started {
        format!(
            "Avvio {} · capitale iniziale {} · spesa iniziale {} · ultima revisione {} ({}) · prossima {}{} · ultimo import {}",
            d(&f.start_date),
            fmt_eur(f.initial_capital),
            fmt_eur(f.initial_spending),
            d(&f.last_review),
            f.last_branch.unwrap_or(Branch::FirstYear).label(),
            d(&f.next_review()),
            match (&rv.due, &rv.blocker) {
                (true, Some(_)) => " (DOVUTA — in attesa di import/dati)",
                (true, None) => " (DOVUTA)",
                _ => "",
            },
            d(&f.last_import)
        )
    } else {
        "In attesa dei prezzi aggiornati: il FIRE parte automaticamente con il valore attuale \
         (inizio, capitale iniziale e spesa in vigore modificabili in Configurazione)."
            .into()
    };

    let summary = if started && !due {
        format!("Anteprima con i valori di oggi — {} · si applica dal {}", rv.summary, d(&f.next_review()))
    } else {
        rv.summary.clone()
    };

    let mut warning = String::new();
    if plan.shortfall > 0.01 {
        warning = format!("Attenzione: mancano {} — portafoglio insufficiente per la rata.", fmt_eur(plan.shortfall));
    }
    if let (true, Some(b)) = (due, &rv.blocker) {
        if !warning.is_empty() {
            warning.push(' ');
        }
        warning.push_str(&format!("Revisione annuale dovuta: {b}."));
    }
    if !started {
        if !warning.is_empty() {
            warning.push(' ');
        }
        warning.push_str("Anteprima: in attesa dei prezzi aggiornati.");
    }

    let spendable = (p.settings.cash - f.min_cash).max(0.0);
    let installments = if period_need > 0.0 { spendable / period_need } else { 0.0 };
    let plan_note = format!(
        "Buffer di liquidità: rata {} di {} · la liquidità oltre il minimo ({}) copre {} rate. {}",
        f.frequency.label(),
        fmt_eur(period_need),
        fmt_eur(spendable),
        fmt_num(installments, 1),
        plan.note
    );

    let view = FireView {
        age: age.into(),
        age_sub: age_sub.into(),
        value: fmt_eur(value).into(),
        ath_sub: ath_sub.into(),
        wr: format!("WR {}", pct2(wr)).into(),
        wr_sign,
        limits: fmt_eur(rv.floor).into(),
        limits_sub: format!("massimo {}{}", fmt_eur(rv.ceiling), if rv.decision.floor_applied { " · MINIMO attivo" } else { "" }).into(),
        limits_sign: if rv.decision.floor_applied { -1 } else { 0 },
        inflation: format!("{}%", fmt_num(f.inflation(), 1)).into(),
        inflation_sub: inflation_sub.into(),
        ret12m: ret.into(),
        ret12m_sub: ret_sub.into(),
        ret12m_sign: ret_sign,
        withdrawal: fmt_eur(w_port).into(),
        withdrawal_sub: withdrawal_sub.into(),
        period_amount: fmt_eur(period_need).into(),
        period_sub: format!("rata {} (÷{})", f.frequency.label(), periods as i32).into(),
        review_header: review_header.into(),
        indexed: fmt_eur(rv.decision.indexed).into(),
        current: fmt_eur(cur.spending).into(),
        proposed: fmt_eur(rv.decision.spending).into(),
        summary: summary.into(),
        started,
        review_due: due,
        plan_title: format!("Vendite suggerite · rata {}", f.frequency.label()).into(),
        plan_need: fmt_eur(plan.need).into(),
        plan_cash: fmt_eur(plan.cash_used).into(),
        plan_raise: fmt_eur(plan.to_raise).into(),
        plan_note: plan_note.into(),
        plan_gross: fmt_eur(plan.gross).into(),
        plan_tax: fmt_eur(plan.tax).into(),
        plan_net: fmt_eur(plan.net).into(),
        plan_cash_after: fmt_eur(plan.cash_after).into(),
        plan_warning: warning.into(),
        data_status: data_status.into(),
    };
    ui.set_fire(view);
    ui.set_fire_freq(f.frequency.index());
    ui.set_fire_method_review(method_review(p, data_status).into());

    let rules: Vec<RuleRow> =
        rv.rules.iter().map(|r| RuleRow { title: r.title.clone().into(), detail: r.detail.clone().into(), state: r.state }).collect();
    ui.set_fire_rules(ModelRc::new(VecModel::from(rules)));

    let sales: Vec<SaleRow> = plan
        .sales
        .iter()
        .map(|s| {
            let a = &p.assets[s.index];
            SaleRow {
                name: a.name.clone().into(),
                ticker: a.ticker.clone().into(),
                kind: a.type_key().into(),
                units: fmt_qty(s.units).into(),
                price: fmt_num(s.price, 3).into(),
                gross: fmt_num(s.gross, 2).into(),
                tax: fmt_num(s.tax, 2).into(),
                net: fmt_num(s.net, 2).into(),
                reason: s.reason.clone().into(),
            }
        })
        .collect();
    ui.set_fire_sales(ModelRc::new(VecModel::from(sales)));
}

// ------------------------------------------------------------------ dynamic yearly review

/// Narrative review of the current FIRE year (shown under the static method description).
pub fn method_review(p: &Portfolio, data_status: &str) -> String {
    let today = today();
    let (_, t) = compute(p);
    let value = t.total;
    let f = &p.fire;
    let rv = fire::review(f, p, value, today);
    let cur = fire::current(f, value, today);
    let mut out: Vec<String> = Vec::new();
    let b = |s: String| format!("•  {s}");

    out.push(format!("Situazione al {}", today.format("%d/%m/%Y")));
    if f.started() {
        let start = f.start_date.unwrap();
        out.push(b(format!(
            "FIRE avviato il {} con {} (spesa del primo anno {}). Oggi il portafoglio vale {} ({} nominale).",
            start.format("%d/%m/%Y"),
            fmt_eur(f.initial_capital),
            fmt_eur(f.initial_spending),
            fmt_eur(value),
            spct(value / f.initial_capital.max(1.0) - 1.0)
        )));
        let last = f.last_review.unwrap_or(start);
        let next = f.next_review().unwrap_or(start);
        let total_days = (next - last).num_days().max(1) as f64;
        let elapsed = ((today - last).num_days().max(0) as f64).min(total_days);
        let frac = elapsed / total_days;
        out.push(b(format!(
            "Anno in corso dal {} al {} ({} trascorso), deciso con il ramo {}: spesa {} /anno, dal portafoglio {}{}. \
             Pro-quota circa {} già prelevati, {} da prelevare.",
            last.format("%d/%m/%Y"),
            next.format("%d/%m/%Y"),
            pct(frac),
            f.last_branch.unwrap_or(Branch::FirstYear).label(),
            fmt_eur(cur.spending),
            fmt_eur(cur.withdrawal),
            if cur.pension > 0.0 { format!(" (pensione {})", fmt_eur(cur.pension)) } else { String::new() },
            fmt_eur(cur.withdrawal * frac),
            fmt_eur(cur.withdrawal * (1.0 - frac))
        )));
        out.push(b(
            "Quanto hai speso davvero non entra nella regola: alla revisione conta solo il portafoglio reale \
             (nuovo import). Se hai speso meno, il portafoglio è più alto e il WR più basso."
                .into(),
        ));
    } else {
        out.push(b(format!(
            "FIRE non ancora avviato. Avviandolo oggi: capitale iniziale {} e prelievo iniziale {}%, spesa del primo anno {}.",
            fmt_eur(value),
            fmt_num(f.iwr, 2),
            fmt_eur(rv.decision.spending)
        )));
    }

    out.push(String::new());
    out.push("Mercato e inflazione".into());
    out.push(b(format!(
        "Inflazione Italia {}% ({}). Indice cumulato dall'avvio {}, inflazione dall'ultima revisione {}.",
        fmt_num(f.inflation(), 1),
        if f.inflation_override.is_some() { "valore manuale".to_string() } else { format!("HICP {}", f.inflation_period) },
        fmt_num(rv.cpi, 4),
        spct(rv.infl)
    )));
    match f.return_12m {
        Some(r) => out.push(b(format!(
            "Rendimento a 12 mesi delle posizioni attuali {} (azioni {}).",
            spct(r),
            f.return_12m_stock.map(spct).unwrap_or("n.d.".into())
        ))),
        None => out.push(b("Rendimento a 12 mesi non disponibile (premi «Aggiorna inflazione e storico»).".into())),
    }

    out.push(String::new());
    out.push("Allocazione attuale vs target".into());
    let invested: f64 = p.assets.iter().map(|a| a.last_price * a.quantity).sum();
    for k in [AssetKind::Stock, AssetKind::Bond, AssetKind::Gold] {
        let cv: f64 = p.assets.iter().filter(|a| a.kind == k).map(|a| a.last_price * a.quantity).sum();
        let share = if invested > 0.0 { cv / invested } else { 0.0 };
        let target = f.target(k);
        out.push(b(format!(
            "{}: {} ({}) — target {}{}",
            fire::k_it(k),
            fmt_eur(cv),
            pct(share),
            pct(target),
            if f.targets_set() { format!(", scarto {} punti", fmt_signed((share - target) * 100.0, 1)) } else { String::new() }
        )));
    }
    out.push(b(format!(
        "Liquidità {} (minimo {}): copre circa {} mesi di prelievo.",
        fmt_eur(p.settings.cash),
        fmt_eur(f.min_cash),
        fmt_num(if cur.withdrawal > 0.0 { (p.settings.cash - f.min_cash).max(0.0) / (cur.withdrawal / 12.0) } else { 0.0 }, 1)
    )));

    out.push(String::new());
    out.push(if f.started() {
        format!("Se la revisione si facesse oggi{}", if rv.due { " (è dovuta)" } else { " (anteprima)" })
    } else {
        "Anteprima della prima revisione".into()
    });
    for r in &rv.rules {
        let mark = match r.state {
            1 => "[favorevole]",
            -1 => "[attenzione]",
            _ => "[—]",
        };
        out.push(b(format!("{} {}: {}", r.title, mark, r.detail)));
    }
    out.push(b(format!("Esito: {}.", rv.summary)));
    if !data_status.is_empty() {
        out.push(String::new());
        out.push(format!("Fonte dati: {data_status}"));
    }
    out.join("\n")
}

// ------------------------------------------------------------------ market data job

pub struct FireData {
    pub inflation: Result<Inflation, String>,
    /// Per-asset weekly history (EUR), by asset index.
    pub history: Vec<(usize, Result<Vec<(i64, f64)>, String>)>,
}

pub fn fetch(tickers: Vec<(usize, String)>) -> FireData {
    let inflation = crate::inflation::fetch();
    let mut client = yahoo::Client::new();
    let history = tickers.into_iter().filter(|(_, t)| !t.is_empty()).map(|(i, t)| (i, client.history(&t))).collect();
    FireData { inflation, history }
}

/// Apply fetched data to the portfolio. Returns (status line, errors).
pub fn apply(p: &mut Portfolio, data: FireData, cache: &mut Option<Inflation>) -> (String, Vec<String>) {
    let mut errors = Vec::new();
    let mut parts = Vec::new();
    let mut inflation_ok = false;
    let mut history_ok = false;
    match data.inflation {
        Ok(inf) => {
            p.fire.inflation_rate = inf.rate;
            p.fire.inflation_period = inf.rate_period.clone();
            if let Some((period, idx)) = inf.latest_index() {
                p.fire.cpi_latest = idx;
                p.fire.cpi_latest_period = period;
            }
            sync_cpi(&mut p.fire, &inf);
            parts.push(format!("inflazione {} ({})", fmt_num(inf.rate, 1) + "%", inf.rate_period));
            *cache = Some(inf);
            inflation_ok = true;
        }
        Err(e) => errors.push(format!("inflazione BCE: {e}")),
    }

    // Weekly portfolio value reconstructed with current quantities.
    let now = Local::now().timestamp();
    let year_ago = now - 365 * 86400;
    let mut series: Vec<(usize, Vec<(i64, f64)>)> = Vec::new();
    for (i, h) in data.history {
        match h {
            Ok(v) if !v.is_empty() => series.push((i, v)),
            Ok(_) => errors.push(format!("{}: storico vuoto", p.assets[i].ticker)),
            Err(e) => errors.push(format!("storico {}: {e}", p.assets[i].ticker)),
        }
    }
    if !series.is_empty() {
        let week = |t: i64| t / (7 * 86400);
        let mut weeks: BTreeMap<i64, Vec<(usize, f64)>> = BTreeMap::new();
        for (i, v) in &series {
            for (t, c) in v {
                weeks.entry(week(*t)).or_default().push((*i, *c));
            }
        }
        let n_assets = p.assets.len();
        let mut last: Vec<Option<f64>> = vec![None; n_assets];
        let mut best = (0.0f64, 0i64);
        for (w, obs) in &weeks {
            for (i, c) in obs {
                last[*i] = Some(*c);
            }
            if last.iter().enumerate().all(|(i, l)| l.is_some() || p.assets[i].quantity == 0.0 || !series.iter().any(|s| s.0 == i)) {
                let v: f64 = last.iter().enumerate().map(|(i, l)| l.unwrap_or(0.0) * p.assets[i].quantity).sum::<f64>()
                    + p.settings.cash;
                if v > best.0 {
                    best = (v, *w);
                }
            }
        }
        if best.0 > p.fire.ath {
            p.fire.ath = best.0;
            p.fire.ath_date = chrono::DateTime::from_timestamp(best.1 * 7 * 86400, 0)
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
        }
        // 12-month return of the current holdings (whole portfolio and equities only).
        let (mut then, mut nowv, mut then_s, mut now_s) = (0.0, 0.0, 0.0, 0.0);
        for (i, v) in &series {
            let a = &p.assets[*i];
            if let Some((_, c)) = v.iter().rev().find(|(t, _)| *t <= year_ago) {
                then += c * a.quantity;
                nowv += a.last_price * a.quantity;
                if a.kind == AssetKind::Stock {
                    then_s += c * a.quantity;
                    now_s += a.last_price * a.quantity;
                }
            }
        }
        if then > 0.0 {
            p.fire.return_12m = Some(nowv / then - 1.0);
            parts.push(format!("12 mesi {}", spct(nowv / then - 1.0)));
            history_ok = true;
        }
        if then_s > 0.0 {
            p.fire.return_12m_stock = Some(now_s / then_s - 1.0);
            parts.push(format!("azioni {}", spct(now_s / then_s - 1.0)));
        }
        parts.push(format!("ATH {}", fmt_eur(p.fire.ath)));
    }
    if inflation_ok && history_ok {
        p.fire.data_date = Some(today());
    }
    track_ath(p);
    (format!("Dati FIRE: {}", parts.join(" · ")), errors)
}

/// Re-anchor the start CPI to the configured start month using the index series.
pub fn sync_cpi(f: &mut Fire, inf: &Inflation) {
    if let Some(sd) = f.start_date {
        if let Some(v) = inf.index_at(sd) {
            f.cpi_start = v;
        }
    }
}

// ------------------------------------------------------------------ config fields

pub fn fill_config(ui: &AppWindow, f: &Fire) {
    let n = |v: f64| if v == 0.0 { String::new() } else { v.to_string() };
    ui.set_cfg_birth_year(if f.birth_year > 0 { f.birth_year.to_string() } else { String::new() }.into());
    ui.set_cfg_iwr(f.iwr.to_string().into());
    ui.set_cfg_profile(f.profile.map(|p| p.label()).unwrap_or("da scegliere").into());
    ui.set_cfg_floor(f.floor_monthly.to_string().into());
    ui.set_cfg_pension(f.pension_monthly.to_string().into());
    ui.set_cfg_pension_age(f.pension_age.to_string().into());
    ui.set_cfg_inflation(f.inflation_override.map(|v| v.to_string()).unwrap_or_default().into());
    ui.set_cfg_min_cash(f.min_cash.to_string().into());
    ui.set_cfg_start_date(f.start_date.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default().into());
    ui.set_cfg_initial(n((f.initial_capital * 100.0).round() / 100.0).into());
    ui.set_cfg_withdrawal(n((f.spending * 100.0).round() / 100.0).into());
    ui.set_cfg_t_stock(f.target_stock.to_string().into());
    ui.set_cfg_t_bond(f.target_bond.to_string().into());
    ui.set_cfg_t_gold(f.target_gold.to_string().into());
}

/// Restart the decision path from year 1 with capital `cap` (keeps the start date).
fn restart_year_one(f: &mut Fire, cap: f64) {
    f.initial_capital = cap;
    f.initial_spending = f.first_spending(cap, f.start_date.unwrap_or_else(today));
    f.iwr_start = f.iwr / 100.0;
    f.spending = f.initial_spending;
    f.cpi_review = 1.0;
    f.last_branch = Some(Branch::FirstYear);
    f.last_wr = None;
}

/// Read FIRE configuration fields into `f`. `value` = current total portfolio value.
pub fn read_config(ui: &AppWindow, f: &mut Fire, value: f64, inf: Option<&Inflation>) -> Result<(), String> {
    let num = |label: &str, s: slint::SharedString| -> Result<f64, String> {
        if s.trim().is_empty() {
            return Ok(0.0);
        }
        crate::portfolio::parse_num(&s).ok_or_else(|| format!("Valore non valido per {label}: '{s}'"))
    };
    let birth = num("anno di nascita", ui.get_cfg_birth_year())? as i32;
    if birth != 0 && !(1900..=2100).contains(&birth) {
        return Err(format!("Anno di nascita non valido: {birth}"));
    }
    f.birth_year = birth;
    let old_iwr = f.iwr;
    f.iwr = num("prelievo iniziale", ui.get_cfg_iwr())?;
    f.floor_monthly = num("spesa minima mensile", ui.get_cfg_floor())?;
    f.pension_monthly = num("pensione mensile", ui.get_cfg_pension())?;
    let age = num("età pensione", ui.get_cfg_pension_age())? as i32;
    f.pension_age = if age > 0 { age } else { 67 };
    let infl = ui.get_cfg_inflation();
    f.inflation_override = if infl.trim().is_empty() { None } else { Some(num("inflazione", infl)?) };
    f.min_cash = num("liquidità minima", ui.get_cfg_min_cash())?;
    f.target_stock = num("target azioni", ui.get_cfg_t_stock())?;
    f.target_bond = num("target bond", ui.get_cfg_t_bond())?;
    f.target_gold = num("target oro", ui.get_cfg_t_gold())?;
    if f.target_stock + f.target_bond + f.target_gold > 0.0
        && ((f.target_stock + f.target_bond + f.target_gold) - 100.0).abs() > 0.5
    {
        return Err("L'allocazione target deve sommare a 100%".into());
    }
    if f.iwr <= 0.0 || f.iwr > 20.0 {
        f.iwr = old_iwr;
        return Err("Il prelievo iniziale deve essere tra 0 e 20%".into());
    }
    if f.floor_monthly < 0.0 {
        return Err("La spesa minima non può essere negativa".into());
    }

    let sd = ui.get_cfg_start_date();
    let new_start = if sd.trim().is_empty() {
        None
    } else {
        Some(fire::parse_date(&sd).ok_or_else(|| format!("Data inizio FIRE non valida: '{sd}' (usa AAAA-MM-GG)"))?)
    };
    let initial = num("capitale iniziale", ui.get_cfg_initial())?;
    let spending = num("spesa in vigore", ui.get_cfg_withdrawal())?;
    let today = today();
    let future = new_start.is_some_and(|s| s > today);
    if future && f.started() {
        return Err("Il FIRE è già in corso: la data di inizio non può essere nel futuro".into());
    }
    if !f.started() && (f.pre_fire || future) {
        // Before FIRE: keep the planned date (past or future) and the capital typed by hand.
        // The start happens in auto_advance once the date has come.
        f.pre_fire = true;
        f.start_date = new_start;
        f.initial_capital = initial.max(0.0);
        if let Some(inf) = inf {
            sync_cpi(f, inf);
        }
        return Ok(());
    }
    match (f.start_date, new_start) {
        (_, None) => {
            // Empty date: FIRE restarts automatically from today's value at the next price update.
            f.start_date = None;
            f.initial_capital = 0.0;
            f.initial_spending = 0.0;
            f.spending = 0.0;
            f.last_review = None;
            f.last_branch = None;
            f.last_wr = None;
            f.cpi_review = 1.0;
        }
        (None, Some(s)) => {
            let cap = if initial > 0.0 { initial } else { value };
            fire::start(f, cap, s);
            f.last_review = Some(fire::anniversary(s, today));
        }
        (Some(old), Some(s)) => {
            if old != s {
                f.start_date = Some(s);
                // The current year counts as already decided: next review on the next anniversary.
                f.last_review = Some(fire::anniversary(s, today));
            }
            let year_one = f.last_branch.map(|b| b == Branch::FirstYear).unwrap_or(true);
            if initial > 0.0 && (initial - f.initial_capital).abs() > 0.005 {
                // New initial capital: the decision path restarts from year 1.
                restart_year_one(f, initial);
            } else if year_one && (f.iwr - old_iwr).abs() > 1e-9 {
                // IWR changed during year 1: recompute the first-year spending (and the locked IWR).
                restart_year_one(f, f.initial_capital);
            } else if !year_one && (f.iwr - old_iwr).abs() > 1e-9 {
                // After year 1 the IWR is locked: it is the base of the guardrails.
                f.iwr = old_iwr;
                if spending > 0.0 && (spending - f.spending).abs() > 0.005 {
                    f.spending = spending;
                }
            } else if spending > 0.0 && (spending - f.spending).abs() > 0.005 {
                // Manual reset of S (e.g. a permanent change of lifestyle).
                f.spending = spending;
            }
        }
    }
    if let Some(inf) = inf {
        sync_cpi(f, inf);
    }
    Ok(())
}
