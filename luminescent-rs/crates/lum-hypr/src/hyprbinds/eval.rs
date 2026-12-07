//! Working out the values in a config without running it: plain strings joined with `..`, and the small
//! expressions configs use for keys (numbers, arithmetic, comparisons, `and` / `or`, and calls to helpers like
//! `local function digitCode(d) return ... end`). Anything else is "can't tell from the file alone".

use std::collections::{BTreeMap, HashMap};

use super::lex::{Kind, Tok};

/// A Lua value as far as the evaluator goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Lua {
    Nil,
    Bool(bool),
    Num(f64),
    Str(String),
}

/// Helpers a config defines (`local function name(params) return expr end`): their parameters and body.
pub type Funcs = BTreeMap<String, (Vec<String>, Vec<Tok>)>;
pub type Env = HashMap<String, Lua>;

#[derive(Debug)]
struct CantTell;

type Result<T> = std::result::Result<T, CantTell>;

impl Lua {
    /// Python's `x in (None, False)`, which 0 also passes (0 == False there).
    fn falsy(&self) -> bool {
        matches!(self, Lua::Nil | Lua::Bool(false)) || *self == Lua::Num(0.0)
    }

    fn number(&self) -> Result<f64> {
        match self {
            Lua::Num(n) => Ok(*n),
            Lua::Bool(b) => Ok(f64::from(u8::from(*b))),
            Lua::Str(s) => s.trim().parse().map_err(|_| CantTell),
            Lua::Nil => Err(CantTell),
        }
    }

    /// What `..` makes of it: whole numbers without ".0", like Lua.
    fn text(&self) -> Result<String> {
        match self {
            Lua::Str(s) => Ok(s.clone()),
            Lua::Num(n) => Ok(number_text(*n)),
            Lua::Bool(_) | Lua::Nil => Err(CantTell),
        }
    }

    fn equals(&self, other: &Lua) -> bool {
        match (self, other) {
            (Lua::Bool(_) | Lua::Num(_), Lua::Bool(_) | Lua::Num(_)) => {
                self.number().ok() == other.number().ok()
            }
            _ => self == other,
        }
    }
}

pub fn number_text(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 {
        if n.abs() < 1e18 {
            // a whole number this small fits an i64 exactly
            #[allow(clippy::cast_possible_truncation)]
            return (n as i64).to_string();
        }
        return format!("{n:.0}");
    }
    lum_core::pyjson::float_repr(n)
}

const PRECEDENCE: [&[&str]; 6] =
    [&["or"], &["and"], &["==", "~=", "<", ">", "<=", ">="], &[".."], &["+", "-"], &["*", "/", "%", "//"]];

struct Eval<'a> {
    toks: &'a [Tok],
    i: usize,
    env: &'a Env,
    funcs: &'a Funcs,
    depth: usize,
}

impl<'a> Eval<'a> {
    fn run(mut self) -> Result<Lua> {
        let value = self.expr(0)?;
        if self.i == self.toks.len() { Ok(value) } else { Err(CantTell) }
    }

    fn peek_is(&self, texts: &[&str]) -> bool {
        self.toks
            .get(self.i)
            .is_some_and(|t| matches!(t.kind, Kind::Op | Kind::Name) && texts.contains(&t.text.as_str()))
    }

