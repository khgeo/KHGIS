//! Formulas of `x` and `y` for the function surface: `sin(r)/r`, `x^2 - y^2`, `(x+y)*exp(-x^2)`.

/// A formula read once and worked out at many places.
#[derive(Clone, Debug, PartialEq)]
pub enum Formula {
    Num(f64),
    X,
    Y,
    Neg(Box<Formula>),
    Two(char, Box<Formula>, Box<Formula>),
    Of(&'static str, Vec<Formula>),
}

/// The functions, each with how many values it takes.
const FUNCTIONS: [(&str, usize); 19] = [
    ("sin", 1),
    ("cos", 1),
    ("tan", 1),
    ("asin", 1),
    ("acos", 1),
    ("atan", 1),
    ("atan2", 2),
    ("sinh", 1),
    ("cosh", 1),
    ("tanh", 1),
    ("exp", 1),
    ("ln", 1),
    ("log", 1),
    ("sqrt", 1),
    ("abs", 1),
    ("floor", 1),
    ("sign", 1),
    ("min", 2),
    ("max", 2),
];
/// The deepest a formula nests.
const DEEPEST: usize = 60;
/// The longest a formula is.
const LONGEST: usize = 600;

/// The ready ones: a name, the formula and how far each way it is drawn.
pub const READY: [(&str, &str, f64); 12] = [
    ("Peaks", "3*(1-x)^2*exp(-x^2-(y+1)^2) - 10*(x/5-x^3-y^5)*exp(-x^2-y^2) - exp(-(x+1)^2-y^2)/3", 3.0),
    ("Ripple", "sin(r)/r", 12.0),
    ("Waves", "sin(x)*cos(y)", 6.0),
    ("Saddle", "x^2 - y^2", 3.0),
    ("Bowl", "x^2 + y^2", 3.0),
    ("Bell", "exp(-(x^2+y^2)/2)", 3.0),
    ("Rastrigin", "20 + x^2 + y^2 - 10*(cos(2*pi*x) + cos(2*pi*y))", 3.0),
    ("Ackley", "20 + e - 20*exp(-0.2*sqrt((x^2+y^2)/2)) - exp((cos(2*pi*x)+cos(2*pi*y))/2)", 4.0),
    ("Himmelblau", "(x^2+y-11)^2 + (x+y^2-7)^2", 5.0),
    ("Funnel", "ln(x^2 + y^2 + 0.05)", 3.0),
    ("Pyramid", "max(abs(x), abs(y))", 100.0),
    ("Valley", "(1-x)^2 + 5*(y-x^2)^2", 2.0),
];

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
    deep: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<u8> {
        while self.s.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.s.get(self.at).copied()
    }
    fn takes(&mut self, c: u8) -> bool {
        let yes = self.next() == Some(c);
        self.at += usize::from(yes);
        yes
    }
    fn sum(&mut self) -> Result<Formula, String> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return Err("the formula nests too deep".into());
        }
        let mut a = self.product()?;
        while let Some(c @ (b'+' | b'-')) = self.next() {
            self.at += 1;
            a = Formula::Two(c as char, Box::new(a), Box::new(self.product()?));
        }
        self.deep -= 1;
        Ok(a)
    }
    fn product(&mut self) -> Result<Formula, String> {
        let mut a = self.signed()?;
        while let Some(c @ (b'*' | b'/' | b'%')) = self.next() {
            self.at += 1;
            a = Formula::Two(c as char, Box::new(a), Box::new(self.signed()?));
        }
        Ok(a)
    }
    /// A minus is weaker than a power: -x^2 is -(x^2).
    fn signed(&mut self) -> Result<Formula, String> {
        let mut minus = false;
        while let Some(c @ (b'+' | b'-')) = self.next() {
            self.at += 1;
            minus ^= c == b'-';
        }
        let v = self.power()?;
        Ok(if minus { Formula::Neg(Box::new(v)) } else { v })
    }
    fn power(&mut self) -> Result<Formula, String> {
        let a = self.one()?;
        if self.takes(b'^') {
            self.deep += 1;
            if self.deep > DEEPEST {
                return Err("the formula nests too deep".into());
            }
            let b = self.signed()?;
            self.deep -= 1;
            return Ok(Formula::Two('^', Box::new(a), Box::new(b)));
        }
        Ok(a)
    }
    fn one(&mut self) -> Result<Formula, String> {
        let Some(c) = self.next() else { return Err("the formula ends too soon".into()) };
        if self.takes(b'(') {
            let v = self.sum()?;
            return if self.takes(b')') { Ok(v) } else { Err("a bracket isn't closed".into()) };
        }
        let from = self.at;
        if c.is_ascii_digit() || c == b'.' {
            while self.s.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
                self.at += 1;
            }
            let t = std::str::from_utf8(&self.s[from..self.at]).unwrap_or("");
            return t.parse().map(Formula::Num).map_err(|_| format!("'{t}' isn't a number"));
        }
        while self.s.get(self.at).is_some_and(u8::is_ascii_alphanumeric) {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.s[from..self.at]).unwrap_or("").to_ascii_lowercase();
        let squares = || {
            let two = |v| Formula::Two('^', Box::new(v), Box::new(Formula::Num(2.0)));
            Formula::Two('+', Box::new(two(Formula::X)), Box::new(two(Formula::Y)))
        };
        match word.as_str() {
            "" => {
                return Err(format!(
                    "the formula can't have '{}' there",
                    String::from_utf8_lossy(&self.s[from..]).chars().next().unwrap_or(' ')
                ));
            }
            "x" => return Ok(Formula::X),
            "y" => return Ok(Formula::Y),
            "r" => return Ok(Formula::Of("sqrt", vec![squares()])),
            "pi" => return Ok(Formula::Num(std::f64::consts::PI)),
            "e" => return Ok(Formula::Num(std::f64::consts::E)),
            _ => {}
        }
        let (name, takes) = FUNCTIONS
            .into_iter()
            .find(|f| f.0 == word)
            .ok_or_else(|| format!("no '{word}' in a formula: it has x, y, r, pi, e and {}", FUNCTIONS.map(|f| f.0).join(", ")))?;
        if !self.takes(b'(') {
            return Err(format!("{name} needs brackets: {name}(x)"));
        }
        let mut of = vec![self.sum()?];
        while self.takes(b',') {
            of.push(self.sum()?);
        }
        if !self.takes(b')') {
            return Err("a bracket isn't closed".into());
        }
        if of.len() != takes {
            return Err(format!("{name} takes {takes} values, not {}", of.len()));
        }
        Ok(Formula::Of(name, of))
    }
}

