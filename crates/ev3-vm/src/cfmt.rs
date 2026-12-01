//! C library behaviour the firmware relies on: glibc `rand()`, `printf` number formatting and
//! `sscanf("%f")`. Re-implemented from the C standard / glibc documented algorithms.

/// glibc `random()` TYPE_3 additive feedback generator, i.e. what `rand()` returns after
/// `srand(seed)` (the firmware never seeds, so the brick uses seed 1).
#[derive(Clone, Debug)]
pub struct GlibcRand {
    ring: [u32; 34],
    k: usize,
}

impl GlibcRand {
    pub fn new(seed: u32) -> Self {
        let mut r = [0u32; 34];
        let seed = if seed == 0 { 1 } else { seed };
        // srandom_r: r[i] = (16807 * r[i-1]) % 2147483647 via Schrage's method on int32
        let mut word = seed as i32 as i64;
        r[0] = word as u32;
        for slot in r.iter_mut().take(31).skip(1) {
            let hi = word / 127773;
            let lo = word % 127773;
            word = 16807 * lo - 2836 * hi;
            if word < 0 {
                word += 2147483647;
            }
            *slot = word as u32;
        }
        for i in 31..34 {
            r[i] = r[i - 31];
        }
        let mut g = GlibcRand { ring: r, k: 34 };
        for _ in 0..310 {
            g.step();
        }
        g
    }

    fn step(&mut self) -> u32 {
        let k = self.k;
        let v = self.ring[(k - 31) % 34].wrapping_add(self.ring[(k - 3) % 34]);
        self.ring[k % 34] = v;
        self.k = k + 1;
        if self.k >= 34 * 1000 {
            self.k -= 34 * 990;
        }
        v
    }

    /// Next `rand()` value (0 ..= 2^31-1).
    pub fn next(&mut self) -> i32 {
        (self.step() >> 1) as i32
    }
}

/// `printf("%.*f")` of a double (glibc rounding: exact value, ties to even); `prec < 0` = 6.
pub fn fixed(x: f64, prec: i32) -> String {
    let p = if prec < 0 { 6 } else { prec as usize };
    if x.is_nan() {
        return if x.is_sign_negative() { "-nan".into() } else { "nan".into() };
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf".into() } else { "inf".into() };
    }
    format!("{:.*}", p, x)
}

/// `printf("%.*e")`.
pub fn exp_fmt(x: f64, prec: i32, upper: bool) -> String {
    let p = if prec < 0 { 6 } else { prec as usize };
    if !x.is_finite() {
        let s = fixed(x, 0);
        return if upper { s.to_uppercase() } else { s };
    }
    let s = format!("{:.*e}", p, x);
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let e: i32 = exp.parse().unwrap_or(0);
    let sign = if e < 0 { '-' } else { '+' };
    let out = format!("{mant}{}{sign}{:02}", if upper { 'E' } else { 'e' }, e.abs());
    out
}

/// `printf("%.*g")`.
pub fn general(x: f64, prec: i32, upper: bool, alt: bool) -> String {
    let p = if prec < 0 {
        6
    } else if prec == 0 {
        1
    } else {
        prec
    };
    if !x.is_finite() {
        let s = fixed(x, 0);
        return if upper { s.to_uppercase() } else { s };
    }
    let e = exp_fmt(x, p - 1, false);
    let ex: i32 = e.rsplit_once('e').and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut s = if p > ex && ex >= -4 { fixed(x, p - 1 - ex) } else { exp_fmt(x, p - 1, upper) };
    if !alt {
        // strip trailing zeros of the fraction (and a trailing point)
        let (num, tail) = match s.find(['e', 'E']) {
            Some(i) => (s[..i].to_string(), s[i..].to_string()),
            None => (s.clone(), String::new()),
        };
        let num = if num.contains('.') { num.trim_end_matches('0').trim_end_matches('.').to_string() } else { num };
        s = num + &tail;
    }
    s
}

