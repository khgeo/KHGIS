//! Equations typed as in LaTeX (`NDVI = \frac{NIR - Red}{NIR + Red}`): read here into parts, drawn
//! by the renderer and written as Word's own equations. A word of two letters or more (`NIR`)
//! stands upright as one name, a single letter in italics.

/// A part of an equation.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// Parts one after another.
    Row(Vec<Node>),
    /// A letter in italics.
    Var(String),
    /// Upright: a number, a name of more letters, a function (`log`), quoted text.
    Text(String),
    /// A sign with room on both sides (`=`, `+`, `×`), or none before a number (`-1`).
    Sign(String),
    /// A sign without room (`(`, `,`, `!`).
    Mark(String),
    Space,
    Frac(Box<Node>, Box<Node>),
    /// A root, and its degree.
    Root(Box<Node>, Option<Box<Node>>),
    /// What stands lower and raised beside it.
    Script(Box<Node>, Option<Box<Node>>, Option<Box<Node>>),
    /// A large sign (`∑`, `∫`) with its limits.
    Big(String, Option<Box<Node>>, Option<Box<Node>>),
    /// Brackets as high as what they hold (empty: none on that side).
    Fence(String, Box<Node>, String),
    /// A bar, a hat, a tilde, a dot or an arrow over it.
    Over(char, Box<Node>),
}

/// The longest equation read, in characters, and how deep it nests.
const MAX: usize = 2_000;
const DEEP: usize = 24;

/// Ready ones: a name, how it is typed, and what its letters are.
pub const READY: [(&str, &str, &str); 22] = [
    ("NDVI", r"NDVI = \frac{NIR - Red}{NIR + Red}", "NIR and Red: reflectance in the near-infrared and red bands"),
    (
        "EVI",
        r"EVI = 2.5 \times \frac{NIR - Red}{NIR + 6 Red - 7.5 Blue + 1}",
        "NIR, Red and Blue: reflectance in the near-infrared, red and blue bands",
    ),
    ("SAVI", r"SAVI = \frac{(NIR - Red)(1 + L)}{NIR + Red + L}", "L: the soil adjustment factor, usually 0.5"),
    ("NDWI", r"NDWI = \frac{Green - NIR}{Green + NIR}", "Green and NIR: reflectance in the green and near-infrared bands"),
    ("MNDWI", r"MNDWI = \frac{Green - SWIR}{Green + SWIR}", "Green and SWIR: reflectance in the green and shortwave infrared bands"),
    ("NDBI", r"NDBI = \frac{SWIR - NIR}{SWIR + NIR}", "SWIR and NIR: reflectance in the shortwave and near-infrared bands"),
    ("NBR", r"NBR = \frac{NIR - SWIR}{NIR + SWIR}", "NIR and SWIR: reflectance in the near-infrared and shortwave infrared bands"),
    (
        "VCI",
        r"VCI = 100 \times \frac{NDVI - NDVI_{min}}{NDVI_{max} - NDVI_{min}}",
        "NDVI min and max: the lowest and highest NDVI of the same period in all years",
    ),
    (
        "Land surface temperature",
        r"T_s = \frac{T_B}{1 + \left( \frac{\lambda T_B}{\rho} \right) \ln \varepsilon}",
        "T_B: brightness temperature (K); λ: wavelength; ρ = 1.438 × 10⁻² m K; ε: emissivity",
    ),
    ("Backscatter in decibels", r"\sigma^0_{dB} = 10 \log_{10} \sigma^0", "σ⁰: the radar backscatter coefficient"),
    ("Overall accuracy", r"OA = \frac{1}{N} \sum_{i=1}^{k} n_{ii}", "N: samples; k: classes; n_ii: samples of class i mapped as i"),
    ("Kappa", r"\kappa = \frac{p_o - p_e}{1 - p_e}", "p_o: the agreement observed; p_e: the agreement expected by chance"),
    ("F1 score", r"F_1 = 2 \times \frac{P \times R}{P + R}", "P: precision (user's accuracy); R: recall (producer's accuracy)"),
    ("RMSE", r"RMSE = \sqrt{\frac{1}{n} \sum_{i=1}^{n} (y_i - \hat{y}_i)^2}", "y and ŷ: values observed and predicted; n: samples"),
    (
        "R²",
        r"R^2 = 1 - \frac{\sum_{i=1}^{n} (y_i - \hat{y}_i)^2}{\sum_{i=1}^{n} (y_i - \bar{y})^2}",
        "y, ŷ and ȳ: values observed, predicted and their mean",
    ),
    ("Mean", r"\bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i", "x: the values; n: how many"),
    ("Standard deviation", r"s = \sqrt{\frac{\sum_{i=1}^{n} (x_i - \bar{x})^2}{n - 1}}", "x: the values; x̄: their mean; n: how many"),
    (
        "Pearson's correlation",
        r"r = \frac{\sum (x_i - \bar{x})(y_i - \bar{y})}{\sqrt{\sum (x_i - \bar{x})^2 \sum (y_i - \bar{y})^2}}",
        "x and y: the paired values; x̄ and ȳ: their means",
    ),
    ("Linear regression", r"y = \beta_0 + \beta_1 x_1 + \beta_2 x_2 + \varepsilon", "β: the coefficients; ε: the error"),
    (
        "Moran's I",
        r"I = \frac{n}{\sum_{i} \sum_{j} w_{ij}} \frac{\sum_{i} \sum_{j} w_{ij} (x_i - \bar{x})(x_j - \bar{x})}{\sum_{i} (x_i - \bar{x})^2}",
        "w: the spatial weight between areas i and j; n: areas",
    ),
    (
        "Getis-Ord Gi*",
        r"G_i^* = \frac{\sum_{j} w_{ij} x_j - \bar{X} \sum_{j} w_{ij}}{S \sqrt{\frac{n \sum_{j} w_{ij}^2 - \left( \sum_{j} w_{ij} \right)^2}{n - 1}}}",
        "w: the spatial weight between areas i and j; X̄ and S: the mean and standard deviation of all areas",
    ),
    ("Sample size", r"n = \frac{N}{1 + N e^2}", "N: the population; e: the margin of error, as 0.05 (Yamane)"),
];

