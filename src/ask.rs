/// Reference USD-based exchange rates for offline currency conversions.
const USD_RATES: &[(&str, f64)] = &[
    ("USD", 1.0),
    ("IDR", 16205.0),
    ("EUR", 0.92),
    ("GBP", 0.79),
    ("JPY", 153.5),
    ("MYR", 4.42),
    ("SGD", 1.34),
    ("KRW", 1390.0),
    ("INR", 84.4),
    ("AED", 3.6725),
    ("SAR", 3.75),
    ("THB", 34.6),
    ("AUD", 1.53),
    ("CAD", 1.39),
    ("CHF", 0.88),
    ("CNY", 7.24),
    ("HKD", 7.78),
    ("PHP", 58.6),
    ("VND", 25350.0),
    ("TRY", 34.4),
    ("BRL", 5.78),
    ("MXN", 20.1),
    ("NZD", 1.68),
    ("SEK", 10.8),
    ("NOK", 11.0),
    ("PLN", 4.05),
];

#[derive(Debug, Clone)]
pub struct AskResult {
    pub headline: String,
    pub detail: String,
    pub is_instant: bool,
}

/// Evaluates Quick Math (`12 * 7 =`), Currency (`100 usd to idr =`), or gives a helpful offline response.
pub fn evaluate_query(raw: &str) -> Option<AskResult> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let expr = trimmed.strip_suffix('=').unwrap_or(trimmed).trim();
    if expr.is_empty() {
        return None;
    }

    // 1. Try currency conversion: "<amount> <from> to/in/ke/into/->/=> <to>"
    if let Some(res) = try_currency(expr) {
        return Some(res);
    }

    // 2. Try unit & temperature conversion: "25 c to f", "10 km to mi", "2 gb to mb"
    if let Some(res) = try_unit_conversion(expr) {
        return Some(res);
    }

    // 3. Try arithmetic expression (+ - * / % ^ and parentheses)
    if let Some(val) = eval_math(expr) {
        let formatted = format_number(val);
        return Some(AskResult {
            headline: format!("{} = {}", expr, formatted),
            detail: "Quick math · evaluated offline".to_string(),
            is_instant: true,
        });
    }

    if trimmed.ends_with('=') {
        return Some(AskResult {
            headline: "Couldn't evaluate expression".to_string(),
            detail: "Try math (12 + 8) * 3 =, currency 100 usd to idr =, or units 10 km to mi =".to_string(),
            is_instant: false,
        });
    }

    Some(AskResult {
        headline: "Offline mode active".to_string(),
        detail: "End with '=' for instant math, currency, or unit conversion (e.g. 25 c to f =).".to_string(),
        is_instant: false,
    })
}

/// Splits a conversion expression on the final separator token.
/// Prefers `" to "` (and arrow shorthands `->` / `=>`) so source unit `"in"` (`"10 in to cm"`)
/// is never rewritten before matching; only checks `" into "` / `" in "` / `" ke "` when `" to "` is absent.
fn split_conversion_expr(expr: &str) -> Option<(String, String)> {
    let normalized = expr
        .to_ascii_lowercase()
        .replace("->", " to ")
        .replace("=>", " to ");
    if let Some((left, right)) = normalized.rsplit_once(" to ") {
        return Some((left.trim().to_string(), right.trim().to_string()));
    }
    let mut best: Option<(usize, usize)> = None;
    for sep in [" into ", " in ", " ke "] {
        if let Some(pos) = normalized.rfind(sep) {
            if best.map(|(bpos, _)| pos > bpos).unwrap_or(true) {
                best = Some((pos, sep.len()));
            }
        }
    }
    let (pos, len) = best?;
    Some((
        normalized[..pos].trim().to_string(),
        normalized[pos + len..].trim().to_string(),
    ))
}

