//! Backtest of the decumulation profiles on synthetic scenarios (`decumulofire --backtest`).
//!
//! Every scenario is a sequence of yearly *real* returns of a balanced portfolio (about 60% stocks,
//! 40% bonds) plus the yearly inflation. The rule decides at the start of each year, the withdrawal
//! leaves the portfolio, then the portfolio earns the nominal return of the year. Taxes, costs and
//! the sale rules are not simulated: the results compare the profiles, they do not forecast.

use crate::fire::{first_year, guardrail, Branch, Dwz, Params, Profile, DEFAULT_MAX_AGE, DEFAULT_RESERVE_YEARS, DWZ_RETURN};
use std::fmt::Write as _;

const START_AGE: i32 = 55;
const YEARS: usize = (DEFAULT_MAX_AGE - START_AGE) as usize;

/// Inputs of a simulation (amounts in real euros).
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    pub capital: f64,
    pub iwr: f64,
    pub floor: f64,
    pub pension: f64,
    pub pension_age: i32,
    pub start_age: i32,
    pub max_age: i32,
    /// Die with zero: years of minimum spending (minus pension) left at `max_age`.
    pub reserve_years: f64,
}

impl Default for Setup {
    /// The example of the README.
    fn default() -> Self {
        Setup {
            capital: 1_000_000.0,
            iwr: 0.035,
            floor: 25_200.0,
            pension: 7_200.0,
            pension_age: 67,
            start_age: START_AGE,
            max_age: DEFAULT_MAX_AGE,
            reserve_years: DEFAULT_RESERVE_YEARS,
        }
    }
}

/// One scenario: name, description and (real return, inflation) per year, in percent.
pub struct Scenario {
    pub name: &'static str,
    pub description: &'static str,
    pub years: Vec<(f64, f64)>,
}

/// Ten "normal" years: average real return 3,5%, with two negative years.
const NORMAL: [f64; 10] = [7.0, 4.0, -5.0, 11.0, 3.0, 6.0, -3.0, 8.0, 1.0, 3.0];
const CRASH: [f64; 5] = [-18.0, -12.0, -8.0, 15.0, 10.0];

fn normal(n: usize, shift: f64, infl: f64) -> Vec<(f64, f64)> {
    (0..n).map(|i| (NORMAL[i % NORMAL.len()] + shift, infl)).collect()
}

fn fill(mut v: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let rest = normal(YEARS.saturating_sub(v.len()), 0.0, 2.0);
    v.extend(rest);
    v.truncate(YEARS);
    v
}

pub fn scenarios() -> Vec<Scenario> {
    let crash: Vec<(f64, f64)> = CRASH.iter().map(|r| (*r, 2.0)).collect();
    vec![
        Scenario {
            name: "Mercati nella media",
            description: "dieci anni tipici ripetuti: rendimento reale medio 3,5% e inflazione 2%",
            years: fill(vec![]),
        },
        Scenario {
            name: "Crisi iniziale",
            description: "tre anni di ribassi subito dopo l'inizio (−18%, −12%, −8% reali) e due anni di ripresa, poi mercati nella media",
            years: fill(crash.clone()),
        },
        Scenario {
            name: "Crisi dopo 10 anni",
            description: "dieci anni nella media, poi la stessa crisi a 65 anni, poi di nuovo mercati nella media",
            years: fill([normal(10, 0.0, 2.0), crash].concat()),
        },
        Scenario {
            name: "Prosperità",
            description: "mercati nella media con 3 punti in più ogni anno: rendimento reale medio 6,5%",
            years: normal(YEARS, 3.0, 2.0),
        },
        Scenario {
            name: "Mercati asfittici",
            description: "38 anni di stagnazione: rendimento reale medio 0,5%, inflazione 1,5%",
            years: normal(YEARS, -3.0, 1.5),
        },
        Scenario {
            name: "Stagflazione",
            description: "otto anni con inflazione tra 5% e 14% e rendimenti reali negativi (come gli anni '70), poi mercati nella media",
            years: fill(
                [(-6.0, 7.0), (-10.0, 9.0), (2.0, 12.0), (-8.0, 14.0), (4.0, 11.0), (-5.0, 9.0), (6.0, 7.0), (-2.0, 5.0)]
                    .to_vec(),
            ),
        },
    ]
}

