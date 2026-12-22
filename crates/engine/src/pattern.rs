//! Whether a text matches a pattern, for a survey form's `regex(., '^0[0-9]{8,9}$')`: characters,
//! `.`, classes (`[a-z]`, `\d`, `\w`, `\s`), groups, `|`, `^`, `$` and repeats (`*`, `+`, `?`,
//! `{m,n}`). The pattern is a form's, so the work is bounded.

/// The most steps one match takes before it is given up.
const STEPS: usize = 200_000;

#[derive(Debug)]
enum Part {
    /// One character in (or, `not`, outside) these ranges.
    Set {
        not: bool,
        of: Vec<(char, char)>,
    },
    Start,
    End,
    Group(Vec<Vec<Repeat>>),
}

#[derive(Debug)]
struct Repeat {
    part: Part,
    least: usize,
    most: usize,
}

struct Reader<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    deep: usize,
}

const DIGIT: &[(char, char)] = &[('0', '9')];
const WORD: &[(char, char)] = &[('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')];
const SPACE: &[(char, char)] = &[(' ', ' '), ('\t', '\r'), ('\u{a0}', '\u{a0}')];

impl Reader<'_> {
    fn eat(&mut self, c: char) -> bool {
        self.rest.next_if_eq(&c).is_some()
    }

    fn choices(&mut self) -> Result<Vec<Vec<Repeat>>, String> {
        self.deep += 1;
        if self.deep > 50 {
            return Err("the pattern is nested too deeply".into());
        }
        let mut all = vec![Vec::new()];
        while let Some(c) = self.rest.peek().copied() {
            if c == ')' {
                break;
            }
            self.rest.next();
            if c == '|' {
                all.push(Vec::new());
                continue;
            }
            let part = self.part(c)?;
            let (least, most) = self.times()?;
            if let Some(last) = all.last_mut() {
                last.push(Repeat { part, least, most });
            }
        }
        self.deep -= 1;
        Ok(all)
    }

    fn part(&mut self, c: char) -> Result<Part, String> {
        Ok(match c {
            '^' => Part::Start,
            '$' => Part::End,
            '.' => Part::Set { not: true, of: vec![('\n', '\n')] },
            '(' => {
                if self.eat('?') && !self.eat(':') {
                    return Err("(? isn't known here".into());
                }
                let of = self.choices()?;
                if !self.eat(')') {
                    return Err("a ( isn't closed".into());
                }
                Part::Group(of)
            }
            '[' => {
                let not = self.eat('^');
                let mut of = Vec::new();
                loop {
                    let c = self.rest.next().ok_or("a [ isn't closed")?;
                    if c == ']' && !of.is_empty() {
                        break;
                    }
                    let from = if c == '\\' {
                        match self.escape()? {
                            Part::Set { not: false, of: set } if set.len() == 1 && set.iter().all(|(a, b)| a == b) => {
                                set.first().map_or('\\', |s| s.0)
                            }
                            Part::Set { not: false, of: set } => {
                                of.extend(set);
                                continue;
                            }
                            _ => return Err("a class in [ ] isn't known here".into()),
                        }
                    } else {
                        c
                    };
                    if self.rest.peek() == Some(&'-') {
                        self.rest.next();
                        match self.rest.peek().copied() {
                            Some(']') | None => of.extend([(from, from), ('-', '-')]),
                            Some(to) => {
                                self.rest.next();
                                of.push((from, to));
                            }
                        }
                    } else {
                        of.push((from, from));
                    }
                }
                Part::Set { not, of }
            }
            '\\' => self.escape()?,
            '*' | '+' | '?' => return Err(format!("'{c}' repeats nothing")),
            c => Part::Set { not: false, of: vec![(c, c)] },
        })
    }

    fn escape(&mut self) -> Result<Part, String> {
        let c = self.rest.next().ok_or("the pattern ends in \\")?;
        let set = |not, of: &[(char, char)]| Part::Set { not, of: of.to_vec() };
        Ok(match c {
            'd' => set(false, DIGIT),
            'D' => set(true, DIGIT),
            'w' => set(false, WORD),
            'W' => set(true, WORD),
            's' => set(false, SPACE),
            'S' => set(true, SPACE),
            'n' => set(false, &[('\n', '\n')]),
            't' => set(false, &[('\t', '\t')]),
            c if c.is_ascii_alphanumeric() => return Err(format!("\\{c} isn't known here")),
            c => set(false, &[(c, c)]),
        })
    }

    fn times(&mut self) -> Result<(usize, usize), String> {
        let n = if self.eat('*') {
            (0, usize::MAX)
        } else if self.eat('+') {
            (1, usize::MAX)
        } else if self.eat('?') {
            (0, 1)
        } else if self.eat('{') {
            let mut t = String::new();
            loop {
                match self.rest.next().ok_or("a { isn't closed")? {
                    '}' => break,
                    c => t.push(c),
                }
            }
            let n = |t: &str| t.trim().parse::<usize>().map_err(|_| format!("{{{t}}} isn't a number of times"));
            match t.split_once(',') {
                None => (n(&t)?, n(&t)?),
                Some((a, "")) => (n(a)?, usize::MAX),
                Some((a, b)) => (n(a)?, n(b)?),
            }
        } else {
            return Ok((1, 1));
        };
        // Lazy or not, it matches the same texts.
        self.eat('?');
        Ok(n)
    }
}

