//! FIRE engine: decumulation rule "Guardrail + minimo" (Guyton-Klinger guardrails relative to the initial
//! withdrawal rate, three profiles, real floor) and tax-aware sale planner.
//!
//! The rule decides once a year, on a fixed review date, the total yearly spending S
//! (portfolio withdrawal + pension, nominal euros). It always starts from the *real*
//! portfolio value P at the review (fresh import), while S_prev is the rule's own previous
//! decision: what was actually spent only shows up through P.

use crate::portfolio::{AssetKind, Portfolio};
use chrono::{Datelike, Months, NaiveDate};
use std::fmt::Write as _;

// ------------------------------------------------------------------ profiles (Guyton-Klinger)

/// Default last age of the plan: cuts stop in the last `END_YEARS` years (profiles with `protect_end`).
pub const DEFAULT_MAX_AGE: i32 = 93;
/// Years before `max_age` in which the capital preservation (cut) rule no longer applies.
pub const END_YEARS: i32 = 15;
/// Drift (absolute share) that triggers a full rebalance.
pub const BAND_REBALANCE: f64 = 0.05;
/// Initial withdrawal rates above this get a warning: with guardrails relative to the IWR a high
/// starting rate also moves the cut threshold up.
pub const IWR_WARNING: f64 = 0.045;
/// Minimum spending above this share of the first-year spending: the cuts stop early (see README 1.11).
pub const FLOOR_WARNING: f64 = 0.75;


/// Die with Zero: the guardrails follow an amortization target that takes the portfolio down to a
/// reserve at `max_age`, instead of the fixed IWR.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dwz {
    /// Real return expected for the target (`DWZ_RETURN`).
    pub rate: f64,
    /// Real reserve left at `max_age`.
    pub reserve_real: f64,
}

/// Real return expected by the Die with Zero target: prudent against the about 5% of a balanced
/// portfolio in history (README 1.11), high enough not to push the spending to the last years.
pub const DWZ_RETURN: f64 = 0.03;

/// Default years of minimum spending (not covered by the pension) kept as reserve at `max_age`.
pub const DEFAULT_RESERVE_YEARS: f64 = 4.0;

/// Withdrawal rate (withdrawal at the start of each year) that takes a portfolio to `reserve_share`
/// of its value in `years` years with real return `rate`.
pub fn amortization_rate(rate: f64, years: f64, reserve_share: f64) -> f64 {
    let years = years.max(1.0);
    let v = 1.0 / (1.0 + rate);
    let annuity = if rate.abs() < 1e-9 { years } else { (1.0 - v.powf(years)) / (1.0 - v) };
    ((1.0 - reserve_share * v.powf(years)).max(0.0) / annuity).clamp(0.0, 1.0)
}

/// Guardrail parameters of a profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// Cut when WR is above this multiple of the base rate (IWR or Die with Zero target).
    pub cut: f64,
    /// Cut applied to the previous year's spending.
    pub cut_pct: f64,
    /// No indexation when the year was negative and WR is above this multiple of the base rate.
    pub freeze_after_loss: Option<f64>,
    /// Raise when WR is below this multiple of the base rate.
    pub raise: f64,
    /// Raise applied on top of the indexed spending.
    pub raise_pct: f64,
    /// Real ceiling as a multiple of the first-year spending.
    pub ceiling_mult: f64,
    /// No cuts in the last `END_YEARS` years before `max_age`.
    pub protect_end: bool,
}

/// Decumulation profile, chosen once when FIRE starts. `DieWithZero` is the Classic rule with the
/// thresholds measured against an amortization target that ends at `max_age` (see `Dwz`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Prudent,
    Classic,
    Dynamic,
    DieWithZero,
}

impl Profile {
    /// Profiles offered when FIRE starts.
    pub const CHOOSABLE: [Profile; 4] = [Profile::Prudent, Profile::Classic, Profile::Dynamic, Profile::DieWithZero];

    pub fn rules(&self) -> Rules {
        match self {
            Profile::Prudent => Rules {
                cut: 1.15,
                cut_pct: 0.10,
                freeze_after_loss: Some(1.0),
                raise: 0.75,
                raise_pct: 0.05,
                ceiling_mult: 1.30,
                protect_end: false,
            },
            Profile::Classic => Rules {
                cut: 1.20,
                cut_pct: 0.10,
                freeze_after_loss: Some(1.0),
                raise: 0.80,
                raise_pct: 0.10,
                ceiling_mult: 1.50,
                protect_end: true,
            },
            Profile::Dynamic => Rules {
                cut: 1.25,
                cut_pct: 0.05,
                freeze_after_loss: None,
                raise: 0.85,
                raise_pct: 0.10,
                ceiling_mult: 1.75,
                protect_end: true,
            },
            // Classic thresholds on the Die with Zero target, ceiling 300% and cuts until the end:
            // the capital is planned to reach the reserve, so the last years need the brake most.
            Profile::DieWithZero => Rules { ceiling_mult: 3.0, protect_end: false, ..Profile::Classic.rules() },
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Profile::Prudent => "Prudente",
            Profile::Classic => "Classica",
            Profile::Dynamic => "Dinamica",
            Profile::DieWithZero => "Die with zero",
        }
    }
    pub fn key(&self) -> &'static str {
        match self {
            Profile::Prudent => "prudente",
            Profile::Classic => "classica",
            Profile::Dynamic => "dinamica",
            Profile::DieWithZero => "die-with-zero",
        }
    }
    pub fn parse(s: &str) -> Option<Profile> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "prudente" | "prudent" => Profile::Prudent,
            "classica" | "classic" => Profile::Classic,
            "dinamica" | "dynamic" => Profile::Dynamic,
            "die-with-zero" | "diewithzero" | "die with zero" | "dwz" => Profile::DieWithZero,
            _ => return None,
        })
    }
    pub fn from_index(i: i32) -> Option<Profile> {
        Profile::CHOOSABLE.get(usize::try_from(i).ok()?).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    FirstYear,
    Cut,
    Freeze,
    Prosperity,
    Index,
}

impl Branch {
    pub fn label(&self) -> &'static str {
        match self {
            Branch::FirstYear => "PRIMO ANNO",
            Branch::Cut => "TAGLIO",
            Branch::Freeze => "CONGELA",
            Branch::Prosperity => "PROSPERITÀ",
            Branch::Index => "INDICIZZA",
        }
    }
    pub fn key(&self) -> &'static str {
        match self {
            Branch::FirstYear => "first",
            Branch::Cut => "cut",
            Branch::Freeze => "freeze",
            Branch::Prosperity => "prosperity",
            Branch::Index => "index",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "first" => Branch::FirstYear,
            "cut" => Branch::Cut,
            "freeze" => Branch::Freeze,
            "prosperity" => Branch::Prosperity,
            "index" => Branch::Index,
            _ => return None,
        })
    }
}

/// Inputs of the rule, all amounts in real euros (today's money at FIRE start).
#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub initial_spending: f64,
    pub floor_real: f64,
    pub ceiling_real: f64,
    pub pension_real: f64,
    pub pension_age: i32,
    /// Initial withdrawal rate (ratio): the base of the guardrails.
    pub iwr: f64,
    pub rules: Rules,
    /// Last age of the plan (see `END_YEARS`).
    pub max_age: i32,
    /// Die with Zero plan, None = guardrails on the fixed IWR.
    pub dwz: Option<Dwz>,
    /// Base rate of the year for the thresholds: the IWR, or the Die with Zero target (see `for_year`).
    pub base: f64,
}

impl Params {
    /// Parameters of the decision at `age` with portfolio `value` (nominal) and cumulative index `cpi`:
    /// with Die with Zero the base becomes the amortization target of the remaining years.
    pub fn for_year(&self, age: i32, value: f64, cpi: f64) -> Params {
        let mut q = *self;
        if let (Some(d), true) = (self.dwz, age > 0) {
            let real = value / cpi.max(1e-9);
            let share = if real > 0.0 { d.reserve_real / real } else { 1.0 };
            q.base = amortization_rate(d.rate, f64::from(self.max_age - age), share);
        }
        q
    }
    /// WR above which spending is cut.
    pub fn cut_line(&self) -> f64 {
        self.rules.cut * self.base
    }
    /// WR below which spending is raised.
    pub fn raise_line(&self) -> f64 {
        self.rules.raise * self.base
    }
    /// WR above which spending is not indexed after a negative year, if the profile has it.
    pub fn freeze_after_loss_line(&self) -> Option<f64> {
        self.rules.freeze_after_loss.map(|m| m * self.base)
    }
    /// True when the cut rule is off because the end of the plan is near.
    pub fn end_protected(&self, age: i32) -> bool {
        self.dwz.is_none() && self.rules.protect_end && age > 0 && age >= self.max_age - END_YEARS
    }
}

