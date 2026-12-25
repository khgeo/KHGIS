//! Khmer is written without spaces between its words. Where a line of it may end is found with a
//! dictionary: the words of ICU's (`third-party/ICU-khmer-dictionary-LICENSE.txt`) and a few of
//! mapping's, in `data/khmer_words.z` (zlib; a word a line, each letter a byte, from U+1780).

use std::sync::{Arc, Mutex, OnceLock};

/// The words, one after another, and where each begins, in order.
struct Words {
    bytes: Vec<u8>,
    starts: Vec<u32>,
}

const FIRST: u32 = 0x1780;
const SHIFT: u8 = 0x20;
/// The longest word looked for, in letters.
const LONGEST: usize = 32;

/// Whether `c` is of the Khmer script.
pub fn is_khmer(c: char) -> bool {
    matches!(c, '\u{1780}'..='\u{17FF}' | '\u{19E0}'..='\u{19FF}')
}

/// A letter, vowel or sign of a word (not a digit or a mark such as `។`).
fn in_word(c: char) -> bool {
    matches!(c, '\u{1780}'..='\u{17D3}' | '\u{17DD}')
}

/// A vowel, sign or joiner written with the letter before it.
fn hangs(c: char) -> bool {
    matches!(c, '\u{17B4}'..='\u{17D3}' | '\u{17DD}')
}

fn byte(c: char) -> u8 {
    u8::try_from(u32::from(c).wrapping_sub(FIRST)).map_or(0, |b| b.saturating_add(SHIFT))
}

fn words() -> &'static Words {
    static WORDS: OnceLock<Words> = OnceLock::new();
    WORDS.get_or_init(|| {
        let bytes = miniz_oxide::inflate::decompress_to_vec_zlib(include_bytes!("../data/khmer_words.z")).unwrap_or_default();
        let mut starts = vec![0];
        starts.extend(bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i as u32 + 1));
        Words { bytes, starts }
    })
}

impl Words {
    fn word(&self, i: usize) -> &[u8] {
        let a = self.starts.get(i).map_or(self.bytes.len(), |s| *s as usize);
        let b = self.starts.get(i + 1).map_or(self.bytes.len(), |s| *s as usize - 1);
        self.bytes.get(a..b.max(a)).unwrap_or_default()
    }

    /// The lengths of the words `text` begins with.
    fn begin(&self, text: &[u8], mut found: impl FnMut(usize)) {
        let (mut lo, mut hi) = (0, self.starts.len());
        for n in 1..=text.len().min(LONGEST) {
            let head = text.get(..n).unwrap_or_default();
            // The words that begin with `head`: those before `lo` come before it.
            let first = |after: bool| {
                let (mut a, mut b) = (lo, hi);
                while a < b {
                    let mid = a.midpoint(b);
                    let w = self.word(mid);
                    let w = w.get(..n).unwrap_or(w);
                    if w < head || (after && w == head) { a = mid + 1 } else { b = mid }
                }
                a
            };
            (lo, hi) = (first(false), first(true));
            if lo >= hi {
                return;
            }
            if self.word(lo).len() == n {
                found(n);
            }
        }
    }
}

/// The places (letters from the start) between the words of `run`, all letters of words: as few
/// words as it can be made of, what is in no word kept as it is.
fn parted(run: &[char]) -> Vec<usize> {
    let bytes: Vec<u8> = run.iter().map(|c| byte(*c)).collect();
    let n = run.len();
    let may =
        |i: usize| i == n || (!run.get(i).copied().is_some_and(hangs) && i.checked_sub(1).and_then(|k| run.get(k)) != Some(&'\u{17D2}'));
    // The least cost to reach each place, and from where. A letter outside any word costs more
    // than a word does.
    let mut best: Vec<(u32, usize, bool)> = vec![(u32::MAX, 0, false); n + 1];
    if let Some(b) = best.first_mut() {
        b.0 = 0;
    }
    for i in 0..n {
        let Some(&(cost, ..)) = best.get(i).filter(|b| b.0 < u32::MAX) else { continue };
        let mut to = |k: usize, c: u32, known: bool| {
            if let Some(b) = best.get_mut(k)
                && cost + c < b.0
            {
                *b = (cost + c, i, known);
            }
        };
        words().begin(bytes.get(i..).unwrap_or_default(), |len| {
            if may(i + len) {
                // A letter alone is seldom a word.
                to(i + len, if len == 1 { 25 } else { 10 }, true);
            }
        });
        let next = (i + 1..=n).find(|k| may(*k)).unwrap_or(n);
        to(next, 30, false);
    }
    let mut out = Vec::new();
    let (mut at, mut after) = (n, true);
    while at > 0 {
        let Some(&(_, from, known)) = best.get(at) else { break };
        // Unknown letters side by side are one word.
        if at < n && (known || after) {
            out.push(at);
        }
        (at, after) = (from, known);
    }
    out.reverse();
    out
}

