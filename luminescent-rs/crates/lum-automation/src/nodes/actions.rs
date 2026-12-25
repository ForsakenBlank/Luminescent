//! Actions: nodes that do something when a pulse arrives.
//!
//! What needs the app (cards, dialogs, the overlay, keys) goes out as an [`Out`]; what waits on the system or the
//! network (commands, web requests, downloads, file copies) runs on a thread of its own through [`Cx::spawn`].

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::engine::{Answer, Cx, NodeRuntime, Out, Reply};
use crate::spec::Choices;
use crate::text::{self, Filter, MAX_TEXT, clip_chars, expand_user, last_chars};
use crate::work::{Job, JobHandle, JobMsg};

/// The inputs of requests still waiting for the app's answer, by token.
#[derive(Default)]
pub(super) struct Waiting {
    next: u64,
    inputs: HashMap<u64, String>,
}

impl Waiting {
    pub(super) fn push(&mut self, input: &str) -> u64 {
        self.next += 1;
        self.inputs.insert(self.next, input.to_owned());
        self.next
    }

    /// For what has one box on the screen however often it is asked: the earlier questions are gone with it.
    fn only(&mut self, input: &str) -> u64 {
        self.inputs.clear();
        self.push(input)
    }

    fn take(&mut self, token: u64) -> Option<String> {
        self.inputs.remove(&token)
    }
}

/// One job at a time, the next pulses behind it. A quick interval in front of a slow server started a thread for
/// every pulse.
#[derive(Default)]
struct Line {
    busy: bool,
    waiting: VecDeque<String>,
}

/// More than this wait for nothing: they are dropped.
const LONGEST_LINE: usize = 20;

impl Line {
    /// Whether this one can go now.
    fn go(&mut self, input: &str) -> bool {
        if self.busy && self.waiting.len() < LONGEST_LINE {
            self.waiting.push_back(input.to_owned());
        }
        !std::mem::replace(&mut self.busy, true)
    }

    /// The job is done: whose turn it is.
    fn next(&mut self) -> Option<String> {
        let next = self.waiting.pop_front();
        self.busy = next.is_some();
        next
    }
}

/// Set variable: keeps a value for later (also after a restart). Done carries the new value.
pub struct VarSet;

impl NodeRuntime for VarSet {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let name = cx.raw_str("name").trim().to_owned();
        if name.is_empty() {
            cx.fail("give it a name");
            return;
        }
        let value = cx.f("value", input);
        let old = cx.get_var(&name);
        let value = match cx.raw_str("mode").as_str() {
            "append" => old + &value,
            "add" => {
                let as_number = |s: &str| if s.is_empty() { Some(0.0) } else { text::py_float(s) };
                match (as_number(&old), as_number(&value)) {
                    (Some(a), Some(b)) => text::fmt_number(a + b),
                    _ => {
                        cx.fail("not a number");
                        return;
                    }
                }
            }
            "clear" => String::new(),
            _ => value,
        };
        cx.set_var(&name, &value);
        cx.set_status(format!("{name} = {}", clip_chars(&value, 50)), None);
        cx.fire("done", &value);
    }
}

/// Show: shows what comes through (handy to see what a wire carries) and passes it on.
pub struct Show;

impl NodeRuntime for Show {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let line = input.replace('\n', " ⏎ ");
        let shown = clip_chars(&line, 120);
        cx.set_status(if shown.is_empty() { "(empty)" } else { shown }, None);
        tracing::info!("show [{}]: {}", cx.label(), clip_chars(input, 500));
        cx.fire("out", input);
    }
}

/// Run command: the commands one after another, in the background or in a terminal you can watch.
#[derive(Default)]
pub struct Command {
    running: Option<JobHandle>,
    terminal: Option<InTerminal>,
    queue: VecDeque<String>,
    output: String,
}

struct InTerminal {
    marker: PathBuf,
    script: PathBuf,
    started: f64,
    /// The marker was there, but not written yet.
    seen: bool,
}

impl InTerminal {
    /// Nobody waits for it any more. Without its script the window writes no marker.
    fn forget(&self) {
        let _ = std::fs::remove_file(&self.script);
        let _ = std::fs::remove_file(&self.marker);
    }
}

const RUN: u64 = 1;
const POLL: u64 = 2;

impl Command {
    fn run(&mut self, input: &str, cx: &mut Cx<'_>) {
        cx.working_on(input);
        let (mut lines, given) = if keeps_text_apart(cx) {
            quoted_lines(input, cx)
        } else {
            (split_commands(&cx.f("commands", input)), Vec::new())
        };
        if lines.is_empty() {
            cx.fail("no commands");
            return;
        }
        let folder = cx.raw_str("folder").trim().to_owned();
        let mut cwd = expand_user(if folder.is_empty() { "~" } else { &folder });
        if !cwd.is_dir() {
            cwd = expand_user("~");
        }
        let stop_on_error = cx.flag("stop_on_error");
        let shell = cx.config().shell.clone();
        if cx.flag("terminal") {
            // the terminal is another program, so the script sets them itself
            lines.splice(0..0, given.iter().map(|(name, value)| set_variable(&shell, name, value)));
            self.in_terminal(&lines, &cwd, &shell, stop_on_error, cx);
            return;
        }
        let timeout = cx.config().command_timeout;
        let job =
            cx.spawn(RUN, move |job| run_lines(job, &lines, &given, &cwd, &shell, stop_on_error, timeout));
        self.running = Some(job);
    }

    /// A script in a terminal window you can watch; a marker file says when it ended and how.
    fn in_terminal(&mut self, lines: &[String], cwd: &Path, shell: &str, stop: bool, cx: &mut Cx<'_>) {
        let marker = std::env::temp_dir().join(format!("lum-auto-{}.code", crate::doc::new_id()));
        match cx.host().clone().run_in_terminal(cwd, lines, shell, stop, &marker) {
            Err(e) => {
                cx.fail(&e);
            }
            Ok(script) => {
                cx.set_status("running in a terminal", None);
                self.terminal = Some(InTerminal { marker, script, started: cx.mono(), seen: false });
                cx.after(0.5, POLL);
            }
        }
    }

