//! The `hl.bind(...)` calls in the Lua config files, with what each one's keys and dispatcher are made of.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use regex::Regex;

use super::eval::{Env, Funcs, Lua, eval_expr, evaluate, join};
use super::lex::{Kind, Tok, tokenize};

/// The innermost `for NAME = start, stop do` around a call: binds made in it take that loop's values in turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    pub var: String,
    pub start: Vec<Tok>,
    /// `local NAME = expr` lines inside the loop.
    pub locals: Vec<(String, Vec<Tok>)>,
}

/// One `hl.bind(...)` in a config file.
#[derive(Debug, Clone)]
pub struct Call {
    pub file: PathBuf,
    pub line: usize,
    pub end_line: usize,
    /// Byte offsets of the whole call in the file.
    pub start: usize,
    pub end: usize,
    /// The tokens of each argument.
    pub args: Vec<Vec<Tok>>,
    /// The file's text when it was read.
    pub src: Arc<str>,
    pub in_loop: bool,
    pub local_vars: BTreeMap<String, String>,
    pub funcs: Arc<Funcs>,
    pub looped: Option<Loop>,
    /// Binds matched to it so far (a loop's pass).
    pub count: usize,
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?\d+(\.\d+)?$").expect("a valid pattern"));

impl Call {
    /// The variables as they are when the bind runs (in a loop: in its `iteration`-th pass).
    pub fn env(&self, iteration: usize) -> Env {
        let mut env: Env = self
            .local_vars
            .iter()
            .map(|(k, v)| {
                let value = match v.parse::<f64>() {
                    Ok(n) if NUMBER.is_match(v) => Lua::Num(n),
                    _ => Lua::Str(v.clone()),
                };
                (k.clone(), value)
            })
            .collect();
        if let Some(looped) = &self.looped {
            if let Some(Lua::Num(start)) = eval_expr(&looped.start, &env, &self.funcs) {
                #[allow(clippy::cast_precision_loss)]
                env.insert(looped.var.clone(), Lua::Num(start + iteration as f64));
            }
            for (name, toks) in &looped.locals {
                let value = eval_expr(toks, &env, &self.funcs).unwrap_or(Lua::Nil);
                env.insert(name.clone(), value);
            }
        }
        env
    }

    /// The keys text when it can be worked out ("SUPER + 2" for the second pass of a loop).
    pub fn keys_text(&self, iteration: usize) -> Option<String> {
        let first = self.args.first()?;
        match eval_expr(first, &self.env(iteration), &self.funcs)? {
            Lua::Str(s) => Some(s),
            _ => None,
        }
    }

    /// An argument as written.
    pub fn arg_text(&self, i: usize) -> &str {
        self.arg_span(i).map_or("", |(start, end)| &self.src[start..end])
    }