/// One yearly decision of the rule.
#[derive(Debug, Clone, Copy)]
pub struct Decision {
    /// Total spending S of the year (nominal).
    pub spending: f64,
    /// Portfolio withdrawal W = max(S − pension, 0) (nominal).
    pub withdrawal: f64,
    /// Pension of the year (nominal), 0 before pension age.
    pub pension: f64,
    /// S_prev × (1 + inflation) (nominal); equals S in the first year.
    pub indexed: f64,
    /// Current withdrawal rate used for the decision (NaN in the first year).
    pub wr: f64,
    pub branch: Branch,
    pub floor_applied: bool,
    pub ceiling_applied: bool,
}

/// First-year decision.
pub fn first_year(p: &Params, age: i32) -> Decision {
    let pension = if age >= p.pension_age { p.pension_real } else { 0.0 };
    let s = p.initial_spending;
    Decision {
        spending: s,
        withdrawal: (s - pension).max(0.0),
        pension,
        indexed: s,
        wr: f64::NAN,
        branch: Branch::FirstYear,
        floor_applied: false,
        ceiling_applied: false,
    }
}

/// Yearly review. `cpi` = cumulative index since start (1.0 in year 1, already including
/// `infl`), `value` = portfolio value P before the withdrawal, `ret_prev` = portfolio return of the
/// year just closed.
pub fn guardrail(p: &Params, s_prev: f64, cpi: f64, infl: f64, value: f64, ret_prev: f64, age: i32) -> Decision {
    let p = &p.for_year(age, value, cpi);
    let pension = if age >= p.pension_age { p.pension_real * cpi } else { 0.0 };
    let indexed = s_prev * (1.0 + infl);
    let wr = if value > 0.0 { (indexed - pension).max(0.0) / value } else { f64::INFINITY };

    // First true branch wins; cut and freeze start from S_prev.
    let r = &p.rules;
    let (mut s, branch) = if wr > p.cut_line() && !p.end_protected(age) {
        (s_prev * (1.0 - r.cut_pct), Branch::Cut)
    } else if ret_prev < 0.0 && p.freeze_after_loss_line().is_some_and(|l| wr > l) {
        (s_prev, Branch::Freeze)
    } else if wr < p.raise_line() {
        (indexed * (1.0 + r.raise_pct), Branch::Prosperity)
    } else {
        (indexed, Branch::Index)
    };

    // Real limits: the floor is applied last, so it always prevails.
    let floor = p.floor_real * cpi;
    let ceiling = p.ceiling_real * cpi;
    let mut ceiling_applied = false;
    let mut floor_applied = false;
    if s > ceiling {
        s = ceiling;
        ceiling_applied = true;
    }
    if s < floor {
        s = floor;
        floor_applied = true;
        ceiling_applied = false;
    }
    Decision { spending: s, withdrawal: (s - pension).max(0.0), pension, indexed, wr, branch, floor_applied, ceiling_applied }
}

// ------------------------------------------------------------------ configuration + state

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Monthly,
    SemiAnnual,
    Annual,
}

impl Frequency {
    pub fn periods(&self) -> f64 {
        match self {
            Frequency::Monthly => 12.0,
            Frequency::SemiAnnual => 2.0,
            Frequency::Annual => 1.0,
        }
    }
    pub fn index(&self) -> i32 {
        match self {
            Frequency::Monthly => 0,
            Frequency::SemiAnnual => 1,
            Frequency::Annual => 2,
        }
    }
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Frequency::SemiAnnual,
            2 => Frequency::Annual,
            _ => Frequency::Monthly,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Frequency::Monthly => "mensile",
            Frequency::SemiAnnual => "semestrale",
            Frequency::Annual => "annuale",
        }
    }
}

/// FIRE configuration + persistent decision state (saved in `[fire]`).
#[derive(Debug, Clone)]
pub struct Fire {
    // --- configuration
    pub birth_year: i32,
    pub iwr: f64,             // initial withdrawal rate: % of the initial capital withdrawn in year 1
    pub profile: Option<Profile>, // chosen once, None = not chosen yet
    pub max_age: i32,         // last age of the plan (ini only)
    pub reserve_years: f64,   // Die with Zero: years of minimum spending (minus pension) left at max_age (ini only)
    pub pre_fire: bool,       // before FIRE: no automatic start, FIRE starts on start_date (past or future)
    pub floor_monthly: f64,   // minimum monthly spending, real euros, pension included
    pub pension_monthly: f64, // net monthly pension, real euros (indexed)
    pub pension_age: i32,
    pub inflation_override: Option<f64>, // % per year, None = automatic (ECB HICP Italy)
    pub min_cash: f64,
    pub target_stock: f64,
    pub target_bond: f64,
    pub target_gold: f64,
    pub frequency: Frequency,
    // --- state
    pub start_date: Option<NaiveDate>,
    pub initial_capital: f64,
    pub initial_spending: f64, // S of year 1 (real ceiling = profile multiple of it)
    pub iwr_start: f64,        // IWR (ratio) locked when FIRE started: base of the guardrails
    pub spending: f64,         // S in force for the current review year (nominal) = S_prev of the next review
    pub last_review: Option<NaiveDate>,
    pub cpi_start: f64,  // HICP index at the start month
    pub cpi_review: f64, // cumulative cpi (ratio, 1.0 at start) used by the last decision
    pub last_branch: Option<Branch>,
    pub last_wr: Option<f64>,
    pub equity_ret_review: Option<f64>, // equity 12m return snapshot at the last decision (sale rules)
    pub last_import: Option<NaiveDate>, // last import (importFideuram / importCSV) / manual update of quantities or cash
    // --- cached market data
    pub ath: f64,
    pub ath_date: String,
    pub inflation_rate: f64, // last fetched YoY %
    pub inflation_period: String,
    pub cpi_latest: f64,
    pub cpi_latest_period: String,
    pub return_12m: Option<f64>,
    pub return_12m_stock: Option<f64>,
    pub data_date: Option<NaiveDate>, // last successful inflation + history download
}

impl Default for Fire {
    fn default() -> Self {
        Fire {
            birth_year: 0,
            iwr: 3.5,
            profile: None,
            max_age: DEFAULT_MAX_AGE,
            reserve_years: DEFAULT_RESERVE_YEARS,
            pre_fire: false,
            floor_monthly: 1500.0,
            pension_monthly: 0.0,
            pension_age: 67,
            inflation_override: None,
            min_cash: 0.0,
            target_stock: 0.0,
            target_bond: 0.0,
            target_gold: 0.0,
            frequency: Frequency::Monthly,
            start_date: None,
            initial_capital: 0.0,
            initial_spending: 0.0,
            iwr_start: 0.0,
            spending: 0.0,
            last_review: None,
            cpi_start: 0.0,
            cpi_review: 1.0,
            last_branch: None,
            last_wr: None,
            equity_ret_review: None,
            last_import: None,
            ath: 0.0,
            ath_date: String::new(),
            inflation_rate: 0.0,
            inflation_period: String::new(),
            cpi_latest: 0.0,
            cpi_latest_period: String::new(),
            return_12m: None,
            return_12m_stock: None,
            data_date: None,
        }
    }
}

fn date_str(d: &Option<NaiveDate>) -> String {
    d.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn opt_str(v: Option<f64>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, "%Y-%m-%d").or_else(|_| NaiveDate::parse_from_str(s, "%d/%m/%Y")).ok()
}