    fn next_in_queue(&mut self, cx: &mut Cx<'_>) {
        if let Some(input) = self.queue.pop_front() {
            self.run(&input, cx);
        }
    }

    fn finished(&mut self, failed: bool, code: &str, output: String, cx: &mut Cx<'_>) {
        self.output = output;
        cx.set_status(if failed { format!("failed (exit code {code})") } else { "done".to_owned() }, None);
        if failed {
            let last = self.output.lines().rev().find(|l| !l.trim().is_empty() && *l != code);
            let said = last.map(|l| format!(": {}", clip_chars(l.trim(), 160))).unwrap_or_default();
            cx.tell_failed(&format!("exit code {code}{said}"));
        }
        let output = self.output.clone();
        cx.fire(if failed { "failed" } else { "done" }, &output);
        self.next_in_queue(cx);
    }
}

/// How long a text may be to go into an environment variable: Linux takes 128 KiB, its name included.
const LONGEST_GIVEN: usize = 120_000;

fn split_commands(text: &str) -> Vec<String> {
    let lines = text::split_lines(text).into_iter();
    lines.filter(|l| !l.trim().is_empty()).map(str::to_owned).collect()
}

/// Whether what `{input}` and the like bring in is kept apart from the commands. Windows' shells have no safe place
/// to put it.
fn keeps_text_apart(cx: &Cx<'_>) -> bool {
    let shell = cx.config().shell.as_str();
    cx.flag("quote") && !cx.is_wired("commands") && !matches!(shell, "cmd" | "powershell")
}

/// The commands with their tokens replaced by environment variables, and those. The lines are split before anything
/// is filled in, so a copied text of three lines does not become three commands.
fn quoted_lines(input: &str, cx: &mut Cx<'_>) -> (Vec<String>, Vec<(String, String)>) {
    let mut given: Vec<(String, String)> = Vec::new();
    let mut lines = Vec::new();
    for line in split_commands(&cx.raw_str("commands")) {
        lines.push(cx.expand_with(&line, input, &mut |token| {
            if !token.is_outside() {
                return token.value;
            }
            // as a variable it is one word already
            let plain = matches!(token.filter, None | Some(Filter::Shell));
            let name = match token.name {
                "input" if plain => "LUM_INPUT".to_owned(),
                "clipboard" if plain => "LUM_CLIPBOARD".to_owned(),
                _ => format!("LUM_TEXT_{}", given.len() + 1),
            };
            let inserted = text::shell_variable(&name, token.before);
            if !given.iter().any(|(n, _)| *n == name) {
                let value = if plain { token.value } else { token.text() };
                let end = value.floor_char_boundary(LONGEST_GIVEN);
                given.push((name, value[..end].replace('\0', "")));
            }
            inserted
        }));
    }
    (lines, given)
}

fn set_variable(shell: &str, name: &str, value: &str) -> String {
    if shell == "fish" {
        format!("set -gx {name} '{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
    } else {
        format!("export {name}='{}'", value.replace('\'', "'\\''"))
    }
}

impl NodeRuntime for Command {
    fn start(&mut self, cx: &mut Cx<'_>) {
        if !cx.flag("quote") && cx.is_outside("commands") && !cx.is_wired("commands") {
            cx.set_status("⚠ text put in here can run as a command: tick the box above", None);
        }
    }

    fn receive(&mut self, port: &str, input: &str, cx: &mut Cx<'_>) {
        if port == "stop" {
            self.queue.clear();
            if let Some(job) = &self.running {
                job.stop();
            }
            if let Some(t) = self.terminal.take() {
                t.forget();
                cx.cancel_all();
                cx.set_status("stopped", None);
            }
            return;
        }
        if self.running.is_some() || self.terminal.is_some() {
            // one run at a time; the next waits its turn
            if self.queue.len() < 20 {
                self.queue.push_back(input.to_owned());
            }
            return;
        }
        self.run(input, cx);
    }

    fn job(&mut self, _token: u64, msg: JobMsg, cx: &mut Cx<'_>) {
        match msg {
            JobMsg::Line(line) => cx.fire("line", &line),
            JobMsg::Status(text) => cx.set_status(text, None),
            JobMsg::Done { ok, text, code } => {
                self.running = None;
                self.finished(!ok, &code, text, cx);
            }
        }
    }

    fn timer(&mut self, _token: u64, cx: &mut Cx<'_>) {
        let Some(t) = &mut self.terminal else { return };
        if t.marker.exists() {
            let code: Option<i32> = std::fs::read_to_string(&t.marker)
                .ok()
                .and_then(|s| s.split_whitespace().next().map(str::to_owned))
                .and_then(|s| s.parse().ok());
            if code.is_none() && !std::mem::replace(&mut t.seen, true) {
                cx.after(0.5, POLL);
                return;
            }
            let code = code.unwrap_or(0);
            t.forget();
            self.terminal = None;
            self.finished(code != 0, &code.to_string(), code.to_string(), cx);
        } else if cx.mono() - t.started > 86_400.0 {
            self.terminal = None;
        } else {
            cx.after(0.5, POLL);
        }
    }

    fn value(&self, _port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        self.output.clone()
    }

    fn stop(&mut self, _cx: &mut Cx<'_>) {
        self.queue.clear();
        if let Some(job) = &self.running {
            job.stop();
        }
        if let Some(t) = self.terminal.take() {
            t.forget();
        }
    }
}

/// Runs the lines one after another on a worker thread and says how it went.
fn run_lines(
    job: &Job,
    lines: &[String],
    given: &[(String, String)],
    cwd: &Path,
    shell: &str,
    stop_on_error: bool,
    timeout: u64,
) {
    let mut out = String::new();
    let (mut failed, mut code) = (false, 0);
    for line in lines {
        if job.stopped() {
            break;
        }
        job.send(JobMsg::Status(format!("running: {}", clip_chars(line, 40))));
        let ended = run_one(job, line, given, cwd, shell, timeout, &mut out);
        if ended != 0 {
            (failed, code) = (true, ended);
            if stop_on_error {
                break;
            }
        }
    }
    let text = last_chars(out.trim(), MAX_TEXT).to_owned();
    job.send(JobMsg::Done { ok: !failed, text, code: code.to_string() });
}

/// One line, with what it prints (both streams together) added to `out`. Gives back its exit code.
fn run_one(
    job: &Job,
    line: &str,
    given: &[(String, String)],
    cwd: &Path,
    shell: &str,
    timeout: u64,
    out: &mut String,
) -> i32 {
    let mut cmd = job.host().shell_command(shell, line);
    cmd.current_dir(cwd).stdin(Stdio::null()).envs(given.iter().map(|(name, value)| (name, value)));
    let pipe = std::io::pipe().and_then(|(r, w)| Ok((r, w.try_clone()?, w)));
    let (reader, stdout, stderr) = match pipe {
        Ok(ends) => ends,
        Err(e) => {
            out.push_str(&format!("could not start: {e}\n"));
            return 127;
        }
    };
    cmd.stdout(stdout).stderr(stderr);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            out.push_str(&format!("could not start: {e}\n"));
            return 127;
        }
    };
    // our copies of the pipe's writing end must go, or the reader would never see the end
    drop(cmd);
    let (done_tx, done_rx) = crossbeam_channel::bounded(1);
    let lines = job.clone();
    std::thread::spawn(move || {
        let _ = done_tx.send(read_output(reader, &lines));
    });
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if job.stopped() {
            let _ = child.kill();
        } else if timeout > 0 && !timed_out && started.elapsed() >= Duration::from_secs(timeout) {
            timed_out = true;
            out.push_str("\n[stopped: took too long]\n");
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // Something the command left running in the background may keep the output open: do not wait on it.
    if let Ok(text) = done_rx.recv_timeout(Duration::from_secs(1)) {
        out.push_str(&text);
    }
    if job.stopped() {
        // Python's QProcess ends a killed command "normally" with code 0, so a stop counts as done.
        return 0;
    }
    if timed_out {
        // what `timeout` says
        return 124;
    }
    status.map_or(1, exit_code)
}