fn try_unit_conversion(expr: &str) -> Option<AskResult> {
    let (left, right) = split_conversion_expr(expr)?;
    let right_tokens: Vec<&str> = right.split_whitespace().collect();
    if right_tokens.len() != 1 {
        return None;
    }
    let to_tok = right_tokens[0];
    let left_tokens: Vec<&str> = left.split_whitespace().collect();
    if left_tokens.len() != 2 {
        return None;
    }
    let val: f64 = left_tokens[0].replace(',', "").parse().ok()?;
    if !val.is_finite() {
        return None;
    }
    let from_tok = left_tokens[1];

    // Temperature
    let norm_temp = |u: &str| match u {
        "c" | "°c" | "celcius" | "celsius" => Some("°C"),
        "f" | "°f" | "fahrenheit" => Some("°F"),
        "k" | "kelvin" => Some("K"),
        _ => None,
    };
    if let (Some(fu), Some(tu)) = (norm_temp(from_tok), norm_temp(to_tok)) {
        let c = match fu {
            "°C" => val,
            "°F" => (val - 32.0) * 5.0 / 9.0,
            _ => val - 273.15,
        };
        let out = match tu {
            "°C" => c,
            "°F" => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        };
        if !out.is_finite() {
            return None;
        }
        return Some(AskResult {
            headline: format!("{} {} = {} {}", format_number(val), fu, format_number(out), tu),
            detail: "Temperature conversion · offline".to_string(),
            is_instant: true,
        });
    }

    // Linear unit groups: (category, base_multiplier, display_unit)
    let linear = |u: &str| -> Option<(&'static str, f64, &'static str)> {
        match u {
            "mm" => Some(("Length", 0.001, "mm")),
            "cm" => Some(("Length", 0.01, "cm")),
            "m" | "meter" | "meters" => Some(("Length", 1.0, "m")),
            "km" => Some(("Length", 1000.0, "km")),
            "in" | "inch" | "inches" => Some(("Length", 0.0254, "in")),
            "ft" | "feet" | "foot" => Some(("Length", 0.3048, "ft")),
            "mi" | "mile" | "miles" => Some(("Length", 1609.344, "mi")),
            "g" | "gram" | "grams" => Some(("Weight", 0.001, "g")),
            "kg" => Some(("Weight", 1.0, "kg")),
            "oz" => Some(("Weight", 0.028349523125, "oz")),
            "lb" | "lbs" => Some(("Weight", 0.45359237, "lb")),
            "kb" => Some(("Data", 1.0, "KB")),
            "mb" => Some(("Data", 1024.0, "MB")),
            "gb" => Some(("Data", 1024.0 * 1024.0, "GB")),
            "tb" => Some(("Data", 1024.0 * 1024.0 * 1024.0, "TB")),
            _ => None,
        }
    };
    if let (Some((c1, m1, d1)), Some((c2, m2, d2))) = (linear(from_tok), linear(to_tok)) {
        if c1 == c2 {
            let out = val * m1 / m2;
            if !out.is_finite() {
                return None;
            }
            return Some(AskResult {
                headline: format!("{} {} = {} {}", format_number(val), d1, format_number(out), d2),
                detail: format!("{} conversion · offline", c1),
                is_instant: true,
            });
        }
    }
    None
}

fn normalize_currency(tok: &str) -> Option<&'static str> {
    let up = tok.trim().to_ascii_uppercase();
    let code = match up.as_str() {
        "$" | "US$" | "USD" => "USD",
        "RP" | "RUPIAH" | "IDR" => "IDR",
        "RM" | "MYR" => "MYR",
        "S$" | "SGD" => "SGD",
        "€" | "EUR" => "EUR",
        "£" | "GBP" => "GBP",
        "¥" | "JPY" => "JPY",
        "₩" | "KRW" => "KRW",
        "₹" | "INR" => "INR",
        other => {
            return USD_RATES
                .iter()
                .find(|(c, _)| *c == other)
                .map(|(c, _)| *c);
        }
    };
    Some(code)
}

fn rate_for(code: &str) -> Option<f64> {
    USD_RATES.iter().find(|(c, _)| *c == code).map(|(_, r)| *r)
}

