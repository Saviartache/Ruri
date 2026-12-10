pub fn calculate(input: &str, base: f64, colors: bool) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.len() > 512 {
        return None;
    }
    let input = input.to_ascii_lowercase();
    if colors && (input.starts_with('#') || input.starts_with("rgb(")) {
        return color(&input);
    }
    let input = input.replace('×', "*").replace('÷', "/").replace(',', ".");
    let (expr, unit) = input
        .split_once(" to ")
        .or_else(|| input.split_once(" в "))
        .unwrap_or((&input, ""));
    let expr = expr.trim();
    for from in ["rem", "em", "px"] {
        if let Some(value) = expr.strip_suffix(from) {
            let n = value.trim().parse::<f64>().ok()?;
            let (n, to) = match (from, unit.trim()) {
                ("rem" | "em", "" | "px") => (n * base, "px"),
                ("px", "" | "rem") => (n / base, "rem"),
                ("px", "em") => (n / base, "em"),
                _ => return None,
            };
            return Some(format!("{} {to}", display(n)?));
        }
    }
    if !unit.is_empty() || expr.parse::<f64>().is_ok() || !expr.is_ascii() {
        return None;
    }
    let mut parser = Parser(expr);
    let number = parser.expression(0, 0)?;
    parser.0.trim().is_empty().then_some(())?;
    display(number)
}

fn display(n: f64) -> Option<String> {
    if !n.is_finite() {
        return None;
    }
    if n == 0. {
        return Some("0".into());
    }
    if n.fract() == 0. || !(1e-8..1e14).contains(&n.abs()) {
        return Some(n.to_string());
    }
    let digits = (14 - n.abs().log10().floor() as i32).max(0) as usize;
    let value = format!("{n:.digits$}");
    Some(value.trim_end_matches('0').trim_end_matches('.').into())
}

fn color(input: &str) -> Option<String> {
    if let Some(hex) = input.strip_prefix('#') {
        if !matches!(hex.len(), 3 | 6) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let n = hex.len() / 3;
        let channel = |i| {
            let value = u8::from_str_radix(&hex[i * n..i * n + n], 16).ok()?;
            Some(if n == 1 { value * 17 } else { value })
        };
        let (r, g, b) = (channel(0)?, channel(1)?, channel(2)?);
        return Some(format!("rgb({r}, {g}, {b})"));
    }
    let rgb = input.strip_prefix("rgb(")?.strip_suffix(')')?;
    let mut channels = rgb.split(',').map(|s| s.trim().parse::<u8>().ok());
    let (r, g, b) = (channels.next()??, channels.next()??, channels.next()??);
    channels
        .next()
        .is_none()
        .then(|| format!("#{r:02X}{g:02X}{b:02X}"))
}

struct Parser<'a>(&'a str);

impl Parser<'_> {
    fn take(&mut self, prefix: &str) -> bool {
        self.0 = self.0.trim_start();
        if let Some(rest) = self.0.strip_prefix(prefix) {
            self.0 = rest;
            return true;
        }
        false
    }

    fn expression(&mut self, minimum: u8, depth: u8) -> Option<f64> {
        if depth > 32 {
            return None;
        }
        let mut left = self.atom(depth + 1)?;
        loop {
            self.0 = self.0.trim_start();
            let op = self.0.as_bytes().first().copied();
            let (power, right_power) = match op {
                Some(b'+' | b'-') => (1, 2),
                Some(b'*' | b'/') => (3, 4),
                Some(b'^') => (6, 6),
                Some(b'%') => (7, 0),
                _ => break,
            };
            if power < minimum {
                break;
            }
            self.0 = &self.0[1..];
            if op == Some(b'%') {
                left /= 100.;
                continue;
            }
            let right = self.expression(right_power, depth + 1)?;
            left = match op? {
                b'+' => left + right,
                b'-' => left - right,
                b'*' => left * right,
                b'/' => left / right,
                b'^' => left.powf(right),
                _ => return None,
            };
            if !left.is_finite() {
                return None;
            }
        }
        Some(left)
    }

    fn atom(&mut self, depth: u8) -> Option<f64> {
        if self.take("-") {
            return Some(-self.expression(5, depth)?);
        }
        if self.take("+") {
            return self.expression(5, depth);
        }
        if self.take("pi") {
            return Some(std::f64::consts::PI);
        }
        let len = self.0.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (function, rest) = self.0.split_at(len);
        self.0 = rest;
        if self.take("(") {
            let n = self.expression(0, depth)?;
            self.take(")").then_some(())?;
            let value = match function {
                "" => n,
                "sqrt" => n.sqrt(),
                "abs" => n.abs(),
                "round" => n.round(),
                "sin" => n.sin(),
                "cos" => n.cos(),
                "tan" => n.tan(),
                "ln" => n.ln(),
                "log" => n.log10(),
                _ => return None,
            };
            return value.is_finite().then_some(value);
        }
        if !function.is_empty() {
            return None;
        }
        let len = self
            .0
            .bytes()
            .take_while(|c| c.is_ascii_digit() || *c == b'.')
            .count();
        let (value, rest) = self.0.split_at(len);
        self.0 = rest;
        let n = value.parse::<f64>().ok()?;
        n.is_finite().then_some(n)
    }
}

#[cfg(test)]
#[path = "../tests/eval/mod.rs"]
mod tests;