/// The exit code as a shell would say it: 128 and the signal for a program that crashed or was killed.
fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal;
    }
    status.code().unwrap_or(1)
}

fn read_output(reader: impl Read, job: &Job) -> String {
    let mut reader = BufReader::new(reader);
    let mut all = String::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let chunk = String::from_utf8_lossy(&buf);
        let line = chunk.trim_end_matches(['\n', '\r']);
        if !line.trim().is_empty() {
            job.wait_for_room();
            job.send(JobMsg::Line(line.to_owned()));
        }
        if all.len() < MAX_TEXT * 4 {
            all.push_str(&chunk);
        }
    }
    all
}

/// Open a program, file or URL.
#[derive(Default)]
pub struct Open;

impl NodeRuntime for Open {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let target = cx.f("target", input).trim().to_owned();
        if target.is_empty() {
            cx.fail("nothing to open");
            return;
        }
        let args = cx.f("args", input);
        let outside = cx.is_outside("target") || cx.is_outside("args");
        cx.send(Out::Open { target, args, name: cx.label(), outside, reply: cx.reply(1) });
    }

    fn answer(&mut self, _token: u64, answer: Answer, cx: &mut Cx<'_>) {
        match answer {
            Answer::Done(target) => {
                cx.set_status("", None);
                cx.fire("done", &target);
            }
            Answer::Failed(e) => cx.fail(&e),
            Answer::Cancelled => {}
        }
    }
}

/// Close a program: every running copy of it.
pub struct CloseProgram;

impl NodeRuntime for CloseProgram {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let name = cx.f("name", input).trim().to_owned();
        if name.is_empty() {
            return;
        }
        let force = cx.flag("force");
        cx.spawn(1, move |job| {
            let ok = job.host().close_program(&name, force);
            job.send(JobMsg::Done { ok, text: name, code: String::new() });
        });
    }

    fn job(&mut self, _token: u64, msg: JobMsg, cx: &mut Cx<'_>) {
        if let JobMsg::Done { ok, text, .. } = msg {
            cx.fire(if ok { "done" } else { "not_running" }, &text);
        }
    }
}

/// Open / close Luminescent.
pub struct Overlay;

impl NodeRuntime for Overlay {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let page = match cx.raw_str("page") {
            p if p.is_empty() => "dashboard".to_owned(),
            p => p,
        };
        cx.send(Out::Overlay { mode: cx.raw_str("mode"), page });
        cx.fire("done", input);
    }
}

const CHOOSE: &str = "Choose one";

/// Luminescent tool, Run a dashboard item, Switch dashboard and Switch theme: ask the app, and pass the pulse on
/// once it was done.
pub struct AskApp {
    ask: fn(String, Reply) -> Out,
    field: &'static str,
    waiting: Waiting,
}

impl AskApp {
    pub fn new(field: &'static str, ask: fn(String, Reply) -> Out) -> AskApp {
        AskApp { ask, field, waiting: Waiting::default() }
    }
}

impl NodeRuntime for AskApp {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let choice = cx.raw_str(self.field);
        if choice.is_empty() {
            cx.fail(CHOOSE);
            return;
        }
        cx.set_status("", None);
        let reply = cx.reply(self.waiting.push(input));
        cx.send((self.ask)(choice, reply));
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        done_or_failed(&mut self.waiting, token, answer, cx);
    }
}