impl Fire {
    pub fn set_ini(&mut self, k: &str, v: &str) {
        let num = || v.replace(',', ".").parse::<f64>().unwrap_or(0.0);
        let opt = || if v.trim().is_empty() { None } else { v.replace(',', ".").parse::<f64>().ok() };
        match k {
            "birth_year" => self.birth_year = num() as i32,
            // "swr" is the name used up to 1.3.0
            "iwr" | "swr" => self.iwr = num(),
            "profile" => self.profile = Profile::parse(v),
            "max_age" => self.max_age = (num() as i32).clamp(50, 120),
            "reserve_years" => self.reserve_years = num().clamp(0.0, 30.0),
            "pre_fire" => self.pre_fire = matches!(v.trim(), "1" | "true" | "yes" | "si" | "sì"),
            "iwr_start" => self.iwr_start = num(),
            "floor_monthly" => self.floor_monthly = num(),
            "pension_monthly" => self.pension_monthly = num(),
            "pension_age" => self.pension_age = num() as i32,
            "inflation_override" => self.inflation_override = opt(),
            "min_cash" => self.min_cash = num(),
            "target_stock" => self.target_stock = num(),
            "target_bond" => self.target_bond = num(),
            "target_gold" => self.target_gold = num(),
            "frequency" => {
                self.frequency = match v.trim() {
                    "semiannual" => Frequency::SemiAnnual,
                    "annual" => Frequency::Annual,
                    _ => Frequency::Monthly,
                }
            }
            "start_date" => self.start_date = parse_date(v),
            "initial_capital" => self.initial_capital = num(),
            "initial_spending" => self.initial_spending = num(),
            "spending" => self.spending = num(),
            "last_review" => self.last_review = parse_date(v),
            "cpi_start" => self.cpi_start = num(),
            "cpi_review" => self.cpi_review = opt().filter(|c| *c > 0.0).unwrap_or(1.0),
            "last_branch" => self.last_branch = Branch::parse(v),
            "last_wr" => self.last_wr = opt(),
            "equity_ret_review" => self.equity_ret_review = opt(),
            "last_import" => self.last_import = parse_date(v),
            "ath" => self.ath = num(),
            "ath_date" => self.ath_date = v.to_string(),
            "inflation_rate" => self.inflation_rate = num(),
            "inflation_period" => self.inflation_period = v.to_string(),
            "cpi_latest" => self.cpi_latest = num(),
            "cpi_latest_period" => self.cpi_latest_period = v.to_string(),
            "return_12m" => self.return_12m = opt(),
            "return_12m_stock" => self.return_12m_stock = opt(),
            "data_date" => self.data_date = parse_date(v),
            // keys of the previous rule (v2) are ignored
            _ => {}
        }
    }

    pub fn write_ini(&self, s: &mut String) {
        let _ = writeln!(s, "\n[fire]");
        let _ = writeln!(s, "; configuration (rule \"Guardrail + minimo\", amounts in real euros)");
        let _ = writeln!(s, "birth_year={}", self.birth_year);
        let _ = writeln!(s, "iwr={}", self.iwr);
        let _ = writeln!(s, "profile={}", self.profile.map(|p| p.key()).unwrap_or(""));
        let _ = writeln!(s, "max_age={}", self.max_age);
        let _ = writeln!(s, "reserve_years={}", self.reserve_years);
        let _ = writeln!(s, "; true = not in FIRE yet: it starts on start_date (with an import made on or after it)");
        let _ = writeln!(s, "pre_fire={}", self.pre_fire);
        let _ = writeln!(s, "; minimum monthly spending (real euros, pension included): yearly floor = 12 x this, indexed");
        let _ = writeln!(s, "floor_monthly={}", self.floor_monthly);
        let _ = writeln!(s, "; net monthly pension in today's euros: 0 before pension_age, then this amount (indexed)");
        let _ = writeln!(s, "; replaces part of the portfolio withdrawal; 0 = not known yet. Age set by law, editable.");
        let _ = writeln!(s, "pension_monthly={}", self.pension_monthly);
        let _ = writeln!(s, "pension_age={}", self.pension_age);
        let _ = writeln!(s, "inflation_override={}", opt_str(self.inflation_override));
        let _ = writeln!(s, "min_cash={}", self.min_cash);
        let _ = writeln!(s, "target_stock={}", self.target_stock);
        let _ = writeln!(s, "target_bond={}", self.target_bond);
        let _ = writeln!(s, "target_gold={}", self.target_gold);
        let freq = match self.frequency {
            Frequency::Monthly => "monthly",
            Frequency::SemiAnnual => "semiannual",
            Frequency::Annual => "annual",
        };
        let _ = writeln!(s, "frequency={freq}");
        let _ = writeln!(s, "; decision state (one decision per year, on the start anniversary)");
        let _ = writeln!(s, "start_date={}", date_str(&self.start_date));
        let _ = writeln!(s, "initial_capital={}", self.initial_capital);
        let _ = writeln!(s, "initial_spending={}", self.initial_spending);
        let _ = writeln!(s, "iwr_start={}", self.iwr_start);
        let _ = writeln!(s, "spending={}", self.spending);
        let _ = writeln!(s, "last_review={}", date_str(&self.last_review));
        let _ = writeln!(s, "cpi_start={}", self.cpi_start);
        let _ = writeln!(s, "cpi_review={}", self.cpi_review);
        let _ = writeln!(s, "last_branch={}", self.last_branch.map(|b| b.key()).unwrap_or(""));
        let _ = writeln!(s, "last_wr={}", opt_str(self.last_wr));
        let _ = writeln!(s, "equity_ret_review={}", opt_str(self.equity_ret_review));
        let _ = writeln!(s, "last_import={}", date_str(&self.last_import));
        let _ = writeln!(s, "; cached market data");
        let _ = writeln!(s, "ath={}", self.ath);
        let _ = writeln!(s, "ath_date={}", self.ath_date);
        let _ = writeln!(s, "inflation_rate={}", self.inflation_rate);
        let _ = writeln!(s, "inflation_period={}", self.inflation_period);
        let _ = writeln!(s, "cpi_latest={}", self.cpi_latest);
        let _ = writeln!(s, "cpi_latest_period={}", self.cpi_latest_period);
        let _ = writeln!(s, "return_12m={}", opt_str(self.return_12m));
        let _ = writeln!(s, "return_12m_stock={}", opt_str(self.return_12m_stock));
        let _ = writeln!(s, "data_date={}", date_str(&self.data_date));
    }

    pub fn started(&self) -> bool {
        self.start_date.is_some() && self.spending > 0.0
    }

    /// Current YoY inflation in %.
    pub fn inflation(&self) -> f64 {
        self.inflation_override.unwrap_or(self.inflation_rate)
    }

    /// Cumulative price index since the FIRE start (1.0 at start).
    pub fn cpi(&self, today: NaiveDate) -> f64 {
        if self.inflation_override.is_none() && self.cpi_start > 0.0 && self.cpi_latest > 0.0 {
            return self.cpi_latest / self.cpi_start;
        }
        let Some(from) = self.start_date else { return 1.0 };
        let years = (today - from).num_days().max(0) as f64 / 365.25;
        (1.0 + self.inflation() / 100.0).powf(years)
    }

    pub fn age(&self, today: NaiveDate) -> Option<i32> {
        (self.birth_year > 1900).then(|| today.year() - self.birth_year)
    }

    /// Rules of the chosen profile (Classic until one is chosen, for the preview).
    pub fn rules(&self) -> Rules {
        self.profile.unwrap_or(Profile::Classic).rules()
    }

    /// IWR (ratio) used by the guardrails: locked at the start, else the configured one.
    pub fn guard_iwr(&self) -> f64 {
        if self.started() && self.iwr_start > 0.0 {
            self.iwr_start
        } else if self.started() && self.initial_capital > 0.0 {
            // portfolio.ini written before 1.4: derive it from the first-year spending
            self.initial_spending / self.initial_capital
        } else {
            self.iwr / 100.0
        }
    }

    /// First-year spending S₁ for a start with capital `cap` on `date`:
    /// IWR × capital from the portfolio, plus the pension if it is already paid.
    pub fn first_spending(&self, cap: f64, date: NaiveDate) -> f64 {
        let age = self.age(date).unwrap_or(0);
        let pension = if age >= self.pension_age && self.birth_year > 1900 { self.pension_monthly * 12.0 } else { 0.0 };
        self.iwr / 100.0 * cap + pension
    }

    /// Real reserve at `max_age` with Die with Zero: the minimum spending the pension does not cover.
    pub fn reserve_real(&self) -> f64 {
        self.reserve_years * ((self.floor_monthly - self.pension_monthly) * 12.0).max(0.0)
    }

    /// Die with Zero plan (needs the birth year and a started FIRE).
    pub fn dwz(&self) -> Option<Dwz> {
        if self.profile != Some(Profile::DieWithZero) || !self.started() || self.birth_year <= 1900 || self.initial_capital <= 0.0 {
            return None;
        }
        Some(Dwz { rate: DWZ_RETURN, reserve_real: self.reserve_real() })
    }

    pub fn params(&self) -> Params {
        let iwr = self.guard_iwr();
        Params {
            initial_spending: self.initial_spending,
            floor_real: self.floor_monthly * 12.0,
            ceiling_real: self.rules().ceiling_mult * self.initial_spending,
            pension_real: self.pension_monthly * 12.0,
            pension_age: self.pension_age,
            iwr,
            rules: self.rules(),
            max_age: self.max_age,
            dwz: self.dwz(),
            base: iwr,
        }
    }

