pub struct CalcResult {
    pub display: String,
    pub raw: String,
    pub subtitle: String,
}

pub fn eval(input: &str) -> Option<CalcResult> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();

    // 1) Hex color to RGB: "#1b2029" or "#fff"
    if let Some(hex) = s.strip_prefix('#') {
        if let Some((r, g, b)) = parse_hex_color(hex) {
            let rgb = format!("rgb({}, {}, {})", r, g, b);
            return Some(CalcResult {
                display: format!("{}  ({})", rgb, s.to_uppercase()),
                raw: rgb,
                subtitle: "Color converter (copy RGB)".to_string(),
            });
        }
    }

    // 2) Number base conversions: "255 in hex", "0xff to dec", "42 in bin"
    if let Some((lhs, rhs)) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))
    {
        let base_target = rhs.trim();
        if matches!(base_target, "hex" | "bin" | "oct" | "dec") {
            if let Some(n) = parse_int_literal(lhs.trim()) {
                let (out, label) = match base_target {
                    "hex" => (format!("0x{:X}", n), "Decimal / Int to Hex"),
                    "bin" => (format!("0b{:b}", n), "Integer to Binary"),
                    "oct" => (format!("0o{:o}", n), "Integer to Octal"),
                    _ => (format!("{}", n), "Base to Decimal"),
                };
                return Some(CalcResult {
                    display: format!("= {}", out),
                    raw: out,
                    subtitle: label.to_string(),
                });
            }
        }
    }

    // 3) Check percentage phrase: "18% of 2400"
    if let Some((left, right)) = lower.split_once("% of ") {
        let pct: f64 = left.trim().parse().ok()?;
        let base: f64 = right.trim().parse().ok()?;
        let val = base * (pct / 100.0);
        let fmt = format_num(val);
        return Some(CalcResult {
            display: format!("= {}", fmt),
            raw: fmt,
            subtitle: format!("{}% of {}", left.trim(), right.trim()),
        });
    }

    // 4) Check unit conversions: "5 km to mi", "32 c to f", "2 hr in min"
    if let Some((lhs, unit_to)) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))
    {
        let parts: Vec<&str> = lhs.split_whitespace().collect();
        if parts.len() == 2 {
            if let Ok(v) = parts[0].parse::<f64>() {
                let from = parts[1];
                let to = unit_to.trim();
                if let Some((res, label)) = convert_unit(v, from, to) {
                    let fmt = format_num(res);
                    return Some(CalcResult {
                        display: format!("= {} {}", fmt, to),
                        raw: format!("{} {}", fmt, to),
                        subtitle: label.to_string(),
                    });
                }
            }
        }
    }

    // 5) Check "250 + 18%" or "250 - 18%"
    if lower.ends_with('%') {
        let stripped = lower.trim_end_matches('%').trim();
        for op in ['+', '-'] {
            if let Some((a, b)) = stripped.rsplit_once(op) {
                if let (Ok(base), Ok(pct)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                    let delta = base * (pct / 100.0);
                    let val = if op == '+' { base + delta } else { base - delta };
                    let fmt = format_num(val);
                    return Some(CalcResult {
                        display: format!("= {}", fmt),
                        raw: fmt,
                        subtitle: "Percentage math".to_string(),
                    });
                }
            }
        }
    }

    // 6) Standard arithmetic expression: must contain at least one operator
    if !s.chars().any(|c| "+-*/^()".contains(c)) {
        return None;
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || "+-*/^(). ".contains(c))
    {
        return None;
    }
    let val = parse_expr(s)?;
    if !val.is_finite() {
        return None;
    }
    let fmt = format_num(val);
    Some(CalcResult {
        display: format!("= {}", fmt),
        raw: fmt,
        subtitle: "Instant offline math".to_string(),
    })
}

fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim();
    if h.len() == 3 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        let chars: Vec<char> = h.chars().collect();
        let r = u8::from_str_radix(&format!("{}{}", chars[0], chars[0]), 16).ok()?;
        let g = u8::from_str_radix(&format!("{}{}", chars[1], chars[1]), 16).ok()?;
        let b = u8::from_str_radix(&format!("{}{}", chars[2], chars[2]), 16).ok()?;
        Some((r, g, b))
    } else if h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some((r, g, b))
    } else {
        None
    }
}

fn parse_int_literal(s: &str) -> Option<i64> {
    if let Some(rest) = s.strip_prefix("0x") {
        i64::from_str_radix(rest, 16).ok()
    } else if let Some(rest) = s.strip_prefix("0b") {
        i64::from_str_radix(rest, 2).ok()
    } else if let Some(rest) = s.strip_prefix("0o") {
        i64::from_str_radix(rest, 8).ok()
    } else {
        s.parse::<i64>().ok()
    }
}