/// Start a timer: a Timer panel, already running.
#[derive(Default)]
pub struct Timer {
    waiting: Waiting,
}

impl NodeRuntime for Timer {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let typed = cx.f("time", input);
        let Some((ms, label)) = lum_calc::timer::parse_entry(&typed, cx.local()) else {
            cx.fail("could not read that time");
            return;
        };
        let shown = if label.is_empty() { typed } else { label.clone() };
        let token = self.waiting.push(&shown);
        cx.send(Out::StartTimer { ms, label, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(shown) = self.waiting.take(token) else { return };
        match answer {
            Answer::Done(_) => cx.fire("started", &shown),
            Answer::Failed(e) => cx.fail(&e),
            Answer::Cancelled => {}
        }
    }
}

/// Workspace on / off: switches a whole workspace on or off (this one too).
pub struct Workspace;

impl NodeRuntime for Workspace {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let wid = match cx.raw_str("workspace") {
            w if w.is_empty() => cx.workspace_id().to_owned(),
            w => w,
        };
        let Some(ws) = cx.workspace(&wid) else { return };
        let enabled = text::truthy(&ws["enabled"]);
        let on = match cx.raw_str("mode").as_str() {
            "toggle" => !enabled,
            mode => mode == "on",
        };
        cx.fire("done", input);
        cx.set_enabled(&wid, Some(on));
    }
}

/// Show a notification: a card, a desktop notification or a warning in the middle of the screen.
pub struct Notify;

impl NodeRuntime for Notify {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let title = cx.f("title", input);
        let text = cx.f("message", input);
        let out = match cx.raw_str("style").as_str() {
            "center" => Out::Alert {
                title,
                text,
                level: "info".into(),
                seconds: 0.0,
                sound: "none".into(),
                reply: None,
            },
            "desktop" => Out::Toast { title, text, ms: 8000 },
            _ => Out::Card { title, text, ms: 6000 },
        };
        cx.send(out);
        cx.fire("done", input);
    }
}

/// Big message: a message box on top of everything; ok fires when it is closed.
#[derive(Default)]
pub struct Message {
    waiting: Waiting,
}

impl NodeRuntime for Message {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let token = self.waiting.only(input);
        let (title, text) = (cx.f("title", input), cx.f("text", input));
        cx.send(Out::Message { title, text, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, _answer: Answer, cx: &mut Cx<'_>) {
        if let Some(input) = self.waiting.take(token) {
            cx.fire("ok", &input);
        }
    }
}

/// Ask me: a box to type in, then carries on with what you typed.
#[derive(Default)]
pub struct Ask {
    waiting: Waiting,
    answer: String,
}

impl NodeRuntime for Ask {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let token = self.waiting.only(input);
        let question = cx.f("question", input);
        let default = cx.f("default", input);
        cx.send(Out::Ask { title: cx.label(), question, default, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(input) = self.waiting.take(token) else { return };
        match answer {
            Answer::Done(text) => {
                self.answer = text;
                let var = cx.raw_str("var");
                if !var.trim().is_empty() {
                    cx.set_var(&var, &self.answer);
                }
                let answer = self.answer.clone();
                cx.fire("answer", &answer);
            }
            Answer::Cancelled | Answer::Failed(_) => cx.fire("cancelled", &input),
        }
    }

    fn value(&self, _port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        self.answer.clone()
    }
}

/// Play a sound.
pub struct Sound;

impl NodeRuntime for Sound {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let file = expand_user(&cx.raw_str("file")).to_string_lossy().into_owned();
        cx.send(Out::Sound { kind: cx.raw_str("sound"), file });
        cx.fire("done", input);
    }
}

/// Say it out loud.
#[derive(Default)]
pub struct Speak {
    waiting: Waiting,
    line: Line,
}

impl Speak {
    fn say(&mut self, input: &str, cx: &mut Cx<'_>) -> bool {
        cx.working_on(input);
        let text = cx.f("text", input).trim().to_owned();
        if text.is_empty() {
            cx.fire("done", input);
            return false;
        }
        let token = self.waiting.push(input);
        cx.send(Out::Speak { text, reply: cx.reply(token) });
        true
    }

    fn next(&mut self, cx: &mut Cx<'_>) {
        while let Some(input) = self.line.next() {
            if self.say(&input, cx) {
                return;
            }
        }
    }
}

impl NodeRuntime for Speak {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        if self.line.go(input) && !self.say(input, cx) {
            self.next(cx);
        }
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(input) = self.waiting.take(token) else { return };
        match answer {
            Answer::Failed(e) => cx.fail(&e),
            _ => cx.fire("done", &input),
        }
        self.next(cx);
    }
}

/// Set wallpaper: one file, or the next or a random one from a folder (a slideshow when a timer feeds it).
#[derive(Default)]
pub struct Wallpaper {
    waiting: Waiting,
}