    pub fn next_review(&self) -> Option<NaiveDate> {
        self.last_review.and_then(|d| d.checked_add_months(Months::new(12)))
    }

    pub fn review_due(&self, today: NaiveDate) -> bool {
        self.started() && self.next_review().map(|d| today >= d).unwrap_or(true)
    }

    /// Why a due review cannot be committed yet (None = ready). The review must start from the real
    /// portfolio: a fresh import (or manual update of quantities/cash) and fresh market data.
    /// Date of the due review when it still waits for a portfolio imported on or after that date.
    /// Before FIRE: the planned start date has come (FIRE not started yet).
    pub fn start_reached(&self, today: NaiveDate) -> bool {
        !self.started() && self.pre_fire && self.start_date.is_some_and(|d| d <= today)
    }

    /// Before FIRE: start date of a start that still waits for a portfolio imported on or after it
    /// (None when the initial capital was typed by hand).
    pub fn start_import_needed(&self, today: NaiveDate) -> Option<NaiveDate> {
        let start = self.start_date?;
        (self.start_reached(today) && self.initial_capital <= 0.0 && self.last_import.is_none_or(|d| d < start))
            .then_some(start)
    }

    pub fn import_needed(&self, today: NaiveDate) -> Option<NaiveDate> {
        let due = self.next_review()?;
        (self.review_due(today) && self.last_import.is_none_or(|d| d < due)).then_some(due)
    }

    pub fn review_blocker(&self, today: NaiveDate) -> Option<String> {
        if self.profile.is_none() {
            return Some("scegli il profilo di decumulo".into());
        }
        if self.profile == Some(Profile::DieWithZero) && self.birth_year <= 1900 {
            return Some("imposta l'anno di nascita in Configurazione (serve a Die with zero)".into());
        }
        let due = self.next_review().unwrap_or(today);
        if self.last_import.map(|d| d < due).unwrap_or(true) {
            return Some(format!(
                "importa il portafoglio aggiornato (Fideuram o CSV generico) oppure aggiorna quantità e liquidità dopo il {}",
                due.format("%d/%m/%Y")
            ));
        }
        if self.data_date.map(|d| d < due).unwrap_or(true) || self.return_12m.is_none() {
            return Some("aggiorna inflazione e storico prezzi".into());
        }
        None
    }

    /// Warning for an initial withdrawal rate above `IWR_WARNING` (None = fine).
    pub fn iwr_warning(&self) -> Option<String> {
        let iwr = self.guard_iwr();
        (iwr > IWR_WARNING + 1e-9).then(|| {
            format!(
                "Prelievo iniziale {}: sopra il {} il rischio di esaurire il capitale in 35-40 anni cresce molto \
                 e le soglie di taglio, in proporzione all'IWR, salgono con lui",
                pct3(iwr),
                pct(IWR_WARNING)
            )
        })
    }

    /// Minimum spending close to the first-year spending: the guardrails have little room to cut.
    pub fn floor_warning(&self) -> Option<String> {
        let first = if self.initial_spending > 0.0 { self.initial_spending } else { self.iwr / 100.0 * self.initial_capital };
        let floor = self.floor_monthly * 12.0;
        (first > 0.0 && floor > FLOOR_WARNING * first + 1e-9).then(|| {
            format!(
                "Spesa minima {} pari al {} della spesa del primo anno {}: sopra il {} i tagli si fermano presto \
                 e in un periodo difficile il capitale si consuma più in fretta",
                eur(floor),
                pct(floor / first),
                eur(first),
                pct(FLOOR_WARNING)
            )
        })
    }

    pub fn targets_set(&self) -> bool {
        self.target_stock + self.target_bond + self.target_gold > 0.0
    }

    pub fn target(&self, k: AssetKind) -> f64 {
        let sum = self.target_stock + self.target_bond + self.target_gold;
        if sum <= 0.0 {
            return 0.0;
        }
        (match k {
            AssetKind::Stock => self.target_stock,
            AssetKind::Bond => self.target_bond,
            AssetKind::Gold => self.target_gold,
        }) / sum
    }

    /// Equity return used by the sale rules: the snapshot taken at the last decision, else the live one.
    pub fn equity_return(&self) -> Option<f64> {
        self.equity_ret_review.or(self.return_12m_stock)
    }
}

// ------------------------------------------------------------------ annual review

#[derive(Debug, Clone)]
pub struct Rule {
    pub title: String,
    pub detail: String,
    /// 1 = favourable/active, -1 = protective rule triggered, 0 = not triggered/info
    pub state: i32,
}

#[derive(Debug, Clone)]
pub struct Review {
    pub decision: Decision,
    pub cpi: f64,
    pub infl: f64,
    pub floor: f64,
    pub ceiling: f64,
    pub due: bool,
    pub blocker: Option<String>,
    pub rules: Vec<Rule>,
    pub summary: String,
}

fn pct(v: f64) -> String {
    format!("{:.1}%", v * 100.0).replace('.', ",")
}
fn pct3(v: f64) -> String {
    format!("{:.2}%", v * 100.0).replace('.', ",")
}
fn fmt_signed_pct(v: f64) -> String {
    format!("{:+.1}%", v * 100.0).replace('.', ",")
}
fn eur(v: f64) -> String {
    crate::fmt_eur(v)
}

/// Decision in force for the current review year (what the payouts are based on).
pub fn current(f: &Fire, value: f64, today: NaiveDate) -> Decision {
    let p = f.params();
    let age = f.age(today).unwrap_or(0);
    if !f.started() {
        let mut pp = p;
        pp.initial_spending = f.first_spending(value, today);
        return first_year(&pp, age);
    }
    let cpi = f.cpi_review;
    let pension = if age >= p.pension_age { p.pension_real * cpi } else { 0.0 };
    let s = f.spending;
    Decision {
        spending: s,
        withdrawal: (s - pension).max(0.0),
        pension,
        indexed: s,
        wr: f.last_wr.unwrap_or(f64::NAN),
        branch: f.last_branch.unwrap_or(Branch::FirstYear),
        floor_applied: false,
        ceiling_applied: false,
    }
}