impl Formula {
    pub fn read(t: &str) -> Result<Formula, String> {
        // `z = …` as it is written in a book.
        let t = t.trim();
        let t = t.strip_prefix(['z', 'Z']).map(str::trim_start).and_then(|r| r.strip_prefix('=')).unwrap_or(t);
        if t.trim().is_empty() {
            return Err("write a formula of x and y, such as sin(x)*cos(y)".into());
        }
        if t.len() > LONGEST {
            return Err("the formula is too long".into());
        }
        let t = t
            .replace("**", "^")
            .replace('×', "*")
            .replace('÷', "/")
            .replace('−', "-")
            .replace('²', "^2")
            .replace('³', "^3")
            .replace('π', "pi");
        let mut r = Reader { s: t.as_bytes(), at: 0, deep: 0 };
        let v = r.sum()?;
        match r.next() {
            None => Ok(v),
            Some(_) => {
                let rest = String::from_utf8_lossy(&r.s[r.at..]).into_owned();
                Err(format!("the formula stops making sense at '{rest}' (write 2*x for 2x)"))
            }
        }
    }

    pub fn at(&self, x: f64, y: f64) -> f64 {
        match self {
            Formula::Num(n) => *n,
            Formula::X => x,
            Formula::Y => y,
            Formula::Neg(a) => -a.at(x, y),
            Formula::Two(op, a, b) => {
                let (a, b) = (a.at(x, y), b.at(x, y));
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => a / b,
                    '%' => a.rem_euclid(b),
                    _ => a.powf(b),
                }
            }
            Formula::Of(name, of) => {
                let a = of.first().map_or(f64::NAN, |f| f.at(x, y));
                let b = of.get(1).map_or(f64::NAN, |f| f.at(x, y));
                match *name {
                    "sin" => a.sin(),
                    "cos" => a.cos(),
                    "tan" => a.tan(),
                    "asin" => a.asin(),
                    "acos" => a.acos(),
                    "atan" => a.atan(),
                    "atan2" => a.atan2(b),
                    "sinh" => a.sinh(),
                    "cosh" => a.cosh(),
                    "tanh" => a.tanh(),
                    "exp" => a.exp(),
                    "ln" => a.ln(),
                    "log" => a.log10(),
                    "sqrt" => a.sqrt(),
                    "abs" => a.abs(),
                    "floor" => a.floor(),
                    "sign" if a == 0.0 => 0.0,
                    "sign" => a.signum(),
                    "min" => a.min(b),
                    _ => a.max(b),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_read_as_a_book_writes_them() {
        for (t, want) in [
            ("x^2 - y^2", -5.0),
            ("-x^2", -4.0),
            ("2^-1*x", 1.0),
            ("2^3^2", 512.0),
            ("10 - 3 - 2", 5.0),
            ("z = max(x, y) * 2", 6.0),
            ("sqrt(x² + y²) - r", 0.0),
            ("sin(pi/2) + ln(e)", 2.0),
            ("7 % 4", 3.0),
        ] {
            let v = Formula::read(t).unwrap().at(2.0, 3.0);
            assert!((v - want).abs() < 1e-12, "{t}: {v}");
        }
        for t in ["", "2x", "sin x", "(x", "foo(x)", "min(x)", "x +", "x $ y", &"(".repeat(300), &"2^".repeat(200)] {
            assert!(Formula::read(t).is_err(), "{t}");
        }
        for (n, t, _) in READY {
            let f = Formula::read(t).unwrap_or_else(|e| panic!("{n}: {e}"));
            assert!(f.at(0.5, 0.7).is_finite(), "{n}");
        }
    }
}