impl NodeRuntime for Wallpaper {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let mut path = cx.f("path", input).trim().to_owned();
        let mode = cx.raw_str("mode");
        if mode == "next" || mode == "random" {
            let given = expand_user(&path);
            let folder = if given.is_dir() {
                given
            } else {
                given.parent().map(Path::to_path_buf).unwrap_or_default()
            };
            let mut last = cx.state()["last"].as_str().unwrap_or_default().to_owned();
            let Some(picked) = lum_core::wallpaper::pick_from_folder(&folder, &mode, &mut last) else {
                cx.fail_with("no pictures in that folder", input);
                return;
            };
            cx.save_state("last", json!(last));
            path = picked.to_string_lossy().into_owned();
        }
        if path.is_empty() {
            cx.fail_with("pick a picture", input);
            return;
        }
        let shown =
            Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        cx.set_status(shown, None);
        let token = self.waiting.push(&path);
        cx.send(Out::Wallpaper { path, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(path) = self.waiting.take(token) else { return };
        match answer {
            Answer::Failed(e) => {
                cx.fail(&e);
            }
            _ => cx.fire("done", &path),
        }
    }
}

/// The answer of a node that says `done` once it happened, or `failed` with why.
pub(super) fn done_or_failed(waiting: &mut Waiting, token: u64, answer: Answer, cx: &mut Cx<'_>) {
    let Some(input) = waiting.take(token) else { return };
    match answer {
        Answer::Failed(e) => {
            cx.fail(&e);
        }
        _ => {
            cx.set_status("", None);
            cx.fire("done", &input);
        }
    }
}

/// Type text: types into the focused window after a short wait. Done fires when the last letter is out, so an
/// Enter wired behind it does not land in the middle.
#[derive(Default)]
pub struct TypeText {
    next: u64,
    waiting: HashMap<u64, (String, String)>,
    typing: Waiting,
}

impl NodeRuntime for TypeText {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let text = cx.f("text", input);
        let wait = cx.num("delay_ms", "", 300.0).max(0.0).trunc() / 1000.0;
        self.next += 1;
        self.waiting.insert(self.next, (text, input.to_owned()));
        cx.after(wait, self.next);
    }

    fn timer(&mut self, token: u64, cx: &mut Cx<'_>) {
        if let Some((text, input)) = self.waiting.remove(&token) {
            let token = self.typing.push(&input);
            cx.send(Out::TypeText { text, reply: cx.reply(token) });
        }
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        done_or_failed(&mut self.typing, token, answer, cx);
    }
}

/// Press keys: a key combination in the focused window.
pub struct Keys;

impl NodeRuntime for Keys {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let combo = cx.raw_str("combo");
        if !combo.is_empty() {
            cx.send(Out::PressKeys(combo));
        }
        cx.fire("done", input);
    }
}

/// Copy to clipboard. Done fires when the text is there to paste.
#[derive(Default)]
pub struct SetClipboard {
    waiting: Waiting,
}

impl NodeRuntime for SetClipboard {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let text = cx.f("text", input);
        let token = self.waiting.push(input);
        cx.send(Out::SetClipboard { text, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        done_or_failed(&mut self.waiting, token, answer, cx);
    }
}

/// Web request: done carries the answer's text.
#[derive(Default)]
pub struct Http {
    body: String,
    code: String,
    line: Line,
}

impl Http {
    fn ask(&mut self, input: &str, cx: &mut Cx<'_>) {
        cx.working_on(input);
        let url = cx.f("url", input).trim().to_owned();
        let method = match cx.raw_str("method") {
            m if m.is_empty() => "GET".to_owned(),
            m => m,
        };
        let data = body(input, cx);
        let mut headers = vec![("User-Agent".to_owned(), "Luminescent".to_owned())];
        for line in text::split_lines(&cx.raw_str("headers")) {
            let (k, v) = line.split_once(':').unwrap_or((line, ""));
            if !k.trim().is_empty() && !v.trim().is_empty() {
                let v = cx.expand(v.trim(), input);
                headers.push((k.trim().to_owned(), v));
            }
        }
        if !data.is_empty()
            && method != "GET"
            && !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            let json = data.trim_start().starts_with(['{', '[']);
            headers
                .push(("Content-Type".into(), if json { "application/json" } else { "text/plain" }.into()));
        }
        cx.set_status(format!("{method} …"), None);
        cx.spawn(1, move |job| {
            let (ok, text, code) = request(&method, &url, &data, &headers);
            job.send(JobMsg::Done { ok, text, code });
        });
    }
}

/// The body with its tokens filled in. In JSON, what goes between quotes is escaped: a quote or a line break in the
/// output of a command made the server refuse it.
fn body(input: &str, cx: &mut Cx<'_>) -> String {
    let template = cx.raw_str("body");
    let json = template.trim_start().starts_with(['{', '[']);
    if !json || !cx.config().escape_json || cx.is_wired("body") {
        return cx.f("body", input);
    }
    cx.expand_with(&template, input, &mut |token| {
        if token.filter.is_none() && text::in_json_text(token.before) {
            Filter::Json.apply(&token.value)
        } else {
            token.text()
        }
    })
}