/// One printf conversion specification.
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub left: bool,
    pub plus: bool,
    pub space: bool,
    pub zero: bool,
    pub alt: bool,
    pub width: i32,
    pub prec: i32,
}

/// Applies width / sign / zero padding to a formatted number body.
pub fn pad_number(body: String, s: &Spec, numeric: bool) -> String {
    let mut body = body;
    if numeric && !body.starts_with('-') {
        if s.plus {
            body.insert(0, '+');
        } else if s.space {
            body.insert(0, ' ');
        }
    }
    let w = s.width.max(0) as usize;
    let n = body.chars().count();
    if n >= w {
        return body;
    }
    let fill = w - n;
    if s.left {
        body + &" ".repeat(fill)
    } else if s.zero && numeric {
        let sign_len = if body.starts_with(['-', '+', ' ']) { 1 } else { 0 };
        let (sign, rest) = body.split_at(sign_len);
        format!("{sign}{}{rest}", "0".repeat(fill))
    } else {
        " ".repeat(fill) + &body
    }
}

/// Argument for [`printf_one`].
#[derive(Clone, Copy, Debug)]
pub enum Arg {
    F(f64),
    I(i32),
}

/// Minimal `snprintf(buf, 1024, fmt, arg)` with ONE argument (STRINGS VALUE_FORMATTED /
/// NUMBER_FORMATTED). Conversions: `d i u x X o c f F e E g G s %`. A conversion that does not
/// match the argument type uses the converted argument (C would print garbage).
pub fn printf_one(fmt: &[u8], arg: Arg) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut used = false;
    while i < fmt.len() {
        let c = fmt[i];
        if c != b'%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        let mut s = Spec { prec: -1, ..Spec::default() };
        while i < fmt.len() {
            match fmt[i] {
                b'-' => s.left = true,
                b'+' => s.plus = true,
                b' ' => s.space = true,
                b'0' => s.zero = true,
                b'#' => s.alt = true,
                _ => break,
            }
            i += 1;
        }
        while i < fmt.len() && fmt[i].is_ascii_digit() {
            s.width = s.width.saturating_mul(10).saturating_add((fmt[i] - b'0') as i32);
            i += 1;
        }
        if i < fmt.len() && fmt[i] == b'.' {
            i += 1;
            s.prec = 0;
            while i < fmt.len() && fmt[i].is_ascii_digit() {
                s.prec = s.prec.saturating_mul(10).saturating_add((fmt[i] - b'0') as i32);
                i += 1;
            }
        }
        while i < fmt.len() && matches!(fmt[i], b'l' | b'h' | b'L' | b'z' | b'j' | b't') {
            i += 1;
        }
        if i >= fmt.len() {
            break;
        }
        let conv = fmt[i];
        i += 1;
        if conv == b'%' {
            out.push(b'%');
            continue;
        }
        let a = if used { Arg::I(0) } else { arg };
        used = true;
        let fv = match a {
            Arg::F(f) => f,
            Arg::I(v) => v as f64,
        };
        let iv = match a {
            Arg::F(f) => f as i32,
            Arg::I(v) => v,
        };
        let text = match conv {
            b'd' | b'i' => {
                let mut b = iv.unsigned_abs().to_string();
                if s.prec >= 0 && (b.len() as i32) < s.prec {
                    b = "0".repeat((s.prec as usize) - b.len()) + &b;
                }
                if iv < 0 {
                    b.insert(0, '-');
                }
                let mut sp = s.clone();
                if s.prec >= 0 {
                    sp.zero = false;
                }
                pad_number(b, &sp, true)
            }
            b'u' => pad_number((iv as u32).to_string(), &Spec { plus: false, space: false, ..s.clone() }, true),
            b'x' => pad_number(format!("{:x}", iv as u32), &Spec { plus: false, space: false, ..s.clone() }, true),
            b'X' => pad_number(format!("{:X}", iv as u32), &Spec { plus: false, space: false, ..s.clone() }, true),
            b'o' => pad_number(format!("{:o}", iv as u32), &Spec { plus: false, space: false, ..s.clone() }, true),
            b'c' => pad_number(((iv as u8) as char).to_string(), &s, false),
            b'f' | b'F' => {
                let b = fixed(fv, s.prec);
                let num = fv.is_finite();
                pad_number(if conv == b'F' { b.to_uppercase() } else { b }, &Spec { zero: s.zero && num, ..s.clone() }, true)
            }
            b'e' | b'E' => pad_number(exp_fmt(fv, s.prec, conv == b'E'), &Spec { zero: s.zero && fv.is_finite(), ..s.clone() }, true),
            b'g' | b'G' => pad_number(general(fv, s.prec, conv == b'G', s.alt), &Spec { zero: s.zero && fv.is_finite(), ..s.clone() }, true),
            b's' => pad_number("(null)".into(), &s, false),
            _ => String::new(),
        };
        out.extend_from_slice(text.as_bytes());
    }
    out
}

