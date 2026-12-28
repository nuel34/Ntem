//! Exchange rates, fetched once a day when a money amount is converted. The
//! request asks for the whole table, so it does not say what is converted.

use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const ADDRESS: &str = "https://open.er-api.com/v6/latest/USD";
/// The service asks to be named where its rates are shown.
pub const SOURCE: &str = "Rates by Exchange Rate API";

#[derive(Debug, Deserialize)]
struct Table {
    result: String,
    time_last_update_unix: u64,
    time_next_update_unix: u64,
    rates: HashMap<String, f64>,
}

fn read(data: &[u8]) -> Option<Table> {
    serde_json::from_slice(data)
        .ok()
        .filter(|table: &Table| table.result == "success")
}

/// What `amount` is worth, and how many days old the rate is. `None` when a
/// currency is unknown.
pub fn convert(
    cache: &Path,
    amount: f64,
    from: &str,
    to: &str,
) -> Result<Option<(f64, u64)>, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let saved = fs::read(cache).ok().and_then(|data| read(&data));
    let table = match saved {
        Some(table) if now < table.time_next_update_unix => table,
        // Old rates are better than none when there is no connection.
        saved => fetch(cache)
            .or(saved)
            .ok_or("Could not get exchange rates. Check the internet connection.")?,
    };
    let age = now.saturating_sub(table.time_last_update_unix) / 86_400;
    Ok(cross(&table, amount, from, to).map(|value| (value, age)))
}

fn cross(table: &Table, amount: f64, from: &str, to: &str) -> Option<f64> {
    let (from, to) = (table.rates.get(from)?, table.rates.get(to)?);
    let value = amount / from * to;
    if value.abs() < 1.0 {
        // Four digits that count, so that a few rials are not shown as nothing.
        return format!("{value:.3e}").parse().ok();
    }
    value.is_finite().then_some((value * 100.0).round() / 100.0)
}

fn fetch(cache: &Path) -> Option<Table> {
    let output = Command::new("curl")
        .args(["-fsS", "--proto", "=https", "--max-time", "6", "--max-filesize", "100000"])
        .args(["-A", "ntem", ADDRESS])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let table = read(&output.stdout).filter(|_| output.status.success())?;
    if let Some(folder) = cache.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let _ = fs::write(cache, &output.stdout);
    Some(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_saved_rates_while_they_are_current() {
        let cache = std::env::temp_dir().join(format!("ntem-rates-{}.json", std::process::id()));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let data = format!(
            r#"{{"result":"success","time_last_update_unix":{},"time_next_update_unix":{},
                "rates":{{"USD":1,"GHS":12,"EUR":0.9,"IRR":1300000}}}}"#,
            now - 90_000,
            now + 60
        );
        fs::write(&cache, data).unwrap();
        assert_eq!(convert(&cache, 20.0, "USD", "GHS").unwrap(), Some((240.0, 1)));
        assert_eq!(convert(&cache, 1.0, "GHS", "EUR").unwrap(), Some((0.075, 1)));
        assert_eq!(convert(&cache, 20.0, "IRR", "USD").unwrap(), Some((0.00001538, 1)));
        assert_eq!(convert(&cache, 1.0, "USD", "XXX").unwrap(), None);
        fs::remove_file(cache).unwrap();
        assert!(read(br#"{"result":"error"}"#).is_none());
    }
}