/// Reads an equation; errs saying what can't be read.
pub fn read(s: &str) -> Result<Node, String> {
    if s.chars().count() > MAX {
        return Err("the equation is too long".into());
    }
    let mut p = Reader { c: s.chars().collect(), i: 0, deep: 0 };
    let row = p.row(None)?;
    if p.i < p.c.len() {
        return Err("a } or \\right without its beginning".into());
    }
    Ok(row)
}

struct Reader {
    c: Vec<char>,
    i: usize,
    deep: usize,
}

const GREEK: [(&str, &str); 38] = [
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ϵ"),
    ("varepsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("pi", "π"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("upsilon", "υ"),
    ("phi", "ϕ"),
    ("varphi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Xi", "Ξ"),
    ("Pi", "Π"),
    ("Sigma", "Σ"),
    ("Phi", "Φ"),
    ("Psi", "Ψ"),
    ("Omega", "Ω"),
    ("partial", "∂"),
    ("nabla", "∇"),
    ("ell", "ℓ"),
];

const SIGNS: [(&str, &str); 24] = [
    ("times", "×"),
    ("cdot", "·"),
    ("div", "÷"),
    ("pm", "±"),
    ("mp", "∓"),
    ("le", "≤"),
    ("leq", "≤"),
    ("ge", "≥"),
    ("geq", "≥"),
    ("ne", "≠"),
    ("neq", "≠"),
    ("approx", "≈"),
    ("sim", "∼"),
    ("equiv", "≡"),
    ("propto", "∝"),
    ("in", "∈"),
    ("notin", "∉"),
    ("subset", "⊂"),
    ("cup", "∪"),
    ("cap", "∩"),
    ("to", "→"),
    ("rightarrow", "→"),
    ("Rightarrow", "⇒"),
    ("mid", "|"),
];

const MARKS: [(&str, &str); 10] = [
    ("infty", "∞"),
    ("ldots", "…"),
    ("cdots", "⋯"),
    ("dots", "…"),
    ("degree", "°"),
    ("circ", "°"),
    ("prime", "′"),
    ("forall", "∀"),
    ("exists", "∃"),
    ("emptyset", "∅"),
];

const NAMES: [&str; 17] =
    ["log", "ln", "exp", "sin", "cos", "tan", "arcsin", "arccos", "arctan", "min", "max", "arg", "lim", "det", "mod", "var", "cov"];

impl Reader {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn skip(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    /// A command's name, the backslash taken.
    fn command(&mut self) -> String {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        if self.i == start && self.peek().is_some() {
            self.i += 1;
        }
        self.c.get(start..self.i).unwrap_or_default().iter().collect()
    }

    /// Parts up to `}` (`end`), `\right`, or the end.
    fn row(&mut self, end: Option<char>) -> Result<Node, String> {
        self.deep += 1;
        if self.deep > DEEP {
            return Err("the equation is nested too deep".into());
        }
        let mut out: Vec<Node> = Vec::new();
        loop {
            self.skip();
            let Some(c) = self.peek() else {
                if end.is_some() {
                    return Err("a { without its }".into());
                }
                break;
            };
            if Some(c) == end {
                break;
            }
            if c == '}' {
                break;
            }
            if c == '^' || c == '_' {
                self.i += 1;
                let s = self.one()?;
                let base = out.pop().unwrap_or(Node::Row(Vec::new()));
                out.push(script(base, c == '^', s)?);
                continue;
            }
            if self.c.get(self.i..).unwrap_or_default().starts_with(&['\\', 'r', 'i', 'g', 'h', 't'])
                && !self.c.get(self.i + 6).is_some_and(|c| c.is_ascii_alphabetic())
            {
                break;
            }
            let n = self.part()?;
            out.push(n);
        }
        self.deep -= 1;
        Ok(if out.len() == 1 { out.remove(0) } else { Node::Row(out) })
    }

    /// What a command takes, or what is raised: in braces, or the next part alone.
    fn one(&mut self) -> Result<Node, String> {
        self.skip();
        match self.peek() {
            None => Err("something is missing at the end".into()),
            Some('{') => {
                self.i += 1;
                let r = self.row(Some('}'))?;
                self.i += 1;
                Ok(r)
            }
            Some(c) if c.is_alphanumeric() => {
                // A letter or digit alone, as LaTeX takes it.
                self.i += 1;
                Ok(if c.is_ascii_digit() { Node::Text(c.to_string()) } else { Node::Var(c.to_string()) })
            }
            Some('*') => {
                self.i += 1;
                Ok(Node::Mark("*".into()))
            }
            Some(_) => self.part(),
        }
    }

    fn part(&mut self) -> Result<Node, String> {
        self.deep += 1;
        if self.deep > DEEP {
            return Err("the equation is nested too deep".into());
        }
        let n = self.part_in();
        self.deep -= 1;
        n
    }

    fn part_in(&mut self) -> Result<Node, String> {
        let Some(c) = self.peek() else { return Err("something is missing at the end".into()) };
        if c == '{' {
            return self.one();
        }
        if c == '\\' {
            self.i += 1;
            let name = self.command();
            return self.named(&name);
        }
        if c.is_ascii_digit() || (c == '.' && self.c.get(self.i + 1).is_some_and(char::is_ascii_digit)) {
            let start = self.i;
            while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.')
                || (self.peek() == Some(',') && self.c.get(self.i + 1..self.i + 4).is_some_and(|d| d.iter().all(char::is_ascii_digit)))
            {
                self.i += 1;
            }
            return Ok(Node::Text(self.c.get(start..self.i).unwrap_or_default().iter().collect()));
        }
        if c.is_alphabetic() || ('\u{1780}'..='\u{17FF}').contains(&c) {
            let start = self.i;
            while self.peek().is_some_and(|c| c.is_alphanumeric() || ('\u{1780}'..='\u{17FF}').contains(&c)) {
                self.i += 1;
            }
            let word: String = self.c.get(start..self.i).unwrap_or_default().iter().collect();
            // `ij` are two indices, not a name.
            if word.len() == 2 && word.chars().all(|c| "ijklmn".contains(c)) && word != "ln" {
                return Ok(Node::Row(word.chars().map(|c| Node::Var(c.to_string())).collect()));
            }
            return Ok(if word.chars().count() == 1 { Node::Var(word) } else { Node::Text(word) });
        }
        self.i += 1;
        Ok(match c {
            '-' => Node::Sign("−".into()),
            '*' => Node::Sign("×".into()),
            '+' | '=' | '<' | '>' | '±' | '×' | '÷' | '≤' | '≥' | '≠' | '≈' | '∼' | '∈' | '→' | '−' | '·' => {
                Node::Sign(c.to_string())
            }
            '∑' | '∏' | '∫' => self.big(&c.to_string())?,
            '&' => Node::Row(Vec::new()),
            _ => Node::Mark(c.to_string()),
        })
    }

    fn named(&mut self, name: &str) -> Result<Node, String> {
        if let Some(g) = GREEK.iter().find(|g| g.0 == name) {
            return Ok(Node::Var(g.1.into()));
        }
        if let Some(g) = SIGNS.iter().find(|g| g.0 == name) {
            return Ok(Node::Sign(g.1.into()));
        }
        if let Some(g) = MARKS.iter().find(|g| g.0 == name) {
            return Ok(Node::Mark(g.1.into()));
        }
        if NAMES.contains(&name) {
            return Ok(Node::Text(name.into()));
        }
        match name {
            "frac" | "dfrac" | "tfrac" => {
                let a = self.one()?;
                let b = self.one()?;
                Ok(Node::Frac(Box::new(a), Box::new(b)))
            }
            "sqrt" => {
                self.skip();
                let degree = if self.peek() == Some('[') {
                    self.i += 1;
                    let start = self.i;
                    while self.peek().is_some_and(|c| c != ']') {
                        self.i += 1;
                    }
                    let d: String = self.c.get(start..self.i).unwrap_or_default().iter().collect();
                    self.i += 1;
                    Some(Box::new(Node::Text(d)))
                } else {
                    None
                };
                Ok(Node::Root(Box::new(self.one()?), degree))
            }
            "sum" => self.big("∑"),
            "prod" => self.big("∏"),
            "int" => self.big("∫"),
            "bar" | "overline" => Ok(Node::Over('\u{304}', Box::new(self.one()?))),
            "hat" | "widehat" => Ok(Node::Over('\u{302}', Box::new(self.one()?))),
            "tilde" | "widetilde" => Ok(Node::Over('\u{303}', Box::new(self.one()?))),
            "dot" => Ok(Node::Over('\u{307}', Box::new(self.one()?))),
            "vec" => Ok(Node::Over('\u{20D7}', Box::new(self.one()?))),
            "text" | "mathrm" | "textrm" | "operatorname" | "mathbf" | "mathit" => {
                self.skip();
                if self.peek() != Some('{') {
                    return Err(format!("\\{name} takes words in braces"));
                }
                let start = self.i + 1;
                while self.peek().is_some_and(|c| c != '}') {
                    self.i += 1;
                }
                let t: String = self.c.get(start..self.i).unwrap_or_default().iter().collect();
                self.i += 1;
                Ok(Node::Text(t))
            }
            "left" => {
                let open = self.fence();
                let inner = self.row(None)?;
                let rest: String = self.c.get(self.i..self.i + 6).unwrap_or_default().iter().collect();
                if rest != "\\right" {
                    return Err("\\left without its \\right".into());
                }
                self.i += 6;
                let close = self.fence();
                Ok(Node::Fence(open, Box::new(inner), close))
            }
            "," | ";" | ":" | " " | "quad" | "qquad" => Ok(Node::Space),
            "!" | "displaystyle" | "limits" | "nolimits" => Ok(Node::Row(Vec::new())),
            "{" | "}" | "%" | "&" | "#" | "_" | "$" => Ok(Node::Mark(name.into())),
            "|" => Ok(Node::Mark("‖".into())),
            "" => Err("a \\ without a name".into()),
            _ => Err(format!("\\{name} isn't known")),
        }
    }

    /// The bracket after `\left` or `\right`.
    fn fence(&mut self) -> String {
        self.skip();
        let Some(c) = self.peek() else { return String::new() };
        self.i += 1;
        match c {
            '.' => String::new(),
            '\\' => match self.command().as_str() {
                "{" => "{".into(),
                "}" => "}".into(),
                "|" => "‖".into(),
                _ => String::new(),
            },
            c => c.to_string(),
        }
    }

    fn big(&mut self, sign: &str) -> Result<Node, String> {
        let (mut low, mut high) = (None, None);
        loop {
            self.skip();
            match self.peek() {
                Some('_') if low.is_none() => {
                    self.i += 1;
                    low = Some(Box::new(self.one()?));
                }
                Some('^') if high.is_none() => {
                    self.i += 1;
                    high = Some(Box::new(self.one()?));
                }
                _ => return Ok(Node::Big(sign.into(), low, high)),
            }
        }
    }
}

fn script(base: Node, up: bool, s: Node) -> Result<Node, String> {
    let s = Some(Box::new(s));
    Ok(match (base, up) {
        (Node::Script(b, low, None), true) => Node::Script(b, low, s),
        (Node::Script(b, None, high), false) => Node::Script(b, s, high),
        (Node::Script(..), _) => return Err("two raised or two lowered in one place: put braces round one".into()),
        (b, true) => Node::Script(Box::new(b), None, s),
        (b, false) => Node::Script(Box::new(b), s, None),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equations_are_read_and_faults_said() {
        for (name, e, about) in READY {
            read(e).unwrap_or_else(|x| panic!("{name}: {x}"));
            assert!(!about.is_empty());
        }
        let Node::Row(r) = read(r"NDVI = \frac{NIR - Red}{NIR + Red}").unwrap() else { panic!() };
        assert_eq!((&r[0], &r[1]), (&Node::Text("NDVI".into()), &Node::Sign("=".into())));
        assert!(matches!(&r[2], Node::Frac(..)));
        assert_eq!(
            read("x_i^2").unwrap(),
            Node::Script(Box::new(Node::Var("x".into())), Some(Box::new(Node::Var("i".into()))), Some(Box::new(Node::Text("2".into()))))
        );
        for bad in [r"\frac{a}", "{a", "a}", r"\nothing", r"\left( a", "x^", r"x^2^3", r"\text a", "\\"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert!(read(&"{".repeat(500)).is_err() && read(&"x".repeat(5000)).is_err());
        assert!(read("").is_ok());
    }
}