/// Evaluate the annual review at today's values (does not modify state).
pub fn review(f: &Fire, p: &Portfolio, value: f64, today: NaiveDate) -> Review {
    let started = f.started();
    let age = f.age(today).unwrap_or(0);
    let cpi = if started { f.cpi(today) } else { 1.0 };
    let infl = if started { cpi / f.cpi_review.max(1e-9) - 1.0 } else { 0.0 };
    let mut params = f.params();
    if !started {
        params.initial_spending = f.first_spending(value, today);
        params.ceiling_real = params.rules.ceiling_mult * params.initial_spending;
    }
    let ret_prev = f.return_12m.unwrap_or(0.0);
    let d = if started {
        guardrail(&params, f.spending, cpi, infl, value, ret_prev, age)
    } else {
        first_year(&params, age)
    };
    let floor = params.floor_real * cpi;
    let ceiling = params.ceiling_real * cpi;
    let in_pension = age >= params.pension_age && f.birth_year > 1900;
    // Thresholds of this decision (with Die with Zero they follow the target of the remaining years).
    let yp = params.for_year(age, value, cpi);
    let due = f.review_due(today);
    let blocker = if due { f.review_blocker(today) } else { None };

    let mut rules = Vec::new();
    if let Some(w) = f.iwr_warning() {
        rules.push(Rule { title: "Prelievo iniziale alto".into(), detail: format!("{w}."), state: -1 });
    }
    if let Some(w) = f.floor_warning() {
        rules.push(Rule { title: "Spesa minima alta".into(), detail: format!("{w}."), state: -1 });
    }
    if started {
        rules.push(Rule {
            title: "1 · Spesa indicizzata".into(),
            detail: format!(
                "S in vigore {} × (1 + inflazione {} dall'ultima revisione) = {}.",
                eur(f.spending),
                pct(infl),
                eur(d.indexed)
            ),
            state: 0,
        });
        rules.push(Rule {
            title: "2 · Tasso di prelievo corrente (WR)".into(),
            detail: format!(
                "WR = ({} − pensione {}) / portafoglio {} = {}. Profilo {} (IWR {}){}: taglio se WR > {}{}, prosperità se WR < {}. Rendimento 12 mesi {}.{}",
                eur(d.indexed),
                eur(d.pension),
                eur(value),
                pct3(d.wr),
                f.profile.map(|p| p.label()).unwrap_or("da scegliere"),
                pct3(params.iwr),
                match yp.dwz {
                    Some(z) => format!(
                        ", obiettivo dell'anno {} per arrivare a {} anni con {} di riserva con un rendimento reale del {}",
                        pct3(yp.base),
                        yp.max_age,
                        eur(z.reserve_real * cpi),
                        pct(z.rate)
                    ),
                    None => String::new(),
                },
                pct3(yp.cut_line()),
                match yp.freeze_after_loss_line() {
                    Some(al) => format!(", nessuna indicizzazione se l'anno è negativo e WR > {}", pct3(al)),
                    None => String::new(),
                },
                pct3(yp.raise_line()),
                f.return_12m.map(fmt_signed_pct).unwrap_or("n.d.".into()),
                if yp.end_protected(age) {
                    format!(" Negli ultimi {END_YEARS} anni del piano (fino a {} anni) il taglio non si applica.", params.max_age)
                } else {
                    String::new()
                }
            ),
            state: if d.wr > yp.cut_line() { -1 } else if d.wr < yp.raise_line() { 1 } else { 0 },
        });
        rules.push(Rule {
            title: format!("3 · Ramo: {}", d.branch.label()),
            detail: match d.branch {
                Branch::Cut => format!(
                    "WR oltre {}: S = S in vigore × (1 − {}) = {}.",
                    pct3(yp.cut_line()),
                    pct(params.rules.cut_pct),
                    eur(f.spending * (1.0 - params.rules.cut_pct))
                ),
                Branch::Freeze => format!("S resta {} (nessuna indicizzazione).", eur(f.spending)),
                Branch::Prosperity => format!(
                    "WR sotto {}: S = indicizzata + {} = {}.",
                    pct3(yp.raise_line()),
                    pct(params.rules.raise_pct),
                    eur(d.indexed * (1.0 + params.rules.raise_pct))
                ),
                Branch::Index => format!("S = spesa indicizzata {}.", eur(d.indexed)),
                Branch::FirstYear => String::new(),
            },
            state: match d.branch {
                Branch::Cut | Branch::Freeze => -1,
                Branch::Prosperity => 1,
                _ => 0,
            },
        });
    } else {
        rules.push(Rule {
            title: "Primo anno".into(),
            detail: if d.pension > 0.0 {
                format!(
                    "Prelievo iniziale {}% × capitale {} + pensione {} = S {}.",
                    fmt_rate(f.iwr),
                    eur(value),
                    eur(d.pension),
                    eur(d.spending)
                )
            } else {
                format!("S = prelievo iniziale {}% × capitale {} = {}.", fmt_rate(f.iwr), eur(value), eur(d.spending))
            },
            state: 0,
        });
    }
    rules.push(Rule {
        title: "Minimo e massimo reali".into(),
        detail: format!(
            "Minimo {} ({} €/mese reali, pensione inclusa) · massimo {} ({} della spesa iniziale). {}",
            eur(floor),
            fmt_rate(f.floor_monthly),
            eur(ceiling),
            pct(params.rules.ceiling_mult).replace(",0%", "%"),
            if d.floor_applied {
                "Applicato il MINIMO: prevale sui guardrail."
            } else if d.ceiling_applied {
                "Applicato il MASSIMO."
            } else {
                "Entro i limiti."
            }
        ),
        state: if d.floor_applied { -1 } else if d.ceiling_applied { 1 } else { 0 },
    });
    rules.push(Rule {
        title: "Pensione".into(),
        detail: match f.age(today) {
            None => "Imposta l'anno di nascita in Configurazione.".into(),
            Some(a) if in_pension => format!(
                "Età {a} ≥ {}: pensione {} /anno (rivalutata) → dal portafoglio W = {} − {} = {}. Nessun ricalcolo del tasso.",
                params.pension_age,
                eur(d.pension),
                eur(d.spending),
                eur(d.pension),
                eur(d.withdrawal)
            ),
            Some(a) if params.pension_real <= 0.0 => format!(
                "Età {a}, pensione a {} (tra {} anni): importo non ancora impostato, vale 0. Quando lo conosci, \
                 inserisci la pensione netta mensile in Configurazione: da quell'età sostituirà parte del prelievo.",
                params.pension_age,
                (params.pension_age - a).max(0)
            ),
            Some(a) => format!(
                "Età {a}, pensione a {} (tra {} anni): finché non arriva vale 0, poi {} /mese netti ({} /anno, in euro di oggi, rivalutati) che sostituiranno parte del prelievo.",
                params.pension_age,
                (params.pension_age - a).max(0),
                eur(f.pension_monthly),
                eur(params.pension_real)
            ),
        },
        state: if in_pension { 1 } else { 0 },
    });
    let eq = f.return_12m_stock;
    rules.push(Rule {
        title: "Vendite dell'anno".into(),
        detail: match eq {
            Some(r) if r < 0.0 => format!("Azionario negativo a 12 mesi ({}): si vendono solo bond, oro e materie prime, prima i sovrappeso.", fmt_signed_pct(r)),
            Some(r) => format!("Azionario positivo a 12 mesi ({}): si vendono prima gli asset sovrappeso, in proporzione all'eccesso.", fmt_signed_pct(r)),
            None => "Rendimento azionario a 12 mesi non disponibile: trattato come positivo.".into(),
        },
        state: match eq {
            Some(r) if r < 0.0 => -1,
            Some(_) => 1,
            None => 0,
        },
    });
    let rebalance = rebalance_check(p, d.withdrawal);
    rules.push(Rule {
        title: "Ribilanciamento (banda 5 punti)".into(),
        detail: if !f.targets_set() {
            "Allocazione target non impostata.".into()
        } else if rebalance.is_empty() {
            "Dopo il prelievo dell'anno ogni classe resta entro 5 punti dal target: nessun ribilanciamento.".into()
        } else {
            let parts: Vec<String> = rebalance
                .iter()
                .map(|(k, v)| format!("{} {} {}", if *v > 0.0 { "compra" } else { "vendi" }, k_it(*k), eur(v.abs())))
                .collect();
            format!("Una classe esce dalla banda: ribilanciamento completo al target → {}.", parts.join(", "))
        },
        state: if rebalance.is_empty() { 0 } else { -1 },
    });
    if due {
        rules.push(Rule {
            title: "Dati per la revisione".into(),
            detail: match &blocker {
                Some(b) => format!("Revisione dovuta ma in attesa: {b}."),
                None => "Portafoglio importato e dati di mercato aggiornati: la revisione si applica.".into(),
            },
            state: if blocker.is_some() { -1 } else { 1 },
        });
    }

    let summary = if !started {
        format!("Primo anno: spesa {} → dal portafoglio {}", eur(d.spending), eur(d.withdrawal))
    } else {
        let mut s = format!(
            "{}: spesa {} → {}{} · dal portafoglio {}",
            d.branch.label(),
            eur(f.spending),
            eur(d.spending),
            if d.floor_applied { " (minimo)" } else if d.ceiling_applied { " (massimo)" } else { "" },
            eur(d.withdrawal)
        );
        if let Some(b) = &blocker {
            let _ = write!(s, " — in attesa: {b}");
        }
        s
    };

    Review { decision: d, cpi, infl, floor, ceiling, due, blocker, rules, summary }
}