impl NodeRuntime for Http {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        if self.line.go(input) {
            self.ask(input, cx);
        }
    }

    fn job(&mut self, _token: u64, msg: JobMsg, cx: &mut Cx<'_>) {
        let JobMsg::Done { ok, text, code } = msg else { return };
        self.body = text;
        self.code = code;
        let body = self.body.clone();
        if ok {
            cx.set_status(self.code.clone(), None);
            cx.fire("done", &body);
        } else {
            // without a code the server never answered, and the text says why
            let why = if self.code.is_empty() { clip_chars(&body, 160) } else { &self.code };
            cx.fail_with(&format!("failed {why}"), &body);
        }
        if let Some(input) = self.line.next() {
            self.ask(&input, cx);
        }
    }

    fn value(&self, port: &str, _input: &str, _cx: &mut Cx<'_>) -> String {
        if port == "status" { self.code.clone() } else { self.body.clone() }
    }
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(secs)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Whether it went well (as Python's urllib: a status under 400), the answer's text and the status code.
fn request(method: &str, url: &str, data: &str, headers: &[(String, String)]) -> (bool, String, String) {
    let mut builder = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    let sent = if !data.is_empty() && method != "GET" {
        builder.body(data.as_bytes().to_vec()).map_err(|e| e.to_string()).and_then(run)
    } else {
        builder.body(()).map_err(|e| e.to_string()).and_then(run)
    };
    match sent {
        Ok((status, body)) => (status < 400, body, status.to_string()),
        Err(e) => (false, e, String::new()),
    }
}

fn run(request: ureq::http::Request<impl ureq::AsSendBody>) -> Result<(u16, String), String> {
    let mut response = agent(30).run(request).map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    let _ = response.body_mut().as_reader().take(MAX_TEXT as u64).read_to_end(&mut bytes);
    Ok((status, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Download a file: done carries the saved file's path.
#[derive(Default)]
pub struct Download {
    line: Line,
}

impl Download {
    fn fetch(&mut self, input: &str, cx: &mut Cx<'_>) {
        cx.working_on(input);
        let url = cx.f("url", input).trim().to_owned();
        let folder = match cx.raw_str("folder") {
            f if f.is_empty() => "~/Downloads".to_owned(),
            f => f,
        };
        let folder = expand_user(&folder);
        let name = match cx.f("name", input).trim() {
            "" => match url_file_name(&url) {
                n if n.is_empty() => "download".to_owned(),
                n => n,
            },
            n => n.to_owned(),
        };
        let path = folder.join(name);
        cx.set_status("downloading…", None);
        cx.spawn(1, move |job| {
            let got = download(job, &url, &folder, &path);
            let (ok, text) = match got {
                Ok(()) => (true, path.to_string_lossy().into_owned()),
                Err(e) => (false, e),
            };
            job.send(JobMsg::Done { ok, text, code: String::new() });
        });
    }
}

impl NodeRuntime for Download {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        if self.line.go(input) {
            self.fetch(input, cx);
        }
    }

    fn job(&mut self, _token: u64, msg: JobMsg, cx: &mut Cx<'_>) {
        let (ok, text) = match msg {
            JobMsg::Done { ok, text, .. } => (ok, text),
            JobMsg::Status(text) => {
                cx.set_status(text, None);
                return;
            }
            JobMsg::Line(_) => return,
        };
        if ok {
            cx.set_status("done", None);
            cx.fire("done", &text);
        } else {
            cx.fail(&text);
        }
        if let Some(input) = self.line.next() {
            self.fetch(&input, cx);
        }
    }
}

/// The last part of a URL's path (`os.path.basename(urlparse(url).path)`).
fn url_file_name(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path = rest.split_once('/').map_or("", |(_, p)| p);
    let path = path.split(['?', '#']).next().unwrap_or_default();
    path.rsplit('/').next().unwrap_or_default().to_owned()
}

/// A server that sends nothing for this long has gone. A big file on a slow line may take as long as it needs.
const STALLED: Duration = Duration::from_secs(60);

/// Into `<name>.part` first: a download that breaks off leaves the older file as it was.
fn download(job: &Job, url: &str, folder: &Path, path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let part = lum_core::store::with_suffix(path, ".part");
    let done =
        fetch_into(job, url, &part).and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn fetch_into(job: &Job, url: &str, part: &Path) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(STALLED))
        .http_status_as_error(false)
        .build()
        .into();
    let response = agent.get(url).header("User-Agent", "Luminescent").call().map_err(|e| e.to_string())?;
    let status = response.status();
    if status.as_u16() >= 400 {
        return Err(format!(
            "HTTP Error {}: {}",
            status.as_u16(),
            status.canonical_reason().unwrap_or_default()
        ));
    }
    let total = response.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    let mut file = std::fs::File::create(part).map_err(|e| e.to_string())?;
    // a read that hangs can not be called off, so it hangs on a thread of its own
    let (tx, rx) = crossbeam_channel::bounded::<std::io::Result<Vec<u8>>>(4);
    std::thread::spawn(move || {
        let mut body = response.into_body().into_reader();
        loop {
            let mut chunk = vec![0; 64 * 1024];
            let read = body.read(&mut chunk).map(|n| {
                chunk.truncate(n);
                chunk
            });
            let last = !matches!(&read, Ok(chunk) if !chunk.is_empty());
            if tx.send(read).is_err() || last {
                return;
            }
        }
    });
    let (mut got, mut heard, mut told) = (0, Instant::now(), Instant::now());
    loop {
        if job.stopped() {
            return Err("stopped".into());
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(chunk)) if chunk.is_empty() => break,
            Ok(Ok(chunk)) => {
                file.write_all(&chunk).map_err(|e| e.to_string())?;
                got += chunk.len() as u64;
                heard = Instant::now();
            }
            Ok(Err(e)) => return Err(e.to_string()),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) if heard.elapsed() < STALLED => {}
            Err(_) => return Err("the server stopped sending".into()),
        }
        if told.elapsed() >= Duration::from_millis(500) {
            told = Instant::now();
            job.send(JobMsg::Status(how_far(got, total)));
        }
    }
    if total.is_some_and(|total| got < total) {
        return Err("the server stopped half way".into());
    }
    file.sync_all().map_err(|e| e.to_string())
}

fn how_far(got: u64, total: Option<u64>) -> String {
    let mb = |bytes: u64| bytes as f64 / 1e6;
    match total {
        Some(total) if total > 0 => {
            format!("{:.1} of {:.1} MB ({} %)", mb(got), mb(total), got.min(total) * 100 / total)
        }
        _ => format!("{:.1} MB", mb(got)),
    }
}

/// A path field with its tokens filled in, and whether a wire or a token had nothing to put there.
fn path_field(key: &str, input: &str, cx: &mut Cx<'_>) -> (PathBuf, bool) {
    if let Some(pulled) = cx.pull(key, input) {
        return (expand_user(pulled.trim()), pulled.trim().is_empty());
    }
    let mut hole = false;
    let typed = cx.expand_with(&cx.raw_str(key), input, &mut |token| {
        hole |= token.value.trim().is_empty();
        token.value
    });
    (expand_user(typed.trim()), hole)
}

/// Copy / move / delete: done carries the new path.
#[derive(Default)]
pub struct FileOp {
    line: Line,
}