/// Results of one profile on one scenario. Amounts in real euros (money at the start).
#[derive(Debug, Clone)]
pub struct Outcome {
    pub avg_spending: f64,
    pub min_spending: f64,
    pub max_spending: f64,
    pub cuts: usize,
    pub floor_years: usize,
    /// Real capital at the end (age 93), 0 if depleted.
    pub final_capital: f64,
    /// Age at which the portfolio could no longer pay the withdrawal.
    pub depleted_at: Option<i32>,
}

fn params(profile: Profile, u: &Setup) -> Params {
    let rules = profile.rules();
    let initial = u.iwr * u.capital;
    let dwz = (profile == Profile::DieWithZero)
        .then(|| Dwz { rate: DWZ_RETURN, reserve_real: u.reserve_years * (u.floor - u.pension).max(0.0) });
    Params {
        dwz,
        base: u.iwr,
        initial_spending: initial,
        floor_real: u.floor,
        ceiling_real: rules.ceiling_mult * initial,
        pension_real: u.pension,
        pension_age: u.pension_age,
        iwr: u.iwr,
        rules,
        max_age: u.max_age,
    }
}

/// Simulate `profile` on scenario `s`. The scenario years run from `u.start_age` (at most to `u.max_age`).
pub fn run(profile: Profile, s: &Scenario, u: &Setup) -> Outcome {
    let p = params(profile, u);
    let years = usize::try_from(u.max_age - u.start_age).unwrap_or(0).clamp(1, s.years.len());
    let mut value = u.capital;
    let mut cpi = 1.0;
    let mut prev: Option<(f64, f64)> = None; // nominal return and inflation of the year just closed
    let mut spending_prev = 0.0;
    let (mut sum, mut min, mut max) = (0.0, f64::INFINITY, 0.0_f64);
    let (mut cuts, mut floor_years) = (0, 0);
    let mut depleted_at = None;
    for (i, &(real, infl)) in s.years.iter().take(years).enumerate() {
        let age = u.start_age + i as i32;
        let d = match prev {
            None => first_year(&p, age),
            Some((nominal, infl_prev)) => guardrail(&p, spending_prev, cpi, infl_prev, value, nominal, age),
        };
        spending_prev = d.spending;
        cuts += usize::from(d.branch == Branch::Cut);
        floor_years += usize::from(d.floor_applied);
        // What can really be spent: the pension plus what is left in the portfolio.
        let paid = d.withdrawal.min(value);
        if paid < d.withdrawal - 0.005 && depleted_at.is_none() {
            depleted_at = Some(age);
        }
        let real_spent = (paid + d.pension) / cpi;
        sum += real_spent;
        min = min.min(real_spent);
        max = max.max(real_spent);
        value -= paid;
        let nominal = (1.0 + real / 100.0) * (1.0 + infl / 100.0) - 1.0;
        value *= 1.0 + nominal;
        cpi *= 1.0 + infl / 100.0;
        prev = Some((nominal, infl / 100.0));
    }
    Outcome {
        avg_spending: sum / years as f64,
        min_spending: min,
        max_spending: max,
        cuts,
        floor_years,
        final_capital: value / cpi,
        depleted_at,
    }
}

fn k(v: f64) -> String {
    crate::fmt_eur(v.round()).replace(",00", "")
}

/// Markdown tables for the README.
pub fn report() -> String {
    let u = Setup::default();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Ipotesi: capitale iniziale {}, {} anni, prelievo iniziale (IWR) 3,5% = {}/anno, minimo {}/anno, \
         pensione {}/anno da {} anni, piano fino a {} anni. Importi in euro reali (di inizio FIRE).\n",
        k(u.capital),
        u.start_age,
        k(u.iwr * u.capital),
        k(u.floor),
        k(u.pension),
        u.pension_age,
        u.max_age
    );
    let _ = writeln!(
        out,
        "Die with zero punta a lasciare a {} anni {} anni di minimo non coperto dalla pensione ({}).\n",
        u.max_age,
        u.reserve_years,
        k(u.reserve_years * (u.floor - u.pension).max(0.0))
    );
    let profiles = [Profile::Prudent, Profile::Classic, Profile::Dynamic, Profile::DieWithZero];
    for s in scenarios() {
        let _ = writeln!(out, "#### {}\n\n{}.\n", s.name, upper_first(s.description));
        let _ = writeln!(out, "| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a {} anni |", DEFAULT_MAX_AGE);
        let _ = writeln!(out, "|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|");
        for p in profiles {
            let o = run(p, &s, &u);
            let _ = writeln!(
                out,
                "| {:<13} | {} | {} | {} | {} | {} | {} |",
                p.label(),
                k(o.avg_spending),
                k(o.min_spending),
                k(o.max_spending),
                o.cuts,
                o.floor_years,
                match o.depleted_at {
                    Some(a) => format!("**esaurito a {a} anni**"),
                    None => k(o.final_capital),
                }
            );
        }
        out.push('\n');
    }
    out
}