    /// Byte offsets of an argument.
    pub fn arg_span(&self, i: usize) -> Option<(usize, usize)> {
        let arg = self.args.get(i)?;
        Some((arg.first()?.start, arg.last()?.end))
    }
}

#[derive(Debug, Clone)]
pub struct ParsedFile {
    pub path: PathBuf,
    pub calls: Vec<Call>,
    /// `NAME = "string"` assignments at the top of the file (globals and locals).
    pub variables: BTreeMap<String, String>,
    pub globals: BTreeMap<String, String>,
}

const OPENERS: [&str; 4] = ["function", "if", "do", "repeat"];
const LOOPS: [&str; 3] = ["for", "while", "repeat"];
const STATEMENT_WORDS: [&str; 11] =
    ["local", "function", "end", "if", "for", "while", "return", "then", "do", "else", "elseif"];

/// Where a simple expression (strings, names, numbers, `..`, calls) that starts at `toks[i]` ends.
fn expr_end(toks: &[Tok], i: usize) -> usize {
    let mut depth = 0;
    let mut j = i;
    while let Some(t) = toks.get(j) {
        if t.opens() {
            depth += 1;
        } else if t.closes() {
            if depth == 0 {
                break;
            }
            depth -= 1;
        } else if depth == 0 {
            if t.kind == Kind::Op && !matches!(t.text.as_str(), ".." | "." | ":") {
                break;
            }
            if t.kind == Kind::Name && STATEMENT_WORDS.contains(&t.text.as_str()) {
                break;
            }
            let value = |t: &Tok| matches!(t.kind, Kind::Name | Kind::Str | Kind::Num);
            if j > i && value(t) && value(&toks[j - 1]) && !matches!(toks[j - 1].text.as_str(), "." | ":") {
                // the next statement
                break;
            }
        }
        j += 1;
    }
    j
}

fn after_dot(toks: &[Tok], i: usize) -> bool {
    i > 0 && matches!(toks[i - 1].text.as_str(), "." | ":")
}

pub fn parse_file(path: &Path, inherited: &BTreeMap<String, String>) -> io::Result<ParsedFile> {
    let src: Arc<str> = String::from_utf8_lossy(&fs::read(path)?).into();
    Ok(parse_text(path, src, inherited))
}

pub fn parse_text(path: &Path, src: Arc<str>, inherited: &BTreeMap<String, String>) -> ParsedFile {
    let toks = tokenize(&src);
    let mut variables = inherited.clone();
    let mut globals = BTreeMap::new();
    let mut funcs = Funcs::new();
    // the calls are finished once the whole file is read: helpers and loop locals defined after a call still
    // count for it, as in the Python app, where they share one dict
    let mut calls: Vec<(Call, Option<usize>)> = Vec::new();
    let mut loops: Vec<Loop> = Vec::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut stack_loops: Vec<Option<usize>> = Vec::new();
    let text = |j: usize| toks.get(j).map_or("", |t: &Tok| t.text.as_str());
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        if t.kind == Kind::Name {
            if t.text == "for" || t.text == "while" {
                let mut info = None;
                // for NAME = start, stop do
                if t.text == "for"
                    && i + 2 < toks.len()
                    && toks[i + 1].kind == Kind::Name
                    && text(i + 2) == "="
                {
                    let mut j = i + 3;
                    let mut depth = 0i32;
                    while j < toks.len() && !(depth == 0 && toks[j].text == ",") {
                        depth += i32::from(toks[j].opens());
                        depth -= i32::from(toks[j].closes());
                        j += 1;
                    }
                    loops.push(Loop {
                        var: toks[i + 1].text.clone(),
                        start: toks[i + 3..j].to_vec(),
                        locals: Vec::new(),
                    });
                    info = Some(loops.len() - 1);
                }
                stack.push(if t.text == "for" { "for" } else { "while" });
                stack_loops.push(info);
                // the `do` that follows belongs to this loop
                let mut j = i + 1;
                while j < toks.len() && !toks[j].is_name("do") {
                    j += 1;
                }
                i = j + 1;
                continue;
            }
            let local_function = t.text == "local" && text(i + 1) == "function";
            if t.text == "function" || local_function {
                // local function NAME(params) return EXPR end: a helper keys can be worked out with
                let k = if local_function { i + 2 } else { i + 1 };
                if k + 1 < toks.len() && toks[k].kind == Kind::Name && text(k + 1) == "(" {
                    let mut j = k + 2;
                    let mut params = Vec::new();
                    while j < toks.len() && toks[j].text != ")" {
                        if toks[j].kind == Kind::Name {
                            params.push(toks[j].text.clone());
                        }
                        j += 1;
                    }
                    if j + 1 < toks.len() && text(j + 1) == "return" {
                        let mut e = j + 2;
                        let mut depth = 0i32;
                        while e < toks.len() && !(depth == 0 && toks[e].is_name("end")) {
                            depth += i32::from(toks[e].opens());
                            depth -= i32::from(toks[e].closes());
                            e += 1;
                        }
                        funcs.insert(toks[k].text.clone(), (params, toks[j + 2..e].to_vec()));
                    }
                }
                if local_function {
                    i += 1;
                    continue;
                }
            }
            let word = t.text.as_str();
            if OPENERS.contains(&word) {
                stack.push(match word {
                    "function" => "function",
                    "if" => "if",
                    "do" => "do",
                    _ => "repeat",
                });
                stack_loops.push(None);
            } else if word == "end" || word == "until" {
                if stack.pop().is_some() {
                    stack_loops.pop();
                }
            } else if stack.last() == Some(&"for")
                && let Some(Some(info)) = stack_loops.last()
                && word == "local"
                && i + 2 < toks.len()
                && toks[i + 1].kind == Kind::Name
                && text(i + 2) == "="
            {
                let end = expr_end(&toks, i + 3);
                loops[*info].locals.push((toks[i + 1].text.clone(), toks[i + 3..end].to_vec()));
            } else if stack.iter().all(|s| *s == "do") {
                // NAME = expr / local NAME = expr at file level
                let is_local = word == "local";
                let k = if is_local { i + 1 } else { i };
                if k + 2 < toks.len()
                    && toks[k].kind == Kind::Name
                    && toks[k + 1].is_op("=")
                    && !after_dot(&toks, i)
                {
                    let end = expr_end(&toks, k + 2);
                    let (parts, _) = evaluate(&toks[k + 2..end], &variables);
                    let mut value = join(&parts);
                    if value.is_none() && end == k + 3 && toks[k + 2].kind == Kind::Num {
                        value = Some(toks[k + 2].text.clone());
                    }
                    if let Some(value) = value {
                        variables.insert(toks[k].text.clone(), value.clone());
                        if !is_local {
                            globals.insert(toks[k].text.clone(), value);
                        }
                    }
                }
            }
        }
        if t.is_name("hl")
            && i + 3 < toks.len()
            && text(i + 1) == "."
            && text(i + 2) == "bind"
            && text(i + 3) == "("
            && !after_dot(&toks, i)
        {
            let (mut depth, mut blocks) = (0i32, 0i32);
            let mut j = i + 4;
            let mut args = Vec::new();
            let mut cur = Vec::new();
            while let Some(x) = toks.get(j) {
                if x.opens() {
                    depth += 1;
                } else if x.closes() {
                    if depth == 0 && x.text == ")" {
                        break;
                    }
                    depth -= 1;
                } else if x.kind == Kind::Name && OPENERS.contains(&x.text.as_str()) {
                    blocks += 1;
                } else if x.kind == Kind::Name && (x.text == "end" || x.text == "until") {
                    blocks -= 1;
                }
                if x.is_op(",") && depth == 0 && blocks == 0 {
                    args.push(std::mem::take(&mut cur));
                } else {
                    cur.push(x.clone());
                }
                j += 1;
            }
            if !cur.is_empty() {
                args.push(cur);
            }
            if j < toks.len() {
                let looped = stack_loops.iter().rev().find_map(|l| *l);
                let call = Call {
                    file: path.to_owned(),
                    line: t.line,
                    end_line: toks[j].line,
                    start: t.start,
                    end: toks[j].end,
                    args,
                    src: src.clone(),
                    in_loop: stack.iter().any(|s| LOOPS.contains(s)),
                    local_vars: variables.clone(),
                    funcs: Arc::default(),
                    looped: None,
                    count: 0,
                };
                calls.push((call, looped));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    let funcs = Arc::new(funcs);
    let calls = calls
        .into_iter()
        .map(|(mut call, looped)| {
            call.funcs = funcs.clone();
            call.looped = looped.map(|l| loops[l].clone());
            call
        })
        .collect();
    ParsedFile { path: path.to_owned(), calls, variables, globals }
}

static REQUIRE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?m)^[^-\n]*\brequire\s*\(?\s*["']([\w./-]+)["']"#).expect("a valid pattern")
});

/// The Lua config files in the order Hyprland runs them: `hyprland.lua`, then what it `require`s, then any other
/// `.lua` file in the folder (loaded some other way).
pub fn config_files(dir: &Path) -> Vec<PathBuf> {
    let main = dir.join("hyprland.lua");
    if !main.is_file() {
        return Vec::new();
    }
    let mut order = Vec::new();
    visit(dir, &main, &mut order);
    let mut rest = Vec::new();
    walk_lua(dir, &mut rest);
    for path in rest {
        if !order.contains(&path) {
            order.push(path);
        }
    }
    order
}

fn visit(dir: &Path, path: &Path, order: &mut Vec<PathBuf>) {
    if order.iter().any(|p| p == path) || !path.is_file() {
        return;
    }
    order.push(path.to_owned());
    let Ok(bytes) = fs::read(path) else { return };
    let text = String::from_utf8_lossy(&bytes);
    for found in REQUIRE.captures_iter(&text) {
        let mut next = dir.to_owned();
        for part in found[1].split('.') {
            next.push(part);
        }
        let mut name = next.into_os_string();
        name.push(".lua");
        visit(dir, &PathBuf::from(name), order);
    }
}

/// Every `.lua` file under `dir`, a folder's own files (sorted) before its subfolders, like `os.walk`.
fn walk_lua(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    let (folders, files): (Vec<PathBuf>, Vec<PathBuf>) = entries.into_iter().partition(|p| p.is_dir());
    out.extend(files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "lua")));
    for folder in folders {
        walk_lua(&folder, out);
    }
}

/// Every config file parsed. Globals set in a later file (`variables.lua`) are seen by binds in an earlier one,
/// as they are when Hyprland runs them.
pub fn parse_config(dir: &Path) -> Vec<ParsedFile> {
    let mut files = Vec::new();
    let mut globals = BTreeMap::new();
    for path in config_files(dir) {
        let Ok(parsed) = parse_file(&path, &globals) else { continue };
        globals.extend(parsed.globals.iter().map(|(k, v)| (k.clone(), v.clone())));
        files.push(parsed);
    }
    for file in &mut files {
        for call in &mut file.calls {
            for (k, v) in &globals {
                call.local_vars.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    files
}