impl FileOp {
    fn next(&mut self, cx: &mut Cx<'_>) {
        while let Some(input) = self.line.next() {
            if self.work(&input, cx) {
                return;
            }
        }
    }

    /// Whether there is something to wait for.
    fn work(&mut self, input: &str, cx: &mut Cx<'_>) -> bool {
        let op = cx.raw_str("op");
        let (src, hole) = path_field("src", input, cx);
        if hole && op == "delete" {
            // "~/Downloads/{input}" with nothing in it is all of Downloads
            let text = "nothing was deleted: a part of the path is empty";
            cx.fail(text);
            return false;
        }
        let (dst, _) = path_field("dst", input, cx);
        let to_bin = cx.config().delete_to_bin;
        cx.spawn(1, move |job| {
            let done = if op == "delete" {
                delete(&src, &expand_user("~"), to_bin.then(|| job.host()))
            } else {
                file_op(&op, &src, &dst)
            };
            let (ok, text) = match done {
                Ok(done) => (true, done.to_string_lossy().into_owned()),
                Err(e) => (false, e.to_string()),
            };
            job.send(JobMsg::Done { ok, text, code: String::new() });
        });
        true
    }
}

impl NodeRuntime for FileOp {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        if self.line.go(input) && !self.work(input, cx) {
            self.next(cx);
        }
    }

    fn job(&mut self, _token: u64, msg: JobMsg, cx: &mut Cx<'_>) {
        let JobMsg::Done { ok, text, .. } = msg else { return };
        if ok {
            cx.set_status("", None);
            cx.fire("done", &text);
        } else {
            cx.fail(&text);
        }
        self.next(cx);
    }
}

fn file_op(op: &str, src: &Path, dst: &Path) -> std::io::Result<PathBuf> {
    match op {
        "mkdir" => std::fs::create_dir_all(src).map(|_| src.to_owned()),
        _ => {
            let target = match src.file_name() {
                Some(name) if dst.is_dir() => dst.join(name),
                _ => dst.to_owned(),
            };
            refuse_onto_itself(src, &target)?;
            if op == "move" {
                move_path(src, &target)?;
            } else if src.is_dir() {
                copy_tree(src, &target)?;
            } else {
                std::fs::copy(src, &target)?;
            }
            Ok(target)
        }
    }
}

/// Deletes `src`, into the bin when there is one to use. Never `home`, nor a folder it is in.
fn delete(src: &Path, home: &Path, bin: Option<&dyn crate::Host>) -> std::io::Result<PathBuf> {
    use std::io::Error;
    // a link is deleted itself, not what it points at
    let is_link = src.symlink_metadata()?.file_type().is_symlink();
    let real = if is_link { src.to_owned() } else { src.canonicalize()? };
    let home = home.canonicalize().unwrap_or_else(|_| home.to_owned());
    if !is_link && home.starts_with(&real) {
        return Err(Error::other("your home folder and what it is in are never deleted"));
    }
    match bin {
        Some(host) => host.trash(src).map_err(Error::other)?,
        None if !is_link && src.is_dir() => std::fs::remove_dir_all(src)?,
        None => std::fs::remove_file(src)?,
    }
    Ok(src.to_owned())
}

/// Copying a file onto itself empties it, and a folder into itself has no end.
fn refuse_onto_itself(src: &Path, target: &Path) -> std::io::Result<()> {
    let from = src.canonicalize()?;
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let to =
        target.canonicalize().ok().or_else(|| Some(folder.canonicalize().ok()?.join(target.file_name()?)));
    match to {
        Some(to) if to == from => Err(std::io::Error::other("it is there already: both paths are the same")),
        Some(to) if from.is_dir() && to.starts_with(&from) => {
            Err(std::io::Error::other("a folder can not go into itself"))
        }
        _ => Ok(()),
    }
}

/// `shutil.move`: a rename, or a copy and delete when the rename can not cross between disks.
fn move_path(src: &Path, target: &Path) -> std::io::Result<()> {
    if std::fs::rename(src, target).is_ok() {
        return Ok(());
    }
    if src.is_dir() {
        copy_tree(src, target)?;
        std::fs::remove_dir_all(src)
    } else {
        std::fs::copy(src, target)?;
        std::fs::remove_file(src)
    }
}

/// `shutil.copytree`: fails when the target is there already.
fn copy_tree(src: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir(target)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let to = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Write to a file: adds to its end or replaces it.
pub struct WriteFile;

impl NodeRuntime for WriteFile {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let path = expand_user(cx.f("path", input).trim());
        let mut text = cx.f("text", input);
        if cx.flag("newline") {
            text.push('\n');
        }
        let append = cx.raw_str("mode") == "append";
        match write_file(&path, &text, append) {
            Ok(()) => cx.fire("done", &path.to_string_lossy()),
            Err(e) => cx.fail(&e.to_string()),
        }
    }
}

fn write_file(path: &Path, text: &str, append: bool) -> std::io::Result<()> {
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut file =
        std::fs::OpenOptions::new().create(true).append(append).write(true).truncate(!append).open(path)?;
    file.write_all(text.as_bytes())
}

/// Warning on screen: a big warning in the middle of the screen; ok fires when it closes.
#[derive(Default)]
pub struct Alert {
    waiting: Waiting,
}

impl NodeRuntime for Alert {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let token = self.waiting.only(input);
        let level = match cx.raw_str("level") {
            l if l.is_empty() => "warning".to_owned(),
            l => l,
        };
        let (title, text, seconds) =
            (cx.f("title", input), cx.f("text", input), cx.num("seconds", input, 0.0));
        cx.send(Out::Alert {
            title,
            text,
            level,
            seconds,
            sound: cx.raw_str("sound"),
            reply: Some(cx.reply(token)),
        });
    }

    fn answer(&mut self, token: u64, _answer: Answer, cx: &mut Cx<'_>) {
        if let Some(input) = self.waiting.take(token) {
            cx.fire("ok", &input);
        }
    }
}