fn try_currency(expr: &str) -> Option<AskResult> {
    let (left, right) = split_conversion_expr(expr)?;
    let right_tokens: Vec<&str> = right.split_whitespace().collect();
    if right_tokens.len() != 1 {
        return None;
    }
    let to_code = normalize_currency(right_tokens[0])?;

    // Parse left side: either "$100" / "100 usd" / "rp 50000"
    let left_tokens: Vec<&str> = left.split_whitespace().collect();
    let (amount, from_code) = if left_tokens.len() == 2 {
        if let Ok(n) = left_tokens[0].replace(',', "").parse::<f64>() {
            (n, normalize_currency(left_tokens[1])?)
        } else if let Ok(n) = left_tokens[1].replace(',', "").parse::<f64>() {
            (n, normalize_currency(left_tokens[0])?)
        } else {
            return None;
        }
    } else if left_tokens.len() == 1 {
        let tok = left_tokens[0];
        if let Some(rest) = tok.strip_prefix('$') {
            (rest.replace(',', "").parse::<f64>().ok()?, "USD")
        } else if let Some(rest) = tok.strip_prefix("rp") {
            (rest.replace(',', "").parse::<f64>().ok()?, "IDR")
        } else if let Some(rest) = tok.strip_prefix("rm") {
            (rest.replace(',', "").parse::<f64>().ok()?, "MYR")
        } else {
            return None;
        }
    } else {
        return None;
    };

    if !amount.is_finite() {
        return None;
    }
    let r_from = rate_for(from_code)?;
    let r_to = rate_for(to_code)?;
    let converted = amount * (r_to / r_from);
    if !converted.is_finite() {
        return None;
    }
    let unit_rate = r_to / r_from;

    Some(AskResult {
        headline: format!(
            "{} {} = {} {}",
            format_number(amount),
            from_code,
            format_currency_val(converted, to_code),
            to_code
        ),
        detail: format!(
            "1 {} = {} {} · Offline reference rates",
            from_code,
            format_number(unit_rate),
            to_code
        ),
        is_instant: true,
    })
}

fn format_currency_val(val: f64, code: &str) -> String {
    let val = if val.abs() < 1e-12 { 0.0 } else { val };
    let zero_dec = matches!(code, "IDR" | "JPY" | "KRW" | "VND");
    if zero_dec {
        if val.abs() < 1e15 {
            format_with_commas(val.round() as i64)
        } else {
            format!("{:.0}", val)
        }
    } else {
        let s = format!("{:.2}", val);
        if s == "-0.00" { "0.00".to_string() } else { s }
    }
}