    fn expr(&mut self, level: usize) -> Result<Lua> {
        let Some(ops) = PRECEDENCE.get(level) else { return self.unary() };
        let mut left = self.expr(level + 1)?;
        while self.peek_is(ops) {
            let op = self.toks[self.i].text.clone();
            self.i += 1;
            // `..` is right-associative
            let right = self.expr(if op == ".." { level } else { level + 1 })?;
            left = apply(&op, left, right)?;
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Lua> {
        if self.peek_is(&["-"]) {
            self.i += 1;
            return Ok(Lua::Num(-self.unary()?.number()?));
        }
        if self.peek_is(&["not"]) {
            self.i += 1;
            return Ok(Lua::Bool(self.unary()?.falsy()));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Lua> {
        let t = self.toks.get(self.i).ok_or(CantTell)?;
        self.i += 1;
        match t.kind {
            Kind::Str => Ok(Lua::Str(t.value.clone())),
            Kind::Num => {
                let lower = t.text.to_lowercase();
                let n = match lower.strip_prefix("0x") {
                    Some(hex) => i64::from_str_radix(hex, 16).map(|n| n as f64).map_err(|_| CantTell)?,
                    None => t.text.parse().map_err(|_| CantTell)?,
                };
                Ok(Lua::Num(n))
            }
            Kind::Op if t.text == "(" => {
                let value = self.expr(0)?;
                if !self.peek_is(&[")"]) {
                    return Err(CantTell);
                }
                self.i += 1;
                Ok(value)
            }
            Kind::Name => match t.text.as_str() {
                "true" => Ok(Lua::Bool(true)),
                "false" => Ok(Lua::Bool(false)),
                "nil" => Ok(Lua::Nil),
                name if self.peek_is(&["("]) => self.call(name),
                name => self.env.get(name).cloned().ok_or(CantTell),
            },
            Kind::Op => Err(CantTell),
        }
    }

    fn call(&mut self, name: &str) -> Result<Lua> {
        let (params, body) = self.funcs.get(name).ok_or(CantTell)?;
        if self.depth > 8 {
            return Err(CantTell);
        }
        self.i += 1;
        let mut args: Vec<&[Tok]> = Vec::new();
        let mut from = self.i;
        let mut depth = 0;
        while let Some(x) = self.toks.get(self.i) {
            if x.opens() {
                depth += 1;
            } else if x.closes() {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            if x.is_op(",") && depth == 0 {
                args.push(&self.toks[from..self.i]);
                from = self.i + 1;
            }
            self.i += 1;
        }
        if self.i > from {
            args.push(&self.toks[from..self.i]);
        }
        self.i += 1;
        let mut env = self.env.clone();
        for (param, arg) in params.iter().zip(args) {
            let value =
                Eval { toks: arg, i: 0, env: self.env, funcs: self.funcs, depth: self.depth + 1 }.run()?;
            env.insert(param.clone(), value);
        }
        Eval { toks: body, i: 0, env: &env, funcs: self.funcs, depth: self.depth + 1 }.run()
    }
}

/// Python's float `%`: the result takes the divisor's sign.
fn python_mod(a: f64, b: f64) -> f64 {
    let m = a % b;
    if m != 0.0 && (b < 0.0) != (m < 0.0) { m + b } else { m }
}

fn apply(op: &str, a: Lua, b: Lua) -> Result<Lua> {
    match op {
        "or" => return Ok(if a.falsy() { b } else { a }),
        "and" => return Ok(if a.falsy() { a } else { b }),
        "==" => return Ok(Lua::Bool(a.equals(&b))),
        "~=" => return Ok(Lua::Bool(!a.equals(&b))),
        ".." => return Ok(Lua::Str(a.text()? + &b.text()?)),
        _ => {}
    }
    let (x, y) = (a.number()?, b.number()?);
    if y == 0.0 && matches!(op, "/" | "%" | "//") {
        return Err(CantTell);
    }
    Ok(match op {
        "<" => Lua::Bool(x < y),
        ">" => Lua::Bool(x > y),
        "<=" => Lua::Bool(x <= y),
        ">=" => Lua::Bool(x >= y),
        "+" => Lua::Num(x + y),
        "-" => Lua::Num(x - y),
        "*" => Lua::Num(x * y),
        "/" => Lua::Num(x / y),
        "%" => Lua::Num(python_mod(x, y)),
        "//" => Lua::Num((x / y).floor()),
        _ => return Err(CantTell),
    })
}

/// The value of an expression, or `None` if it can't be worked out from the file alone.
pub fn eval_expr(toks: &[Tok], env: &Env, funcs: &Funcs) -> Option<Lua> {
    Eval { toks, i: 0, env, funcs, depth: 0 }.run().ok()
}

/// The parts of a `..` chain: strings, or `None` where one can't be worked out statically, and the variable
/// names it uses.
pub fn evaluate(toks: &[Tok], variables: &BTreeMap<String, String>) -> (Vec<Option<String>>, Vec<String>) {
    let mut parts = Vec::new();
    let mut names = Vec::new();
    let mut cur: Vec<&Tok> = Vec::new();
    let mut depth = 0i32;
    let end = Tok::op("..");
    for t in toks.iter().chain([&end]) {
        if t.opens() {
            depth += 1;
        } else if t.closes() {
            depth -= 1;
        }
        if depth == 0 && t.is_op("..") {
            match cur.as_slice() {
                [one] if one.kind == Kind::Str => parts.push(Some(one.value.clone())),
                [one] if one.kind == Kind::Num => parts.push(Some(one.text.clone())),
                [one] if one.is_name("true") || one.is_name("false") => parts.push(Some(one.text.clone())),
                [one] if one.kind == Kind::Name => {
                    names.push(one.text.clone());
                    parts.push(variables.get(&one.text).cloned());
                }
                _ => {
                    names.extend(cur.iter().filter(|x| x.kind == Kind::Name).map(|x| x.text.clone()));
                    parts.push(None);
                }
            }
            cur.clear();
            continue;
        }
        cur.push(t);
    }
    (parts, names)
}

/// The parts joined, if every one is known.
pub fn join(parts: &[Option<String>]) -> Option<String> {
    parts.iter().map(Option::as_deref).collect::<Option<Vec<&str>>>().map(|p| p.concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hyprbinds::lex::tokenize;

    fn value(src: &str) -> Option<Lua> {
        let mut funcs = Funcs::new();
        let body = tokenize("\"code:\" .. (d + 9)");
        funcs.insert("digitCode".into(), (vec!["d".into()], body));
        let mut env = Env::new();
        env.insert("mainMod".into(), Lua::Str("SUPER".into()));
        env.insert("i".into(), Lua::Num(2.0));
        eval_expr(&tokenize(src), &env, &funcs)
    }

    #[test]
    fn expressions_work_out_like_python() {
        assert_eq!(value("mainMod .. \" + \" .. i"), Some(Lua::Str("SUPER + 2".into())));
        assert_eq!(value("digitCode(i)"), Some(Lua::Str("code:11".into())));
        assert_eq!(value("i % 10 == 2 and \"yes\" or \"no\""), Some(Lua::Str("yes".into())));
        assert_eq!(value("-7 // 2"), Some(Lua::Num(-4.0)));
        assert_eq!(value("-7 % 3"), Some(Lua::Num(2.0)));
        assert_eq!(value("1 / 0"), None);
        assert_eq!(value("nil .. \"x\""), None);
        assert_eq!(value("2.5 .. \"\""), Some(Lua::Str("2.5".into())));
        assert_eq!(value("0x1F + 1"), Some(Lua::Num(32.0)));
        assert_eq!(value("unknown"), None);
    }
}
