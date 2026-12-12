//! Italian inflation (HICP, Eurostat via ECB Data Portal — no account needed).

use std::time::Duration;

const BASE: &str = "https://data-api.ecb.europa.eu/service/data/HICP/M.IT.N.000000.4D0";

#[derive(Debug, Clone, Default)]
pub struct Inflation {
    /// Latest year-over-year rate in %.
    pub rate: f64,
    pub rate_period: String,
    /// Monthly HICP index series ("YYYY-MM", value).
    pub index: Vec<(String, f64)>,
}

impl Inflation {
    pub fn latest_index(&self) -> Option<(String, f64)> {
        self.index.last().cloned()
    }

    /// Index value for the month of `date` (or the last one before it).
    pub fn index_at(&self, date: chrono::NaiveDate) -> Option<f64> {
        let key = date.format("%Y-%m").to_string();
        self.index.iter().rev().find(|(p, _)| *p <= key).map(|(_, v)| *v)
    }
}

fn csv_series(agent: &ureq::Agent, url: &str) -> Result<Vec<(String, f64)>, String> {
    let text = agent.get(url).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().ok_or("empty response")?.split(',').collect();
    let ip = header.iter().position(|h| *h == "TIME_PERIOD").ok_or("no TIME_PERIOD")?;
    let iv = header.iter().position(|h| *h == "OBS_VALUE").ok_or("no OBS_VALUE")?;
    let mut out: Vec<(String, f64)> = lines
        .filter_map(|l| {
            let c: Vec<&str> = l.split(',').collect();
            Some((c.get(ip)?.to_string(), c.get(iv)?.parse::<f64>().ok()?))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

pub fn fetch() -> Result<Inflation, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();
    let index = csv_series(&agent, &format!("{BASE}.INX?startPeriod=1996-01&format=csvdata&detail=dataonly"))?;
    let rates = csv_series(&agent, &format!("{BASE}.ANR?lastNObservations=3&format=csvdata&detail=dataonly"))?;
    let (rate_period, rate) = rates.last().cloned().ok_or("no inflation rate")?;
    Ok(Inflation { rate, rate_period, index })
}