fn format_with_commas(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

pub fn format_number(val: f64) -> String {
    let val = if val.abs() < 1e-12 { 0.0 } else { val };
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e12 {
        format_with_commas(val.round() as i64)
    } else {
        let s = format!("{:.6}", val);
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

const MAX_MATH_LEN: usize = 512;
const MAX_RECURSION_DEPTH: usize = 64;

/// Offline recursive-descent arithmetic evaluator supporting `+ - * / % ^` and `()`.
/// Bounded in both input length and recursion depth so malformed input can never overflow the stack.
pub fn eval_math(input: &str) -> Option<f64> {
    if input.len() > MAX_MATH_LEN {
        return None;
    }
    let cleaned = input.replace('×', "*").replace('÷', "/").replace(' ', "");
    if cleaned.is_empty() || cleaned.len() > MAX_MATH_LEN {
        return None;
    }
    let bytes = cleaned.as_bytes();
    let mut pos = 0usize;
    let val = parse_add_sub(bytes, &mut pos, 0)?;
    if pos == bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn parse_add_sub(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    if depth > MAX_RECURSION_DEPTH {
        return None;
    }
    let mut lhs = parse_mul_div(b, pos, depth + 1)?;
    while *pos < b.len() {
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs += parse_mul_div(b, pos, depth + 1)?;
            }
            b'-' => {
                *pos += 1;
                lhs -= parse_mul_div(b, pos, depth + 1)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_mul_div(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    if depth > MAX_RECURSION_DEPTH {
        return None;
    }
    let mut lhs = parse_pow(b, pos, depth + 1)?;
    while *pos < b.len() {
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs *= parse_pow(b, pos, depth + 1)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_pow(b, pos, depth + 1)?;
                if rhs.abs() < 1e-15 {
                    return None;
                }
                lhs /= rhs;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_pow(b, pos, depth + 1)?;
                if rhs.abs() < 1e-15 {
                    return None;
                }
                lhs %= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_pow(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    if depth > MAX_RECURSION_DEPTH {
        return None;
    }
    let base = parse_unary(b, pos, depth + 1)?;
    if *pos < b.len() && b[*pos] == b'^' {
        *pos += 1;
        let exp = parse_pow(b, pos, depth + 1)?;
        Some(base.powf(exp))
    } else {
        Some(base)
    }
}

fn parse_unary(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    if depth > MAX_RECURSION_DEPTH {
        return None;
    }
    if *pos < b.len() {
        if b[*pos] == b'-' {
            *pos += 1;
            return Some(-parse_unary(b, pos, depth + 1)?);
        }
        if b[*pos] == b'+' {
            *pos += 1;
            return parse_unary(b, pos, depth + 1);
        }
    }
    parse_primary(b, pos, depth + 1)
}

fn parse_primary(b: &[u8], pos: &mut usize, depth: usize) -> Option<f64> {
    if depth > MAX_RECURSION_DEPTH || *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let val = parse_add_sub(b, pos, depth + 1)?;
        if *pos < b.len() && b[*pos] == b')' {
            *pos += 1;
            return Some(val);
        }
        return None;
    }
    let start = *pos;
    let mut has_dot = false;
    while *pos < b.len() && (b[*pos].is_ascii_digit() || (!has_dot && b[*pos] == b'.')) {
        if b[*pos] == b'.' {
            has_dot = true;
        }
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    let s = std::str::from_utf8(&b[start..*pos]).ok()?;
    s.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_math_and_rejects_bad_or_deep_inputs() {
        assert_eq!(eval_math("(12 + 8) * 3"), Some(60.0));
        assert_eq!(eval_math("2^10"), Some(1024.0));
        assert_eq!(eval_math("10 / 0"), None);
        assert_eq!(eval_math(""), None);
        let deep = format!("{}1{}", "(".repeat(200), ")".repeat(200));
        assert_eq!(eval_math(&deep), None);
    }

    #[test]
    fn evaluates_currency_conversions() {
        let res = evaluate_query("100 usd to idr =").expect("valid currency");
        assert!(res.is_instant);
        assert!(res.headline.contains("IDR"));
        assert!(evaluate_query("").is_none());
    }

    #[test]
    fn evaluates_temperature_and_unit_conversions() {
        let temp = evaluate_query("25 c to f =").expect("temp conversion");
        assert!(temp.is_instant);
        assert!(temp.headline.contains("77"));
        let dist = evaluate_query("10 km to mi =").expect("length conversion");
        assert!(dist.is_instant);
        assert!(dist.headline.contains("6.21"));
        let data = evaluate_query("2 gb to mb =").expect("data conversion");
        assert!(data.is_instant);
        assert!(data.headline.contains("2,048"));
    }

    #[test]
    fn converts_inches_and_guards_non_finite_extremes_and_ai_passthrough() {
        // "in" (inches) source unit works with both "to" and "in" separators
        let inches = evaluate_query("10 in to cm =").expect("inches to cm");
        assert!(inches.is_instant);
        assert!(inches.headline.contains("25.4 cm"), "got: {}", inches.headline);

        let feet = evaluate_query("12 in to ft =").expect("inches to ft");
        assert!(feet.is_instant);
        assert!(feet.headline.contains("1 ft"), "got: {}", feet.headline);

        let inches_in = evaluate_query("10 in in cm =").expect("inches in cm");
        assert!(inches_in.is_instant);
        assert!(inches_in.headline.contains("25.4 cm"), "got: {}", inches_in.headline);

        // NaN / Inf currency inputs must be rejected
        let nan_q = evaluate_query("nan usd to idr =").expect("result");
        assert!(!nan_q.is_instant);
        let inf_q = evaluate_query("inf usd to eur =").expect("result");
        assert!(!inf_q.is_instant);

        // Extreme negative currency amount must never panic or emit "--"
        let huge_neg = evaluate_query("-1e20 usd to idr =").expect("huge neg currency");
        assert!(huge_neg.is_instant);
        assert!(!huge_neg.headline.contains("--"), "got: {}", huge_neg.headline);
        assert_eq!(format_with_commas(i64::MIN), "-9,223,372,036,854,775,808");

        // Trailing natural-language questions must NOT hijack AI prompts
        let ai_curr = evaluate_query("100 usd to idr why is it so high").expect("ai passthrough");
        assert!(!ai_curr.is_instant);
        let ai_unit = evaluate_query("10 km to mi please explain").expect("ai passthrough");
        assert!(!ai_unit.is_instant);

        // Negative zero normalization
        assert_eq!(format_number(-1e-7), "0");
        assert_eq!(format_number(-1e-15), "0");
    }
}