/// What a profile does, in percent of the first-year spending (and of the initial capital), for the
/// profile choice: no floor and no pension, so only the rule itself counts.
#[derive(Debug, Clone, Copy)]
pub struct Preview {
    /// Lowest real spending with a crisis in the first years.
    pub crisis_min: f64,
    /// Average real spending with stagnant markets.
    pub stagnant_avg: f64,
    /// Real capital left at the end with stagnant markets.
    pub stagnant_capital: f64,
    /// Highest real spending with good markets.
    pub good_max: f64,
}

pub fn preview(profile: Profile, iwr: f64, start_age: i32, max_age: i32) -> Preview {
    let u = Setup { capital: 100.0, iwr, floor: 0.0, pension: 0.0, pension_age: 200, start_age, max_age, reserve_years: 0.0 };
    let all = scenarios();
    let initial = iwr * u.capital;
    let crisis = run(profile, &all[1], &u);
    let good = run(profile, &all[3], &u);
    let stagnant = run(profile, &all[4], &u);
    Preview {
        crisis_min: crisis.min_spending / initial,
        stagnant_avg: stagnant.avg_spending / initial,
        stagnant_capital: stagnant.final_capital / u.capital,
        good_max: good.max_spending / initial,
    }
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_cover_the_whole_plan() {
        for s in scenarios() {
            assert_eq!(s.years.len(), YEARS, "{}", s.name);
        }
    }

    #[test]
    fn floor_is_kept_while_the_portfolio_lasts() {
        for s in scenarios() {
            for p in [Profile::Prudent, Profile::Classic, Profile::Dynamic, Profile::DieWithZero] {
                let o = run(p, &s, &Setup::default());
                if o.depleted_at.is_none() {
                    assert!(o.min_spending >= Setup::default().floor - 1.0, "{} {}: {}", s.name, p.label(), o.min_spending);
                }
            }
        }
    }

    #[test]
    fn prudent_keeps_more_capital_after_an_early_crisis() {
        let s = &scenarios()[1];
        let prudent = run(Profile::Prudent, s, &Setup::default());
        let dynamic = run(Profile::Dynamic, s, &Setup::default());
        assert!(prudent.final_capital > dynamic.final_capital);
        assert!(prudent.avg_spending < dynamic.avg_spending);
    }

    #[test]
    fn die_with_zero_spends_the_capital_without_running_out() {
        let u = Setup::default();
        let reserve = u.reserve_years * (u.floor - u.pension);
        let plain = run(Profile::Classic, &scenarios()[0], &u);
        let zero = run(Profile::DieWithZero, &scenarios()[0], &u);
        assert!(zero.avg_spending > plain.avg_spending * 1.2, "{}", zero.avg_spending);
        assert!(zero.final_capital < plain.final_capital / 3.0 && zero.final_capital > reserve, "{}", zero.final_capital);
        // With the 3% target a crisis at the start is absorbed without sitting at the minimum.
        assert_eq!(run(Profile::DieWithZero, &scenarios()[1], &u).floor_years, 0);
        for s in scenarios() {
            assert!(run(Profile::DieWithZero, &s, &u).depleted_at.is_none(), "{}", s.name);
        }
    }

    #[test]
    fn preview_orders_the_profiles() {
        let p = |pr| preview(pr, 0.035, 55, DEFAULT_MAX_AGE);
        let (prudent, classic, dynamic) = (p(Profile::Prudent), p(Profile::Classic), p(Profile::Dynamic));
        assert!(prudent.crisis_min <= classic.crisis_min && classic.crisis_min <= dynamic.crisis_min);
        assert!(prudent.good_max < classic.good_max && classic.good_max < dynamic.good_max);
        assert!(prudent.stagnant_capital > dynamic.stagnant_capital);
        assert!(prudent.stagnant_avg < dynamic.stagnant_avg);
    }
}
