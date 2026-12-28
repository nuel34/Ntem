//! Converts between units, as in "10 km to miles", and reads money amounts.

/// Names, what is measured, and how to reach the base unit: value * factor + offset.
type Unit = (&'static [&'static str], &'static str, f64, f64);

const UNITS: &[Unit] = &[
    (&["mm", "millimetre", "millimeter"], "length", 0.001, 0.0),
    (&["cm", "centimetre", "centimeter"], "length", 0.01, 0.0),
    (&["m", "metre", "meter"], "length", 1.0, 0.0),
    (&["km", "kilometre", "kilometer"], "length", 1000.0, 0.0),
    (&["in", "inch", "inches", "\""], "length", 0.0254, 0.0),
    (&["ft", "foot", "feet", "'"], "length", 0.3048, 0.0),
    (&["yd", "yard"], "length", 0.9144, 0.0),
    (&["mi", "mile"], "length", 1609.344, 0.0),
    (&["nmi", "nautical mile"], "length", 1852.0, 0.0),
    (&["mg", "milligram"], "weight", 1e-6, 0.0),
    (&["g", "gram"], "weight", 0.001, 0.0),
    (&["kg", "kilo", "kilogram"], "weight", 1.0, 0.0),
    (&["t", "tonne"], "weight", 1000.0, 0.0),
    (&["oz", "ounce"], "weight", 0.028349523125, 0.0),
    (&["lb", "pound"], "weight", 0.45359237, 0.0),
    (&["st", "stone"], "weight", 6.35029318, 0.0),
    (&["c", "°c", "celsius"], "temperature", 1.0, 273.15),
    (&["f", "°f", "fahrenheit"], "temperature", 5.0 / 9.0, 459.67 * 5.0 / 9.0),
    (&["k", "kelvin"], "temperature", 1.0, 0.0),
    (&["ml", "millilitre", "milliliter"], "volume", 0.001, 0.0),
    (&["l", "litre", "liter"], "volume", 1.0, 0.0),
    (&["tsp", "teaspoon"], "volume", 0.00492892159375, 0.0),
    (&["tbsp", "tablespoon"], "volume", 0.01478676478125, 0.0),
    (&["fl oz", "fluid ounce"], "volume", 0.0295735295625, 0.0),
    (&["cup"], "volume", 0.2365882365, 0.0),
    (&["pt", "pint"], "volume", 0.473176473, 0.0),
    (&["gal", "gallon"], "volume", 3.785411784, 0.0),
    (&["m2", "m²", "sqm", "square metre", "square meter"], "area", 1.0, 0.0),
    (&["ft2", "ft²", "sqft", "square foot", "square feet"], "area", 0.09290304, 0.0),
    (&["acre"], "area", 4046.8564224, 0.0),
    (&["ha", "hectare"], "area", 10_000.0, 0.0),
    (&["km2", "km²", "square kilometre", "square kilometer"], "area", 1e6, 0.0),
    (&["mi2", "mi²", "square mile"], "area", 2_589_988.110336, 0.0),
    (&["km/h", "kmh", "kph"], "speed", 1.0 / 3.6, 0.0),
    (&["mph"], "speed", 0.44704, 0.0),
    (&["m/s"], "speed", 1.0, 0.0),
    (&["knot", "kn"], "speed", 1852.0 / 3600.0, 0.0),
    (&["ms", "millisecond"], "time", 0.001, 0.0),
    (&["s", "sec", "second"], "time", 1.0, 0.0),
    (&["min", "minute"], "time", 60.0, 0.0),
    (&["h", "hr", "hour"], "time", 3600.0, 0.0),
    (&["day"], "time", 86_400.0, 0.0),
    (&["week"], "time", 604_800.0, 0.0),
    (&["b", "byte"], "data", 1.0, 0.0),
    (&["kb", "kilobyte"], "data", 1e3, 0.0),
    (&["mb", "megabyte"], "data", 1e6, 0.0),
    (&["gb", "gigabyte"], "data", 1e9, 0.0),
    (&["tb", "terabyte"], "data", 1e12, 0.0),
    (&["kib"], "data", 1024.0, 0.0),
    (&["mib"], "data", 1_048_576.0, 0.0),
    (&["gib"], "data", 1_073_741_824.0, 0.0),
    (&["tib"], "data", 1_099_511_627_776.0, 0.0),
];

