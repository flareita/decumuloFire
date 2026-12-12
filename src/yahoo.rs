//! Minimal Yahoo Finance client (public endpoints, no account needed).

use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36";

#[derive(Debug, Clone)]
pub struct Quote {
    pub currency: String,
    /// Price converted to EUR.
    pub price: f64,
    /// Previous close converted to EUR.
    pub prev_close: f64,
}

pub struct Client {
    agent: ureq::Agent,
    fx: HashMap<String, f64>,
}

impl Client {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(15))
            .user_agent(UA)
            .build();
        Client { agent, fx: HashMap::new() }
    }

    fn get_json(&self, url: &str) -> Result<Value, String> {
        self.agent
            .get(url)
            .call()
            .map_err(|e| e.to_string())?
            .into_json::<Value>()
            .map_err(|e| e.to_string())
    }

    /// Raw chart quote: (currency, price, previous close) in quote currency.
    fn chart(&self, symbol: &str) -> Result<(String, f64, f64), String> {
        let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?range=1d&interval=1d");
        let v = self.get_json(&url)?;
        let meta = &v["chart"]["result"][0]["meta"];
        let price = meta["regularMarketPrice"].as_f64().ok_or_else(|| format!("{symbol}: no price"))?;
        let prev = meta["chartPreviousClose"]
            .as_f64()
            .or_else(|| meta["previousClose"].as_f64())
            .unwrap_or(price);
        let cur = meta["currency"].as_str().unwrap_or("EUR").to_string();
        Ok((cur, price, prev))
    }

    /// Conversion factor from `cur` to EUR.
    fn to_eur(&mut self, cur: &str) -> Result<f64, String> {
        let (base, div) = match cur {
            "EUR" => return Ok(1.0),
            "GBp" | "GBX" => ("GBP", 100.0),
            "ILA" => ("ILS", 100.0),
            c => (c, 1.0),
        };
        if let Some(r) = self.fx.get(base) {
            return Ok(r / div);
        }
        let (_, rate, _) = self.chart(&format!("{base}EUR=X"))?;
        self.fx.insert(base.to_string(), rate);
        Ok(rate / div)
    }

    pub fn quote(&mut self, symbol: &str) -> Result<Quote, String> {
        let (cur, p, prev) = self.chart(symbol)?;
        let k = self.to_eur(&cur)?;
        Ok(Quote { currency: cur, price: p * k, prev_close: prev * k })
    }

    /// Weekly closes for the last 5 years, converted to EUR at the current FX rate.
    pub fn history(&mut self, symbol: &str) -> Result<Vec<(i64, f64)>, String> {
        let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?range=5y&interval=1wk");
        let v = self.get_json(&url)?;
        let r = &v["chart"]["result"][0];
        let cur = r["meta"]["currency"].as_str().unwrap_or("EUR").to_string();
        let k = self.to_eur(&cur)?;
        let ts = r["timestamp"].as_array().ok_or_else(|| format!("{symbol}: no history"))?;
        let closes = r["indicators"]["quote"][0]["close"].as_array().ok_or_else(|| format!("{symbol}: no history"))?;
        Ok(ts
            .iter()
            .zip(closes.iter())
            .filter_map(|(t, c)| Some((t.as_i64()?, c.as_f64()? * k)))
            .collect())
    }

    /// Find a Yahoo symbol for an ISIN, preferring EUR listings (Borsa Italiana first).
    pub fn resolve_isin(&mut self, isin: &str) -> Result<String, String> {
        let url = format!(
            "https://query2.finance.yahoo.com/v1/finance/search?q={isin}&quotesCount=10&newsCount=0&lang=it-IT&region=IT"
        );
        let v = self.get_json(&url)?;
        let found: Vec<String> = v["quotes"]
            .as_array()
            .map(|a| a.iter().filter_map(|q| q["symbol"].as_str().map(String::from)).collect())
            .unwrap_or_default();
        if found.is_empty() {
            return Err(format!("{isin}: not found on Yahoo Finance"));
        }
        let mut candidates: Vec<String> = Vec::new();
        for s in &found {
            let root = s.split('.').next().unwrap_or(s);
            if root.len() == 12 {
                continue; // ISIN-like symbols on minor exchanges
            }
            for suffix in ["MI", "DE", "AS", "PA"] {
                candidates.push(format!("{root}.{suffix}"));
            }
        }
        for s in &found {
            if !candidates.contains(s) {
                candidates.push(s.clone());
            }
        }
        // Prefer a EUR listing.
        let mut fallback: Option<String> = None;
        for c in &candidates {
            if let Ok((cur, _, _)) = self.chart(c) {
                if cur == "EUR" {
                    return Ok(c.clone());
                }
                fallback.get_or_insert(c.clone());
            }
        }
        fallback.ok_or_else(|| format!("{isin}: no usable quote"))
    }
}
