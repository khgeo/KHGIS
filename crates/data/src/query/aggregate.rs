//! Figures of the whole layer in an expression: `sum(pop)`, `mean(pop, province)`, `rank(pop)`.
//! Worked out once, when the first feature asks, and kept with the expression.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::{Eval, Expr, Fault, Func, real};
use crate::Value;

/// What an aggregate found, each group's (the whole layer is the one group ""). A copy of the
/// expression finds its own, as it may be asked of another layer.
#[derive(Debug, Default)]
pub struct Found(Arc<OnceLock<Figures>>);

impl Clone for Found {
    fn clone(&self) -> Self {
        Found::default()
    }
}

/// What was found is no part of what an expression says.
impl PartialEq for Found {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug)]
enum Figures {
    One(HashMap<String, Value>),
    /// Each group's numbers, the largest first.
    Order(HashMap<String, Vec<f64>>),
}

impl<'a> Eval<'a> {
    /// `of` of `e` over the layer, or over the features that share this one's `group`.
    pub(super) fn aggregate(&self, of: Func, e: &Expr, group: Option<&Expr>, rows: usize, found: &Found) -> Value {
        // A part of the layer at a time (a large file streamed): not the layer's figure.
        if self.row_offset > 0 || self.ds.windowed || self.ds.features.len() != rows {
            return self.fail(Fault::PartOfLayer);
        }
        let of_group = |ev: &Eval<'_>| group.map(|g| ev.value_apart(g).to_string()).unwrap_or_default();
        let figures = found.0.get_or_init(|| {
            let mut groups: HashMap<String, Vec<Value>> = HashMap::new();
            for row in 0..self.ds.features.len() {
                let ev = Eval::new(self.ds, row, self.env);
                let v = ev.value_apart(e);
                let into = groups.entry(of_group(&ev)).or_default();
                if !v.asks_null() {
                    into.push(v);
                }
            }
            match of {
                Func::Rank => Figures::Order(groups.into_iter().map(|(k, v)| (k, falling(&v))).collect()),
                _ => Figures::One(groups.into_iter().map(|(k, v)| (k, figure(of, v))).collect()),
            }
        });
        let key = of_group(self);
        match figures {
            Figures::One(by) => by.get(&key).cloned().unwrap_or(Value::Null),
            Figures::Order(by) => {
                let Some(x) = self.value_apart(e).as_f64() else { return Value::Null };
                let above = by.get(&key).map_or(0, |v| v.partition_point(|y| *y > x));
                i64::try_from(above + 1).map(Value::Int).unwrap_or(Value::Null)
            }
        }
    }

    /// `e`'s value on this row, its errors not the row's.
    fn value_apart(&self, e: &Expr) -> Value {
        let ev = Eval::new(self.ds, self.row, self.env);
        ev.value(e).into_owned()
    }
}

fn falling(v: &[Value]) -> Vec<f64> {
    let mut n: Vec<f64> = v.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect();
    n.sort_by(|a, b| b.total_cmp(a));
    n
}

/// The figure `of` of a group's values (no nulls among them).
fn figure(of: Func, v: Vec<Value>) -> Value {
    let whole = |n: usize| i64::try_from(n).map(Value::Int).unwrap_or(Value::Null);
    match of {
        Func::Count => return whole(v.len()),
        Func::CountDistinct => return whole(v.iter().map(ToString::to_string).collect::<std::collections::HashSet<_>>().len()),
        Func::Majority => {
            let mut n: HashMap<String, (usize, usize)> = HashMap::new();
            for (i, x) in v.iter().enumerate() {
                n.entry(x.to_string()).or_insert((0, i)).0 += 1;
            }
            // Of several as many, the first met.
            let most = n.into_values().max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            return most.and_then(|(_, i)| v.get(i).cloned()).unwrap_or(Value::Null);
        }
        // The first and last by date, or by letter, when they aren't numbers.
        Func::Minimum | Func::Maximum if v.iter().any(|x| x.as_f64().is_none()) => {
            let key = |x: &Value| (x.temporal_key(), x.to_string());
            let mut v = v;
            v.sort_by_key(key);
            return if of == Func::Minimum { v.into_iter().next() } else { v.into_iter().next_back() }.unwrap_or(Value::Null);
        }
        _ => {}
    }
    let ints = v.iter().all(|x| matches!(x, Value::Int(_)));
    let mut n = falling(&v);
    n.reverse();
    if n.is_empty() {
        return Value::Null;
    }
    let count = n.len() as f64;
    let mean = n.iter().sum::<f64>() / count;
    // Between the two values either side of the place, as spreadsheets' quartiles are.
    let at = |share: f64| {
        let p = share * (count - 1.0);
        let (lo, hi) = (p.floor() as usize, p.ceil() as usize);
        let (a, b) = (n.get(lo).copied().unwrap_or(f64::NAN), n.get(hi).copied().unwrap_or(f64::NAN));
        a + (b - a) * (p - p.floor())
    };
    let as_given = |x: f64| if ints && x.fract() == 0.0 { super::whole(x) } else { real(x) };
    match of {
        Func::Sum => as_given(n.iter().sum()),
        Func::Mean => real(mean),
        Func::Median => as_given(at(0.5)),
        Func::Q1 => as_given(at(0.25)),
        Func::Q3 => as_given(at(0.75)),
        Func::Minimum => as_given(at(0.0)),
        Func::Maximum => as_given(at(1.0)),
        Func::Stdev => real((n.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / count).sqrt()),
        _ => Value::Null,
    }
}