/// Volume: the default speakers' volume; the volume port reads it as a number.
#[derive(Default)]
pub struct Volume {
    waiting: Waiting,
}

impl NodeRuntime for Volume {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let token = self.waiting.push(input);
        let amount = cx.num("amount", input, 50.0);
        cx.send(Out::Volume { mode: cx.raw_str("mode"), amount, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(input) = self.waiting.take(token) else { return };
        match answer {
            Answer::Done(status) => {
                cx.set_status(status, None);
                cx.fire("done", &input);
            }
            Answer::Failed(e) => cx.fail(&e),
            Answer::Cancelled => {}
        }
    }

    fn value(&self, _port: &str, _input: &str, cx: &mut Cx<'_>) -> String {
        cx.host().volume().map(|(v, _)| format!("{v:.0}")).unwrap_or_default()
    }
}

/// Lock / sleep / shut down, asking first when it should.
#[derive(Default)]
pub struct Power {
    waiting: Waiting,
}

const ASKED: u64 = 1 << 32;

impl Power {
    fn go(&mut self, action: String, input: &str, cx: &mut Cx<'_>) {
        cx.fire("done", input);
        // after the pulse went out, so a done → notification still shows before the screen locks
        let token = self.waiting.push(&action);
        cx.after(0.3, token);
    }
}

impl NodeRuntime for Power {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let action = cx.raw_str("action");
        if cx.flag("ask") && action != "lock" && action != "screen_off" {
            let label = choice_label(cx, "action", &action);
            let token = ASKED | self.waiting.push(input);
            let text = format!("{}: {} now?", cx.label(), label.to_lowercase());
            cx.send(Out::Confirm { title: "Automation".into(), text, yes: label, reply: cx.reply(token) });
            return;
        }
        self.go(action, input, cx);
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        if token & ASKED != 0 {
            let Some(input) = self.waiting.take(token & !ASKED) else { return };
            if matches!(answer, Answer::Done(_)) {
                let action = cx.raw_str("action");
                self.go(action, &input, cx);
            }
        } else if let Answer::Failed(e) = answer {
            cx.fail(&e);
        }
    }

    fn timer(&mut self, token: u64, cx: &mut Cx<'_>) {
        if let Some(action) = self.waiting.take(token) {
            cx.send(Out::Power { action, reply: cx.reply(0) });
        }
    }
}

/// What a choice field shows for `value`.
fn choice_label(cx: &Cx<'_>, key: &str, value: &str) -> String {
    match cx.spec.field(key).map(|f| &f.choices) {
        Some(Choices::Fixed(list)) => list.iter().find(|(v, _)| v == value).map(|(_, l)| l.clone()),
        _ => None,
    }
    .unwrap_or_else(|| value.to_owned())
}

/// Keep awake: on, off or the other way.
#[derive(Default)]
pub struct KeepAwake {
    waiting: Waiting,
}

impl NodeRuntime for KeepAwake {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let on = match cx.raw_str("mode").as_str() {
            "toggle" => None,
            mode => Some(mode == "on"),
        };
        let token = self.waiting.push(input);
        let why = format!("Automation: {}", cx.label());
        cx.send(Out::KeepAwake { on, why, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(input) = self.waiting.take(token) else { return };
        match answer {
            Answer::Done(status) => {
                cx.set_status(status, None);
                cx.fire("done", &input);
            }
            Answer::Failed(e) => cx.fail(&e),
            Answer::Cancelled => {}
        }
    }

    fn value(&self, _port: &str, _input: &str, cx: &mut Cx<'_>) -> String {
        if cx.host().keep_awake_on() { "yes".into() } else { "no".into() }
    }
}

/// Open a note: the Notes panel on that note.
#[derive(Default)]
pub struct OpenNote {
    waiting: Waiting,
}

impl NodeRuntime for OpenNote {
    fn receive(&mut self, _port: &str, input: &str, cx: &mut Cx<'_>) {
        let id = cx.raw_str("note");
        if id.is_empty() {
            cx.fail(CHOOSE);
            return;
        }
        cx.set_status("", None);
        let token = self.waiting.push(input);
        cx.send(Out::OpenNote { id, reply: cx.reply(token) });
    }

    fn answer(&mut self, token: u64, answer: Answer, cx: &mut Cx<'_>) {
        let Some(input) = self.waiting.take(token) else { return };
        match answer {
            Answer::Done(_) => cx.fire("done", &input),
            Answer::Failed(e) => cx.fail(&e),
            Answer::Cancelled => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a folder of its own as the home folder: a mistake in the check must not cost anyone theirs.
    #[test]
    fn the_home_folder_and_what_it_is_in_are_never_deleted() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = dir.path().join("home/me");
        std::fs::create_dir_all(home.join("Downloads")).expect("made");
        for path in [home.clone(), home.join("Downloads/.."), dir.path().join("home")] {
            assert!(delete(&path, &home, None).is_err_and(|e| e.to_string().contains("never deleted")));
        }
        assert!(home.join("Downloads").exists());
        delete(&home.join("Downloads"), &home, None).expect("deleted");
        assert!(home.exists() && !home.join("Downloads").exists());
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_link_leaves_what_it_points_at() {
        let dir = tempfile::tempdir().expect("a folder");
        let (home, kept) = (dir.path().join("home"), dir.path().join("kept"));
        std::fs::create_dir_all(&home).expect("made");
        std::fs::create_dir_all(&kept).expect("made");
        std::os::unix::fs::symlink(&kept, home.join("link")).expect("linked");
        delete(&home.join("link"), &home, None).expect("deleted");
        assert!(kept.exists() && home.join("link").symlink_metadata().is_err());
    }
}