fn fmt_rate(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

/// Start FIRE at `date` with capital `value`: withdrawal of year 1 = IWR × value (IWR locked).
pub fn start(f: &mut Fire, value: f64, date: NaiveDate) {
    f.start_date = Some(date);
    f.initial_capital = value;
    f.initial_spending = f.first_spending(value, date);
    f.iwr_start = f.iwr / 100.0;
    f.spending = f.initial_spending;
    f.last_review = Some(date);
    f.cpi_start = f.cpi_latest;
    f.cpi_review = 1.0;
    f.last_branch = Some(Branch::FirstYear);
    f.last_wr = None;
    f.equity_ret_review = f.return_12m_stock;
}

/// Most recent anniversary of `start` that is <= `today` (fixed yearly review date).
pub fn anniversary(start: NaiveDate, today: NaiveDate) -> NaiveDate {
    let mut d = start;
    let mut k = 1;
    while let Some(next) = start.checked_add_months(Months::new(12 * k)) {
        if next > today {
            break;
        }
        d = next;
        k += 1;
    }
    d
}

/// Commit the annual review (the review date stays anchored to the FIRE start anniversary).
pub fn commit(f: &mut Fire, r: &Review, today: NaiveDate) {
    f.spending = r.decision.spending;
    f.cpi_review = r.cpi;
    f.last_branch = Some(r.decision.branch);
    f.last_wr = r.decision.wr.is_finite().then_some(r.decision.wr);
    f.equity_ret_review = f.return_12m_stock;
    f.last_review = Some(f.start_date.map(|s| anniversary(s, today)).unwrap_or(today));
}

// ------------------------------------------------------------------ sale planner (spec §5)

#[derive(Debug, Clone)]
pub struct Sale {
    pub index: usize,
    pub units: f64,
    pub price: f64,
    pub gross: f64,
    pub tax: f64,
    pub net: f64,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub need: f64,
    pub cash_used: f64,
    pub to_raise: f64,
    pub sales: Vec<Sale>,
    pub gross: f64,
    pub tax: f64,
    pub net: f64,
    pub cash_after: f64,
    pub shortfall: f64,
    pub note: String,
}

struct Cand {
    i: usize,
    kind: AssetKind,
    price: f64,
    tax_unit: f64,
    avail: f64,
}

impl Cand {
    fn net_unit(&self) -> f64 {
        self.price - self.tax_unit
    }
    /// Tax per euro sold: within a class (same rate) this orders by the lowest gain % first.
    fn tax_ratio(&self) -> f64 {
        if self.price > 0.0 {
            self.tax_unit / self.price
        } else {
            1.0
        }
    }
}

fn class_value(c: &[Cand], k: AssetKind) -> f64 {
    c.iter().filter(|c| c.kind == k).map(|c| c.avail * c.price).sum()
}

/// Sell whole units from class `k` (lowest gain % first) until `target` net euros are raised.
/// Returns the net raised.
fn sell_class(cands: &mut [Cand], k: AssetKind, target: f64, reason: &str, sales: &mut Vec<Sale>) -> f64 {
    let mut remaining = target;
    for c in cands.iter_mut().filter(|c| c.kind == k) {
        if remaining <= 0.005 {
            break;
        }
        if c.avail < 1.0 || c.net_unit() <= 0.0 {
            continue;
        }
        let units = (remaining / c.net_unit()).ceil().min(c.avail);
        c.avail -= units;
        let gross = units * c.price;
        let tax = units * c.tax_unit;
        remaining -= gross - tax;
        if let Some(s) = sales.iter_mut().find(|s| s.index == c.i) {
            s.units += units;
            s.gross += gross;
            s.tax += tax;
            s.net += gross - tax;
        } else {
            sales.push(Sale { index: c.i, units, price: c.price, gross, tax, net: gross - tax, reason: reason.to_string() });
        }
    }
    target - remaining
}

const KINDS: [AssetKind; 3] = [AssetKind::Stock, AssetKind::Bond, AssetKind::Gold];

/// Plan the sales needed for one payout (cash buffer first, then spec §5 sale order).
pub fn plan(p: &Portfolio, need: f64) -> Plan {
    let f = &p.fire;
    let cash = p.settings.cash;
    let cash_available = (cash - f.min_cash).max(0.0);
    let cash_used = need.min(cash_available);
    let to_raise = (need - cash_used).max(0.0);

    let mut cands: Vec<Cand> = p
        .assets
        .iter()
        .enumerate()
        .filter(|(_, a)| a.quantity > 0.0 && a.last_price > 0.0)
        .map(|(i, a)| Cand {
            i,
            kind: a.kind,
            price: a.last_price,
            tax_unit: ((a.last_price - a.pmc) * p.tax_rate(a)).max(0.0),
            avail: a.quantity.floor(),
        })
        .collect();
    cands.sort_by(|a, b| a.tax_ratio().partial_cmp(&b.tax_ratio()).unwrap_or(std::cmp::Ordering::Equal));

    let negative = f.equity_return().map(|r| r < 0.0).unwrap_or(false);
    let sellable: Vec<AssetKind> = if negative { vec![AssetKind::Bond, AssetKind::Gold] } else { KINDS.to_vec() };
    let mut sales: Vec<Sale> = Vec::new();
    let mut remaining = to_raise;
    let mut note = if negative {
        "Azionario negativo: si vendono bond, oro e materie prime, prima i sovrappeso, le azioni restano investite.".to_string()
    } else {
        "Azionario positivo: si vendono prima le classi sovrappeso, in proporzione all'eccesso.".to_string()
    };

    if remaining > 0.005 {
        // 1. Overweight sellable classes, measured on target × (P − W), in proportion to the excess.
        if f.targets_set() {
            let invested: f64 = cands.iter().map(|c| c.avail * c.price).sum();
            let after = (invested - to_raise).max(0.0);
            let excess: Vec<(AssetKind, f64)> = sellable
                .iter()
                .map(|&k| (k, class_value(&cands, k) - f.target(k) * after))
                .filter(|(_, e)| *e > 0.0)
                .collect();
            let total: f64 = excess.iter().map(|(_, e)| e).sum();
            if total > 0.0 {
                let budget = remaining.min(total);
                for (k, e) in excess {
                    let target = budget * e / total;
                    remaining -= sell_class(&mut cands, k, target, &format!("sovrappeso {}", k_it(k)), &mut sales);
                }
            }
        } else {
            note.push_str(" Allocazione target non impostata.");
        }
        // 2. Rest of the sellable classes, in proportion to value.
        if remaining > 0.005 {
            let vals: Vec<(AssetKind, f64)> = sellable.iter().map(|&k| (k, class_value(&cands, k))).filter(|(_, v)| *v > 0.0).collect();
            let total: f64 = vals.iter().map(|(_, v)| v).sum();
            if total > 0.0 {
                let budget = remaining;
                for (k, v) in vals {
                    remaining -= sell_class(&mut cands, k, budget * v / total, &format!("proporzionale {}", k_it(k)), &mut sales);
                }
            }
        }
        // 3. Still short (integer units, exhausted classes): any asset.
        if remaining > 0.005 {
            for k in [AssetKind::Bond, AssetKind::Gold, AssetKind::Stock] {
                if remaining <= 0.005 {
                    break;
                }
                remaining -= sell_class(&mut cands, k, remaining, "integrazione", &mut sales);
            }
        }
    }

    sales.sort_by(|a, b| b.gross.partial_cmp(&a.gross).unwrap_or(std::cmp::Ordering::Equal));
    let gross: f64 = sales.iter().map(|s| s.gross).sum();
    let tax: f64 = sales.iter().map(|s| s.tax).sum();
    let net = gross - tax;
    let shortfall = remaining.max(0.0);
    // Integer units: leftover from rounding stays in cash.
    let cash_after = cash - cash_used + (net - to_raise).max(0.0);
    if to_raise <= 0.0 {
        note = "La liquidità copre la rata: nessuna vendita necessaria.".into();
    }
    Plan { need, cash_used, to_raise, sales, gross, tax, net, cash_after, shortfall, note }
}

/// Spec §5.6: after the year's withdrawal `withdrawal` is sold per §5, if any class drifts more than 5 points from target,
/// return the trades (positive = buy) that bring every class back to target. Empty = no rebalance.
pub fn rebalance_check(p: &Portfolio, withdrawal: f64) -> Vec<(AssetKind, f64)> {
    let f = &p.fire;
    if !f.targets_set() {
        return Vec::new();
    }
    let plan = plan(p, withdrawal);
    let mut vals: Vec<(AssetKind, f64)> = KINDS
        .iter()
        .map(|&k| {
            let v: f64 = p.assets.iter().filter(|a| a.kind == k).map(|a| a.last_price * a.quantity).sum();
            let sold: f64 = plan.sales.iter().filter(|s| p.assets[s.index].kind == k).map(|s| s.gross).sum();
            (k, v - sold)
        })
        .collect();
    let total: f64 = vals.iter().map(|(_, v)| v).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let out = vals.iter().any(|(k, v)| (v / total - f.target(*k)).abs() > BAND_REBALANCE);
    if !out {
        return Vec::new();
    }
    for (k, v) in vals.iter_mut() {
        *v = f.target(*k) * total - *v;
    }
    vals.into_iter().filter(|(_, d)| d.abs() > 0.5).collect()
}

pub fn k_it(k: AssetKind) -> &'static str {
    match k {
        AssetKind::Stock => "azioni",
        AssetKind::Bond => "bond",
        AssetKind::Gold => "oro e materie prime",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portfolio::{Asset, Settings};

    fn d(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn params(profile: Profile, initial: f64, floor: f64, pension: f64) -> Params {
        let rules = profile.rules();
        Params {
            initial_spending: initial,
            floor_real: floor,
            ceiling_real: rules.ceiling_mult * initial,
            pension_real: pension,
            pension_age: 67,
            iwr: 0.035,
            rules,
            max_age: DEFAULT_MAX_AGE,
            dwz: None,
            base: 0.035,
        }
    }

    /// Example of the README (section 1.9): Classic profile, IWR 3,5%.
    #[test]
    fn classic_vectors() {
        let p = params(Profile::Classic, 35_000.0, 25_200.0, 7_200.0);
        #[rustfmt::skip]
        let cases: [(i32, f64, f64, f64, f64, f64, Branch, bool); 9] = [
            (55, 0.02, 910_000.0, 0.01, 35_700.0000, 35_700.0000, Branch::Index, false),
            (56, 0.03, 1_000_000.0, 0.12, 36_771.0000, 36_771.0000, Branch::Index, false),
            (57, 0.025, 800_000.0, -0.17, 33_093.9000, 33_093.9000, Branch::Cut, false),
            (58, 0.02, 740_000.0, -0.05, 29_784.5100, 29_784.5100, Branch::Cut, false),
            (59, 0.03, 570_000.0, -0.20, 28_510.1301, 28_510.1301, Branch::Cut, true),
            (60, 0.02, 1_290_000.0, 0.30, 31_988.3660, 31_988.3660, Branch::Prosperity, false),
            (61, 0.02, 1_710_000.0, 0.25, 35_890.9466, 35_890.9466, Branch::Prosperity, false),
            (67, 0.02, 1_140_000.0, 0.05, 40_269.6421, 31_625.3055, Branch::Prosperity, false),
            (68, 0.06, 430_000.0, -0.10, 36_242.6779, 27_079.6811, Branch::Cut, false),
        ];
        let mut dec = first_year(&p, 54);
        let mut cpi = 1.0;
        for (age, infl, port, ret, s, w, branch, floor) in cases {
            cpi *= 1.0 + infl;
            dec = guardrail(&p, dec.spending, cpi, infl, port, ret, age);
            assert!((dec.spending - s).abs() < 0.01, "age {age}: S {} != {s}", dec.spending);
            assert!((dec.withdrawal - w).abs() < 0.01, "age {age}: W {} != {w}", dec.withdrawal);
            assert_eq!(dec.branch, branch, "age {age}");
            assert_eq!(dec.floor_applied, floor, "age {age}");
        }
    }

    #[test]
    fn floor_prevails_over_ceiling() {
        let p = Params { ceiling_real: 15_000.0, ..params(Profile::Classic, 10_000.0, 18_000.0, 0.0) };
        let dec = guardrail(&p, 10_000.0, 1.0, 0.0, 1_000_000.0, 0.1, 55);
        assert!((dec.spending - 18_000.0).abs() < 1e-9);
        assert!(dec.floor_applied && !dec.ceiling_applied);
    }

    #[test]
    fn empty_portfolio_cuts_but_keeps_floor() {
        let p = params(Profile::Classic, 24_500.0, 18_000.0, 0.0);
        let dec = guardrail(&p, 24_500.0, 1.0, 0.0, 0.0, -0.5, 60);
        assert!(dec.wr.is_infinite());
        assert_eq!(dec.branch, Branch::Cut);
        assert!((dec.spending - 22_050.0).abs() < 1e-9);
        let dec = guardrail(&p, 19_000.0, 1.0, 0.0, 0.0, -0.5, 60);
        assert!(dec.floor_applied && (dec.spending - 18_000.0).abs() < 1e-9);
    }

    #[test]
    fn profiles_relative_to_iwr() {
        // IWR 3,5%: Classic cuts above 4,2% and raises below 2,8%.
        let p = params(Profile::Classic, 24_500.0, 0.0, 0.0);
        assert!((p.cut_line() - 0.042).abs() < 1e-12);
        assert!((p.raise_line() - 0.028).abs() < 1e-12);
        // WR 4,1%: Classic only freezes after a negative year, Dynamic indexes.
        let value = 24_500.0 / 0.041;
        assert_eq!(guardrail(&p, 24_500.0, 1.0, 0.0, value, -0.1, 60).branch, Branch::Freeze);
        assert_eq!(guardrail(&p, 24_500.0, 1.0, 0.0, value, 0.1, 60).branch, Branch::Index);
        let dynamic = params(Profile::Dynamic, 24_500.0, 0.0, 0.0);
        assert_eq!(guardrail(&dynamic, 24_500.0, 1.0, 0.0, value, -0.1, 60).branch, Branch::Index);
        // WR 4,3%: Prudent and Classic cut 10%, Dynamic (line 4,375%) does not.
        let value = 24_500.0 / 0.043;
        let d = guardrail(&params(Profile::Prudent, 24_500.0, 0.0, 0.0), 24_500.0, 1.0, 0.0, value, 0.0, 60);
        assert_eq!(d.branch, Branch::Cut);
        assert!((d.spending - 22_050.0).abs() < 1e-6);
        assert_eq!(guardrail(&dynamic, 24_500.0, 1.0, 0.0, value, 0.0, 60).branch, Branch::Index);
        // Raise: Prudent +5% below 2,625%, Dynamic +10% below 2,975%.
        let value = 24_500.0 / 0.027;
        assert_eq!(guardrail(&params(Profile::Prudent, 24_500.0, 0.0, 0.0), 24_500.0, 1.0, 0.0, value, 0.0, 60).branch, Branch::Index);
        let d = guardrail(&dynamic, 24_500.0, 1.0, 0.0, value, 0.0, 60);
        assert_eq!(d.branch, Branch::Prosperity);
        assert!((d.spending - 26_950.0).abs() < 1e-6);
    }

    #[test]
    fn no_cuts_in_the_last_years() {
        let value = 24_500.0 / 0.05;
        let p = params(Profile::Classic, 24_500.0, 0.0, 0.0);
        assert_eq!(guardrail(&p, 24_500.0, 1.0, 0.0, value, 0.0, 77).branch, Branch::Cut);
        assert_eq!(guardrail(&p, 24_500.0, 1.0, 0.0, value, 0.0, 78).branch, Branch::Index);
        assert_eq!(guardrail(&p, 24_500.0, 1.0, 0.0, value, -0.1, 78).branch, Branch::Freeze);
        let p = params(Profile::Prudent, 24_500.0, 0.0, 0.0);
        assert_eq!(guardrail(&p, 24_500.0, 1.0, 0.0, value, 0.0, 85).branch, Branch::Cut);
    }

    #[test]
    fn iwr_is_locked_and_ini_compatible() {
        // Up to 1.3.0 the key was "swr" and there was no profile.
        let mut f = Fire::default();
        f.set_ini("swr", "4");
        assert_eq!(f.iwr, 4.0);
        assert_eq!(f.max_age, DEFAULT_MAX_AGE);
        f.cpi_latest = 100.0;
        start(&mut f, 500_000.0, d("2026-01-01"));
        assert!((f.guard_iwr() - 0.04).abs() < 1e-12);
        f.iwr = 5.0; // editing the setting later does not move the guardrails
        assert!((f.guard_iwr() - 0.04).abs() < 1e-12);
        let mut ini = String::new();
        f.profile = Some(Profile::Dynamic);
        f.write_ini(&mut ini);
        let mut g = Fire::default();
        for line in ini.lines().filter_map(|l| l.split_once('=')) {
            g.set_ini(line.0, line.1);
        }
        assert_eq!(g.profile, Some(Profile::Dynamic));
        assert!((g.guard_iwr() - 0.04).abs() < 1e-12);
        // The old Legacy profile is gone: those portfolios choose again.
        assert_eq!(Profile::parse("legacy"), None);
    }

    #[test]
    fn start_with_pension_adds_it_to_the_spending() {
        let mut f = Fire { birth_year: 1956, pension_monthly: 1000.0, iwr: 3.0, ..Default::default() };
        start(&mut f, 400_000.0, d("2026-01-01"));
        assert!((f.initial_spending - (12_000.0 + 12_000.0)).abs() < 1e-6);
        assert!((f.guard_iwr() - 0.03).abs() < 1e-12);
    }

    fn fire_started() -> Fire {
        let mut f = Fire { birth_year: 1972, cpi_latest: 100.0, profile: Some(Profile::Classic), ..Default::default() };
        start(&mut f, 700_000.0, d("2026-01-01"));
        f
    }

    #[test]
    fn start_uses_iwr() {
        let f = fire_started();
        assert!((f.spending - 24_500.0).abs() < 1e-6);
        assert!((f.params().ceiling_real - 36_750.0).abs() < 1e-6);
    }

    #[test]
    fn review_starts_from_real_portfolio_and_rule_path() {
        // Underspending only shows through P: S_prev stays the rule's own decision.
        let mut f = fire_started();
        f.cpi_latest = 102.0;
        let p = Portfolio { fire: f.clone(), ..Default::default() };
        let r = review(&f, &p, 640_000.0, d("2027-01-01"));
        assert_eq!(r.decision.branch, Branch::Index);
        assert!((r.infl - 0.02).abs() < 1e-12);
        let r = review(&f, &p, 700_000.0, d("2027-01-01"));
        assert_eq!(r.decision.branch, Branch::Index);
        assert!((r.decision.spending - 24_990.0).abs() < 1e-6);
        commit(&mut f, &r, d("2027-01-01"));
        assert!((f.cpi_review - 1.02).abs() < 1e-12);
        // Next year: inflation is measured from the last review, not from the start.
        f.cpi_latest = 105.06;
        let p = Portfolio { fire: f.clone(), ..Default::default() };
        let r = review(&f, &p, 700_000.0, d("2028-01-01"));
        assert!((r.infl - 0.03).abs() < 1e-9);
    }

    #[test]
    fn pre_fire_waits_for_the_start_date_and_the_import() {
        let mut f = Fire { pre_fire: true, start_date: Some(d("2027-03-01")), ..Default::default() };
        assert!(!f.start_reached(d("2027-02-28")));
        assert!(f.start_reached(d("2027-03-01")));
        f.last_import = Some(d("2027-02-28"));
        assert_eq!(f.start_import_needed(d("2027-03-02")), Some(d("2027-03-01")));
        f.last_import = Some(d("2027-03-01"));
        assert_eq!(f.start_import_needed(d("2027-03-02")), None);
        // A past start with the capital typed by hand needs no new import.
        let g = Fire { pre_fire: true, start_date: Some(d("2025-01-01")), initial_capital: 500_000.0, ..Default::default() };
        assert!(g.start_reached(d("2027-03-02")) && g.start_import_needed(d("2027-03-02")).is_none());
        let mut ini = String::new();
        f.write_ini(&mut ini);
        let mut h = Fire::default();
        for (k, v) in ini.lines().filter_map(|l| l.split_once('=')) {
            h.set_ini(k, v);
        }
        assert!(h.pre_fire);
    }

    #[test]
    fn review_waits_for_import_and_data() {
        let mut f = fire_started();
        let today = d("2027-01-10");
        let no_profile = Fire { profile: None, ..f.clone() };
        assert!(no_profile.review_blocker(today).unwrap().contains("profilo"));
        assert!(f.review_due(today));
        assert!(f.review_blocker(today).unwrap().contains("importa"));
        assert_eq!(f.import_needed(d("2026-12-31")), None); // not due yet
        f.last_import = Some(d("2026-12-31")); // the day before does not count
        assert_eq!(f.import_needed(today), Some(d("2027-01-01")));
        f.last_import = Some(d("2027-01-01")); // the review day itself does
        assert_eq!(f.import_needed(today), None);
        f.last_import = Some(d("2027-01-05"));
        assert!(f.review_blocker(today).unwrap().contains("inflazione"));
        f.data_date = Some(d("2027-01-10"));
        f.return_12m = Some(0.05);
        assert!(f.review_blocker(today).is_none());
    }

    #[test]
    fn review_date_is_fixed() {
        assert_eq!(anniversary(d("2024-03-01"), d("2026-11-11")), d("2026-03-01"));
        let mut f = fire_started();
        let p = Portfolio { fire: f.clone(), ..Default::default() };
        let r = review(&f, &p, 700_000.0, d("2027-01-20"));
        commit(&mut f, &r, d("2027-01-20"));
        assert_eq!(f.last_review, Some(d("2027-01-01")));
        assert!(!f.review_due(d("2027-12-31")));
        assert!(f.review_due(d("2028-01-01")));
    }

    #[test]
    fn pension_is_indexed_and_reduces_withdrawal() {
        let mut f = fire_started();
        f.birth_year = 1959;
        f.pension_monthly = 400.0;
        f.cpi_review = 1.1;
        let dec = current(&f, 700_000.0, d("2026-06-01"));
        assert!((dec.pension - 4_800.0 * 1.1).abs() < 1e-6);
        assert!((dec.withdrawal - (24_500.0 - 5_280.0)).abs() < 1e-6);
    }

    fn asset(name: &str, kind: AssetKind, qty: f64, pmc: f64, price: f64) -> Asset {
        Asset {
            name: name.into(),
            isin: name.into(),
            ticker: String::new(),
            kind,
            quantity: qty,
            pmc,
            last_price: price,
            prev_close: price,
            currency: "EUR".into(),
            live: true,
            gov: false,
        }
    }

    #[test]
    fn negative_equity_sells_bonds_and_gold_only() {
        let mut p = Portfolio {
            settings: Settings { cash: 1000.0, ..Default::default() },
            assets: vec![
                asset("STK", AssetKind::Stock, 1000.0, 50.0, 100.0),
                asset("BND", AssetKind::Bond, 1000.0, 100.0, 110.0),
                asset("GLD", AssetKind::Gold, 1000.0, 20.0, 40.0),
            ],
            fire: Fire::default(),
        };
        p.fire.return_12m_stock = Some(-0.1);
        let pl = plan(&p, 5000.0);
        assert!((pl.cash_used - 1000.0).abs() < 1e-6);
        assert!(pl.sales.iter().all(|s| p.assets[s.index].kind != AssetKind::Stock));
        assert!(pl.net >= 4000.0);
        assert!(pl.shortfall < 1e-6);
    }

    #[test]
    fn overweight_sold_in_proportion_to_excess() {
        let mut p = Portfolio {
            settings: Settings { cash: 0.0, ..Default::default() },
            assets: vec![
                asset("STK", AssetKind::Stock, 6000.0, 100.0, 100.0), // 600k
                asset("BND", AssetKind::Bond, 3000.0, 100.0, 100.0),  // 300k
                asset("GLD", AssetKind::Gold, 1000.0, 100.0, 100.0),  // 100k
            ],
            fire: Fire { target_stock: 50.0, target_bond: 30.0, target_gold: 20.0, ..Default::default() },
        };
        p.fire.return_12m_stock = Some(0.1);
        // after = 980k: stock excess 600k − 490k = 110k, bond 300k − 294k = 6k → 110:6 split.
        let pl = plan(&p, 20_000.0);
        let by = |k| pl.sales.iter().filter(|s| p.assets[s.index].kind == k).map(|s| s.net).sum::<f64>();
        assert!((by(AssetKind::Stock) - 20_000.0 * 110.0 / 116.0).abs() < 100.0);
        assert!((by(AssetKind::Bond) - 20_000.0 * 6.0 / 116.0).abs() < 100.0);
        assert_eq!(by(AssetKind::Gold), 0.0);
        assert!(pl.shortfall < 1e-6);
    }

    #[test]
    fn floor_warning_above_three_quarters_of_first_year_spending() {
        // 1M at 3.5% = 35,000 a year: 2,100 a month (72%) is fine, 2,300 (79%) is not.
        let mut f = Fire { iwr: 3.5, initial_capital: 1_000_000.0, floor_monthly: 2100.0, ..Default::default() };
        assert!(f.floor_warning().is_none());
        f.floor_monthly = 2300.0;
        assert!(f.floor_warning().is_some_and(|w| w.contains("78")));
        // Once started, the stored first-year spending is the reference.
        f.initial_spending = 40_000.0;
        assert!(f.floor_warning().is_none());
        // Nothing to compare with yet.
        let g = Fire { floor_monthly: 1500.0, ..Default::default() };
        assert!(g.floor_warning().is_none());
    }

    #[test]
    fn rebalance_only_outside_band() {
        let mut p = Portfolio {
            settings: Settings { cash: 0.0, ..Default::default() },
            assets: vec![asset("STK", AssetKind::Stock, 5200.0, 100.0, 100.0), asset("BND", AssetKind::Bond, 4800.0, 100.0, 100.0)],
            fire: Fire { target_stock: 50.0, target_bond: 50.0, ..Default::default() },
        };
        p.fire.return_12m_stock = Some(0.1);
        assert!(rebalance_check(&p, 10_000.0).is_empty());
        p.assets[0].quantity = 7000.0;
        let r = rebalance_check(&p, 10_000.0);
        assert!(!r.is_empty());
        let sum: f64 = r.iter().map(|(_, v)| v).sum();
        assert!(sum.abs() < 1.0);
    }
}
