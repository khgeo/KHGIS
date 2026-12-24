//! Marks in a text: italic, bold, raised and lowered, each switched on and off by a character of
//! its own (from the private use area), so a text stays one string however it is wrapped, cut or
//! written out. Written by hand they are `*italic*`, `**bold**`, `km^2^` and `CO~2~`.

pub const ITALIC: char = '\u{E0F0}';
pub const BOLD: char = '\u{E0F1}';
pub const SUP: char = '\u{E0F2}';
pub const SUB: char = '\u{E0F3}';
/// The first and the last line of a paragraph, once it is wrapped.
pub const FIRST: char = '\u{E0F4}';
pub const LAST: char = '\u{E0F5}';
/// A field (a cross reference): this, the bookmark it is of, [`FIELD_TEXT`], what it says now,
/// [`FIELD_END`].
pub const FIELD: char = '\u{E0F6}';
pub const FIELD_TEXT: char = '\u{E0F7}';
pub const FIELD_END: char = '\u{E0F8}';

/// How a piece of a marked text is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub italic: bool,
    pub bold: bool,
    pub sup: bool,
    pub sub: bool,
}

impl Look {
    /// Switches what `c` marks; whether it is a mark at all.
    pub fn switch(&mut self, c: char) -> bool {
        match c {
            ITALIC => self.italic = !self.italic,
            BOLD => self.bold = !self.bold,
            SUP => self.sup = !self.sup,
            SUB => self.sub = !self.sub,
            FIRST | LAST | FIELD | FIELD_TEXT | FIELD_END => {}
            _ => return false,
        }
        true
    }

    /// The marks that turn a plain text into this look (and back).
    pub fn marks(self) -> String {
        [(self.italic, ITALIC), (self.bold, BOLD), (self.sup, SUP), (self.sub, SUB)].iter().filter(|m| m.0).map(|m| m.1).collect()
    }
}

/// A marked text's pieces, each of one look; a field's bookmark left out.
pub fn spans(s: &str) -> Vec<(String, Look)> {
    let mut out: Vec<(String, Look)> = Vec::new();
    let mut look = Look::default();
    let mut hidden = false;
    for c in s.chars() {
        if c == FIELD {
            hidden = true;
        } else if c == FIELD_TEXT {
            hidden = false;
        } else if !look.switch(c) && !hidden {
            match out.last_mut() {
                Some(l) if l.1 == look => l.0.push(c),
                _ => out.push((c.to_string(), look)),
            }
        }
    }
    out
}

/// The text without its marks.
pub fn plain(s: &str) -> String {
    spans(s).into_iter().map(|p| p.0).collect()
}

/// What is typed (`*italic*`, `**bold**`, `km^2^`, `CO~2~`) as marks. A sign on its own, or one
/// that isn't closed in its paragraph, stays as it is.
pub fn read(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let word = |k: Option<&char>| k.is_some_and(|c| c.is_alphanumeric());
    let space = |k: Option<&char>| k.is_none_or(|c| c.is_whitespace());
    while let Some(&ch) = c.get(i) {
        let wide = if ch == '*' && c.get(i + 1) == Some(&'*') { 2 } else { 1 };
        let mark = match (ch, wide) {
            ('*', 2) => BOLD,
            ('*', _) => ITALIC,
            ('^', _) => SUP,
            ('~', _) => SUB,
            _ => {
                out.push(ch);
                i += 1;
                continue;
            }
        };
        let star = ch == '*';
        let before = i.checked_sub(1).and_then(|k| c.get(k));
        let opens = !space(c.get(i + wide)) && !(star && word(before));
        // Its closing sign: not after a space, and before something that isn't a word (a raised
        // or lowered text is short, and without spaces).
        let close = if opens {
            let mut k = i + wide + 1;
            loop {
                match c.get(k) {
                    None | Some('\n') => break None,
                    Some(x) if !star && (x.is_whitespace() || k > i + 24) => break None,
                    Some(x) if *x == ch => {
                        let run = c.get(k..).unwrap_or_default().iter().take_while(|y| **y == ch).count();
                        let fits = run == wide || (star && run == 3);
                        if fits && !space(c.get(k - 1)) && !(star && word(c.get(k + run))) {
                            break Some(k + run - wide);
                        }
                        k += run;
                    }
                    _ => k += 1,
                }
            }
        } else {
            None
        };
        match close {
            Some(k) => {
                let inner: String = c.get(i + wide..k).unwrap_or_default().iter().collect();
                out.push(mark);
                out.push_str(&if star { read(&inner) } else { inner });
                out.push(mark);
                i = k + wide;
            }
            None => {
                out.extend(std::iter::repeat_n(ch, wide));
                i += wide;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_marks_are_read_and_signs_on_their_own_stay() {
        assert_eq!(read("*Oryza sativa* grows"), format!("{ITALIC}Oryza sativa{ITALIC} grows"));
        assert_eq!(read("**n** = 5 km^2^, CO~2~"), format!("{BOLD}n{BOLD} = 5 km{SUP}2{SUP}, CO{SUB}2{SUB}"));
        for same in ["3 * 4 * 5", "a*b*c", "~20 ha and ~30 ha", "x ^ 2", "2*3", "*open", "**", "^", "a^", "ស្រូវ * ខែ"] {
            assert_eq!(read(same), same);
        }
        assert_eq!(plain(&read("a **b *c* d** e")), "a b c d e");
        let s = spans(&read("**b *c***"));
        assert!(s.iter().any(|p| p.0 == "c" && p.1.bold && p.1.italic), "{s:?}");
        let f = format!("see {FIELD}fig1{FIELD_TEXT}Figure 1{FIELD_END}.");
        assert_eq!(plain(&f), "see Figure 1.");
    }
}