const MONEY: &[(&[&str], &str)] = &[
    (&["$", "dollar"], "USD"),
    (&["€", "euro"], "EUR"),
    (&["£", "pound", "quid"], "GBP"),
    (&["₵", "gh₵", "cedi"], "GHS"),
    (&["₦", "naira"], "NGN"),
    (&["¥", "yen"], "JPY"),
    (&["₹", "rupee"], "INR"),
    (&["rand"], "ZAR"),
];

#[derive(Debug, PartialEq)]
pub struct Request {
    amount: f64,
    from: String,
    to: String,
}

/// Reads "10 km to miles", "72f in c" or "$20 to ghs".
pub fn parse(query: &str) -> Option<Request> {
    let query = query.trim();
    let digits = query.find(|c: char| c.is_ascii_digit() || c == '.' || c == '-')?;
    let (symbol, rest) = query.split_at(digits);
    let end = rest
        .char_indices()
        .find(|(at, c)| !(c.is_ascii_digit() || matches!(c, '.' | ',') || (*at == 0 && *c == '-')))
        .map_or(rest.len(), |(at, _)| at);
    let amount = rest[..end].replace(',', "").parse().ok()?;
    let rest = format!("{} {}", symbol.trim(), &rest[end..]).to_lowercase();
    let words: Vec<_> = rest.split_whitespace().collect();
    // The first or last "in" may mean inches, so there must be words on both sides.
    let at = (1..words.len().checked_sub(1)?)
        .find(|at| matches!(words[*at], "to" | "in" | "into" | "as" | "="))?;
    Some(Request {
        amount,
        from: words[..at].join(" "),
        to: words[at + 1..].join(" "),
    })
}

fn is_named(names: &[&str], word: &str) -> bool {
    names.contains(&word)
        || word
            .strip_suffix('s')
            .is_some_and(|single| single.len() > 2 && names.contains(&single))
}

impl Request {
    /// The converted value and the unit it is in, if both measure the same thing.
    pub fn convert(&self) -> Option<(f64, &'static str)> {
        let unit = |word: &str| UNITS.iter().find(|unit| is_named(unit.0, word));
        let (from, to) = (unit(&self.from)?, unit(&self.to)?);
        if from.1 != to.1 {
            return None;
        }
        let base = self.amount * from.2 + from.3;
        Some((round((base - to.3) / to.2), to.0[0]))
    }

    /// The amount and the two currency codes, if this can be about money.
    pub fn money(&self) -> Option<(f64, String, String)> {
        let code = |word: &str| {
            let known = MONEY.iter().find(|(names, _)| is_named(names, word));
            match known {
                Some((_, code)) => Some(code.to_string()),
                None if word.len() == 3 && word.bytes().all(|b| b.is_ascii_alphabetic()) => {
                    Some(word.to_uppercase())
                }
                None => None,
            }
        };
        Some((self.amount, code(&self.from)?, code(&self.to)?))
    }
}

/// Keeps seven significant digits, which hides binary rounding.
fn round(value: f64) -> f64 {
    format!("{value:.6e}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_what_people_type() {
        let convert = |query: &str| parse(query).and_then(|request| request.convert());
        assert_eq!(convert("10 km to miles"), Some((6.213712, "mi")));
        assert_eq!(convert("72f in c"), Some((22.22222, "c")));
        assert_eq!(convert("-40 C to F"), Some((-40.0, "f")));
        assert_eq!(convert("5 in to cm"), Some((12.7, "cm")));
        assert_eq!(convert("10 cm in in"), Some((3.937008, "in")));
        assert_eq!(convert("1,500 m to km"), Some((1.5, "km")));
        assert_eq!(convert("8 fl oz to cups"), Some((1.0, "cup")));
        assert_eq!(convert("2 gib to mb"), Some((2147.484, "mb")));
        assert_eq!(convert("90 min to h"), Some((1.5, "h")));
        for wrong in ["10 km to kg", "km to miles", "10 km", "10 km to", "24 * 16", "3 blind mice"] {
            assert_eq!(convert(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn reads_money() {
        let money = |query: &str| parse(query).and_then(|request| request.money());
        let expected = |amount, from: &str, to: &str| Some((amount, from.into(), to.into()));
        assert_eq!(money("$20 to ghs"), expected(20.0, "USD", "GHS"));
        assert_eq!(money("100 cedis in euros"), expected(100.0, "GHS", "EUR"));
        assert_eq!(money("5 usd to £"), expected(5.0, "USD", "GBP"));
        assert_eq!(money("5 apples to pears"), None);
    }
}