/// `sscanf(s, "%f", &x)`: parses the longest float prefix after white space. `None` when no
/// conversion happened.
pub fn scan_f32(s: &[u8]) -> Option<f32> {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    let start = i;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let rest: Vec<u8> = s[i..].iter().map(|c| c.to_ascii_lowercase()).collect();
    let neg = start < s.len() && s[start] == b'-';
    if rest.starts_with(b"nan") {
        return Some(if neg { -f32::NAN } else { f32::NAN });
    }
    if rest.starts_with(b"inf") {
        return Some(if neg { f32::NEG_INFINITY } else { f32::INFINITY });
    }
    let mut digits = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let ds = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > ds {
            i = j;
        }
    }
    let txt = std::str::from_utf8(&s[start..i]).ok()?;
    let txt = txt.strip_suffix('.').map(|t| format!("{t}.0")).unwrap_or_else(|| txt.to_string());
    let txt = if txt.starts_with('.') || txt.starts_with("-.") || txt.starts_with("+.") { txt.replacen('.', "0.", 1) } else { txt };
    txt.parse::<f32>().ok()
}

#[cfg(test)]
#[allow(clippy::approx_constant)] // 3.14159 is the firmware test value, not PI
mod tests {
    use super::*;

    #[test]
    fn glibc_rand_seed_1() {
        let mut r = GlibcRand::new(1);
        assert_eq!(r.next(), 1804289383);
        assert_eq!(r.next(), 846930886);
        assert_eq!(r.next(), 1681692777);
        assert_eq!(r.next(), 1714636915);
    }

    #[test]
    fn printf_fixed() {
        assert_eq!(fixed(2.5, 0), "2");
        assert_eq!(fixed(0.125, 2), "0.12");
        assert_eq!(fixed(f64::NAN, 2), "nan");
        assert_eq!(fixed(-1.5, -1), "-1.500000");
        assert_eq!(exp_fmt(1500.0, 2, false), "1.50e+03");
        assert_eq!(general(0.0001, -1, false, false), "0.0001");
        assert_eq!(general(1234567.0, -1, false, false), "1.23457e+06");
        assert_eq!(general(100.0, -1, false, false), "100");
        assert_eq!(String::from_utf8(printf_one(b"%5.1f|%-4d|%03d%%", Arg::F(3.14159))).unwrap(), "  3.1|0   |000%");
    }

    #[test]
    fn scanf() {
        assert_eq!(scan_f32(b"  12.5abc"), Some(12.5));
        assert_eq!(scan_f32(b"-3"), Some(-3.0));
        assert_eq!(scan_f32(b"5."), Some(5.0));
        assert_eq!(scan_f32(b".5"), Some(0.5));
        assert_eq!(scan_f32(b"1e3x"), Some(1000.0));
        assert_eq!(scan_f32(b"1e"), Some(1.0));
        assert_eq!(scan_f32(b"abc"), None);
        assert!(scan_f32(b"nan").unwrap().is_nan());
    }
}