/// Where in `text` a line may end between two Khmer words with no space between them (or by a
/// Khmer word and one of another script): bytes from its start, in order. Private marks of the
/// text's looks are passed over.
pub fn breaks(text: &str) -> Arc<Vec<usize>> {
    static KNOWN: OnceLock<Mutex<std::collections::HashMap<String, Arc<Vec<usize>>>>> = OnceLock::new();
    if !text.chars().any(is_khmer) {
        return Arc::default();
    }
    let known = KNOWN.get_or_init(Mutex::default);
    if let Ok(k) = known.lock()
        && let Some(b) = k.get(text)
    {
        return b.clone();
    }
    let b = Arc::new(find(text));
    if let Ok(mut k) = known.lock() {
        if k.len() > 2000 {
            k.clear();
        }
        k.insert(text.to_string(), b.clone());
    }
    b
}

fn find(text: &str) -> Vec<usize> {
    let all: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| !matches!(c, '\u{E000}'..='\u{F8FF}')).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&(at, c)) = all.get(i) {
        let before = i.checked_sub(1).and_then(|k| all.get(k)).map(|p| p.1);
        // Between scripts, where neither side is a mark that keeps to the other.
        if let Some(b) = before
            && is_khmer(b) != is_khmer(c)
            && (is_khmer(b) || b.is_alphanumeric() || matches!(b, ')' | ']' | '}' | '%' | '»' | '”' | ',' | ';' | ':'))
            && (in_word(c) || c.is_alphanumeric() || matches!(c, '(' | '[' | '{' | '«' | '“'))
            && !hangs(c)
        {
            out.push(at);
        }
        // After a Khmer mark: `។`, `ៗ` and the like.
        if let Some(b) = before
            && matches!(b, '\u{17D4}'..='\u{17DA}')
            && in_word(c)
            && !hangs(c)
        {
            out.push(at);
        }
        if !in_word(c) {
            i += 1;
            continue;
        }
        let run: Vec<char> = all.get(i..).unwrap_or_default().iter().map(|p| p.1).take_while(|c| in_word(*c)).collect();
        out.extend(parted(&run).into_iter().filter_map(|k| all.get(i + k).map(|p| p.0)));
        i += run.len();
    }
    out
}

/// `text` with a zero-width space at each of its [`breaks`].
pub fn spaced(text: &str) -> std::borrow::Cow<'_, str> {
    let b = breaks(text);
    if b.is_empty() {
        return text.into();
    }
    let mut out = String::with_capacity(text.len() + b.len() * 3);
    let mut from = 0;
    for at in b.iter() {
        out.push_str(text.get(from..*at).unwrap_or_default());
        out.push('\u{200B}');
        from = *at;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn khmer_words_are_parted() {
        let shown = |t: &str| spaced(t).replace('\u{200B}', "|");
        assert_eq!(shown("សន្ទស្សន៍សុខភាពរុក្ខជាតិ។"), "សន្ទស្សន៍|សុខភាព|រុក្ខជាតិ។");
        assert_eq!(shown("ទិន្នន័យពីផ្កាយរណប"), "ទិន្នន័យ|ពី|ផ្កាយរណប");
        assert_eq!(shown("ពីឆ្នាំ2021ដល់2025 (VHI)"), "ពីឆ្នាំ|2021|ដល់|2025 (VHI)");
        assert_eq!(shown("Rice fields"), "Rice fields");
        // Never within a cluster, whatever the letters.
        let odd = "ក្ខ្គ្ឃ្ងាំះឆ្ឈ្ញ្ដឋ";
        for b in breaks(odd).iter() {
            let c = odd[*b..].chars().next().unwrap();
            assert!(!hangs(c) && !odd[..*b].ends_with('\u{17D2}'));
        }
    }
}