struct Match<'a> {
    text: &'a [char],
    steps: usize,
}

impl Match<'_> {
    /// Whether `seq` from its `i`th part, then `then`, matches from `at`.
    fn seq(&mut self, seq: &[Repeat], at: usize, then: &mut dyn FnMut(&mut Self, usize) -> bool) -> bool {
        match seq.split_first() {
            None => then(self, at),
            Some((r, rest)) => self.repeat(r, 0, at, &mut |m, at| m.seq(rest, at, then)),
        }
    }

    fn repeat(&mut self, r: &Repeat, done: usize, at: usize, then: &mut dyn FnMut(&mut Self, usize) -> bool) -> bool {
        self.steps += 1;
        if self.steps > STEPS {
            return false;
        }
        if matches!(r.part, Part::Set { .. }) {
            // One character each: counted, not nested, so a long text is no depth.
            let mut n = 0;
            while n < r.most && self.text.get(at + n).is_some_and(|c| r.part.holds(*c)) {
                n += 1;
            }
            self.steps += n;
            return (r.least..=n).rev().any(|n| then(self, at + n));
        }
        if done < r.most
            && self.once(&r.part, at, &mut |m, to| {
                // A part that matched nothing is not tried again.
                (to > at || done < r.least) && m.repeat(r, done + 1, to, then)
            })
        {
            return true;
        }
        done >= r.least && then(self, at)
    }

    fn once(&mut self, p: &Part, at: usize, then: &mut dyn FnMut(&mut Self, usize) -> bool) -> bool {
        match p {
            Part::Start => at == 0 && then(self, at),
            Part::End => at == self.text.len() && then(self, at),
            Part::Group(all) => all.iter().any(|seq| self.seq(seq, at, then)),
            Part::Set { .. } => self.text.get(at).is_some_and(|c| p.holds(*c)) && then(self, at + 1),
        }
    }
}

impl Part {
    fn holds(&self, c: char) -> bool {
        matches!(self, Part::Set { not, of } if of.iter().any(|(a, b)| (*a..=*b).contains(&c)) != *not)
    }
}

/// Whether `pattern` is found in `text`; an error for a pattern this doesn't read, or one that
/// takes too long.
pub fn matches(pattern: &str, text: &str) -> Result<bool, String> {
    let mut r = Reader { rest: pattern.chars().peekable(), deep: 0 };
    let all = r.choices()?;
    if r.rest.next().is_some() {
        return Err("a ) opens nothing".into());
    }
    let text: Vec<char> = text.chars().take(500).collect();
    let mut m = Match { text: &text, steps: 0 };
    let found = (0..=text.len()).any(|at| all.iter().any(|seq| m.seq(seq, at, &mut |_, _| true)));
    if !found && m.steps > STEPS { Err("the pattern takes too long".into()) } else { Ok(found) }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn patterns_of_forms() {
        for (p, yes, no) in [
            ("^0[1-9][0-9]{7,8}$", "012345678", "12345678"),
            (r"^\d{3}-\d+$", "012-3", "012-"),
            ("^(male|female)$", "female", "females"),
            ("^[^0-9]+$", "Sok", "Sok1"),
            ("a.c", "xabcx", "ac"),
            ("^(ab)*c?$", "abab", "aba"),
            ("^HH-[A-Za-z_-]{2,}$", "HH-a-b", "HH-a"),
            (r"^\w+@\w+\.com$", "a@b.com", "a@bxcom"),
            ("^[ក-ឳ]", "ខ្មែរ", "Khmer"),
            ("", "x", ""),
        ] {
            assert_eq!(matches(p, yes), Ok(true), "{p} {yes}");
            if !p.is_empty() {
                assert_eq!(matches(p, no), Ok(false), "{p} {no}");
            }
        }
        for bad in ["(a", "[a", "a)", "*", r"\p{L}", "(?=a)"] {
            assert!(matches(bad, "a").is_err(), "{bad}");
        }
        // One made to take for ever is given up.
        assert!(matches("^(a+)+$", &format!("{}b", "a".repeat(60))).is_err());
        assert_eq!(matches("^a*$", &"a".repeat(1999)), Ok(true));
    }
}