fn convert_unit(v: f64, from: &str, to: &str) -> Option<(f64, &'static str)> {
    match (from, to) {
        ("km", "mi") | ("km", "miles") => Some((v * 0.621371, "Length conversion")),
        ("mi", "km") | ("miles", "km") => Some((v / 0.621371, "Length conversion")),
        ("m", "km") => Some((v / 1000.0, "Length conversion")),
        ("km", "m") => Some((v * 1000.0, "Length conversion")),
        ("m", "ft") => Some((v * 3.28084, "Length conversion")),
        ("ft", "m") => Some((v / 3.28084, "Length conversion")),
        ("cm", "in") | ("cm", "inch") => Some((v / 2.54, "Length conversion")),
        ("in", "cm") | ("inch", "cm") => Some((v * 2.54, "Length conversion")),
        ("kg", "lb") | ("kg", "lbs") => Some((v * 2.20462, "Weight conversion")),
        ("lb", "kg") | ("lbs", "kg") => Some((v / 2.20462, "Weight conversion")),
        ("g", "oz") => Some((v * 0.035274, "Weight conversion")),
        ("oz", "g") => Some((v / 0.035274, "Weight conversion")),
        ("c", "f") => Some((v * 9.0 / 5.0 + 32.0, "Temperature conversion")),
        ("f", "c") => Some(((v - 32.0) * 5.0 / 9.0, "Temperature conversion")),
        ("tb", "gb") => Some((v * 1024.0, "Storage conversion")),
        ("gb", "tb") => Some((v / 1024.0, "Storage conversion")),
        ("gb", "mb") => Some((v * 1024.0, "Storage conversion")),
        ("mb", "gb") => Some((v / 1024.0, "Storage conversion")),
        ("mb", "kb") => Some((v * 1024.0, "Storage conversion")),
        ("kb", "mb") => Some((v / 1024.0, "Storage conversion")),
        ("hr", "min") | ("h", "min") => Some((v * 60.0, "Time conversion")),
        ("min", "hr") | ("min", "h") => Some((v / 60.0, "Time conversion")),
        ("min", "sec") | ("min", "s") => Some((v * 60.0, "Time conversion")),
        ("sec", "min") | ("s", "min") => Some((v / 60.0, "Time conversion")),
        ("l", "gal") => Some((v * 0.264172, "Volume conversion")),
        ("gal", "l") => Some((v / 0.264172, "Volume conversion")),
        _ => None,
    }
}

fn format_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e14 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{:.2}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Parser<'a> {
    chars: &'a [u8],
    pos: usize,
}

fn parse_expr(input: &str) -> Option<f64> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut p = Parser {
        chars: &bytes,
        pos: 0,
    };
    let val = p.expr()?;
    if p.pos == p.chars.len() {
        Some(val)
    } else {
        None
    }
}

impl<'a> Parser<'a> {
    fn expr(&mut self) -> Option<f64> {
        let mut left = self.term()?;
        while self.pos < self.chars.len() {
            match self.chars[self.pos] {
                b'+' => {
                    self.pos += 1;
                    left += self.term()?;
                }
                b'-' => {
                    self.pos += 1;
                    left -= self.term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn term(&mut self) -> Option<f64> {
        let mut left = self.power()?;
        while self.pos < self.chars.len() {
            match self.chars[self.pos] {
                b'*' => {
                    self.pos += 1;
                    left *= self.power()?;
                }
                b'/' => {
                    self.pos += 1;
                    let r = self.power()?;
                    if r.abs() < 1e-15 {
                        return None;
                    }
                    left /= r;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.pos < self.chars.len() && self.chars[self.pos] == b'^' {
            self.pos += 1;
            let exp = self.power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn unary(&mut self) -> Option<f64> {
        if self.pos < self.chars.len() {
            if self.chars[self.pos] == b'-' {
                self.pos += 1;
                return Some(-self.unary()?);
            }
            if self.chars[self.pos] == b'+' {
                self.pos += 1;
                return self.unary();
            }
        }
        self.primary()
    }

    fn primary(&mut self) -> Option<f64> {
        if self.pos >= self.chars.len() {
            return None;
        }
        if self.chars[self.pos] == b'(' {
            self.pos += 1;
            let v = self.expr()?;
            if self.pos < self.chars.len() && self.chars[self.pos] == b')' {
                self.pos += 1;
                return Some(v);
            }
            return None;
        }
        let start = self.pos;
        while self.pos < self.chars.len()
            && (self.chars[self.pos].is_ascii_digit() || self.chars[self.pos] == b'.')
        {
            self.pos += 1;
        }
        if start == self.pos {
            return None;
        }
        std::str::from_utf8(&self.chars[start..self.pos])
            .ok()?
            .parse::<f64>()
            .ok()
    }
}
