//! A box that shows what a script of yours prints: as text, as one big number, as a bar, or as JSON with an icon and a
//! colour, the way Waybar's modules are. The script runs when the overlay opens and every so often while its box is on screen.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use egui::{Align, Align2, Color32, Context, CursorIcon, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use lum_core::dashboard::TabView;
use lum_platform::{runner, script};
use serde_json::{Value, json};

use super::{Act, DashboardUi, base_id};
use crate::dialog::{self, Outcome};
use crate::fonts::Weight;
use crate::text::Text;
use crate::theme::{Tokens, Tone, colour};
use crate::widgets::{Button, Combo, SpinBox, TextInput};

const LIMIT: Duration = Duration::from_secs(5);
const SHOWS: [(&str, &str); 4] = [
    ("text", "Its text"),
    ("number", "One big number or word"),
    ("bar", "A bar from 0 to 100"),
    ("json", "JSON"),
];

/// `script` of a box, as the dashboard's file keeps it.
#[derive(Debug, Clone, PartialEq)]
struct Script {
    command: String,
    shows: String,
    /// Seconds; 0 is only when the overlay opens.
    every: f64,
    click: String,
    /// It came with someone else's dashboard and was not allowed yet.
    ask: bool,
}

impl Script {
    fn read(tab: &TabView<'_>) -> Script {
        let v = tab.0.get("script").cloned().unwrap_or_default();
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        Script {
            command: text("command"),
            shows: text("shows"),
            every: v["every"].as_f64().unwrap_or(30.0).clamp(0.0, 86_400.0),
            click: text("click"),
            ask: v["ask"].as_bool().unwrap_or(false),
        }
    }

    fn write(&self) -> Value {
        let mut v = json!({
            "command": self.command, "shows": self.shows, "every": self.every as i64, "click": self.click,
        });
        if self.ask {
            v["ask"] = json!(true);
        }
        v
    }
}

/// What there is to show.
#[derive(Debug, Clone, Default, PartialEq)]
struct Shown {
    text: String,
    sub: String,
    icon: String,
    colour: Option<Color32>,
    percent: Option<f32>,
    tip: String,
}

/// Colours for a terminal and the tags Waybar's modules use mean nothing here.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next_if_eq(&'[').is_some() {
                // up to the letter that ends it
                while chars.next().is_some_and(|c| !c.is_ascii_alphabetic()) {}
            }
        } else if c == '\t' {
            out.push_str("    ");
        } else if c == '\n' || !c.is_control() {
            out.push(c);
        }
    }
    while let Some(from) = out.find("<span").or_else(|| out.find("</span")) {
        let Some(len) = out[from..].find('>') else { break };
        out.replace_range(from..=from + len, "");
    }
    out.trim_end().to_owned()
}

fn percent_of(text: &str) -> Option<f32> {
    let number: String =
        text.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    number.parse::<f32>().ok().filter(|n| n.is_finite()).map(|n| n.clamp(0.0, 100.0))
}

fn read(shows: &str, printed: &str) -> Result<Shown, String> {
    match shows {
        "json" => {
            let line = printed.trim();
            // a module that goes on for ever prints one after the other; the last one counts
            let last = line.lines().next_back().unwrap_or_default();
            let v: Value = serde_json::from_str(line)
                .or_else(|_| serde_json::from_str(last))
                .map_err(|_| "What it printed is not JSON.".to_owned())?;
            let text = |k: &str| match &v[k] {
                Value::String(s) => plain(s),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            let percent = v["percent"].as_f64().or_else(|| v["percentage"].as_f64());
            Ok(Shown {
                text: text("text"),
                sub: text("sub"),
                icon: text("icon"),
                colour: v["colour"]
                    .as_str()
                    .or(v["color"].as_str())
                    .and_then(lum_theme::Rgb::parse)
                    .map(colour),
                percent: percent.map(|p| p.clamp(0.0, 100.0) as f32),
                tip: text("tooltip"),
            })
        }
        "bar" => {
            let text = plain(printed);
            let percent = percent_of(&text).ok_or("It has to print a number from 0 to 100.")?;
            Ok(Shown { text: format!("{percent:.0}%"), percent: Some(percent), ..Shown::default() })
        }
        "number" => {
            let text = plain(printed);
            let mut lines = text.trim_start().lines();
            let first = lines.next().unwrap_or_default().to_owned();
            let sub = lines.next().unwrap_or_default().to_owned();
            Ok(Shown { text: first, sub, ..Shown::default() })
        }
        _ => Ok(Shown { text: plain(printed), ..Shown::default() }),
    }
}

#[derive(Debug, Default)]
struct Run {
    script: Option<Script>,
    /// When it was started last; `None` runs it now.
    at: Option<f64>,
    answer: Option<mpsc::Receiver<Result<Shown, String>>>,
    shown: Option<Result<Shown, String>>,
}

/// Every script box that was on screen, by the box's id.
#[derive(Debug, Default)]
pub(super) struct Scripts(HashMap<String, Run>);

impl Scripts {
    /// The overlay opened: they all run again. What they showed stays until the new answer is there.
    pub(super) fn opened(&mut self) {
        for run in self.0.values_mut() {
            run.at = None;
        }
    }

    /// Starts it when it is time, and gives back what to show.
    fn follow(&mut self, ctx: &Context, id: &str, script: &Script) -> Option<&Result<Shown, String>> {
        let run = self.0.entry(id.to_owned()).or_default();
        if run.script.as_ref() != Some(script) {
            *run = Run { script: Some(script.clone()), ..Run::default() };
        }
        if let Some(answer) = &run.answer
            && let Ok(shown) = answer.try_recv()
        {
            run.shown = Some(shown);
            run.answer = None;
        }
        let now = ctx.input(|i| i.time);
        let due = run.at.is_none_or(|at| script.every > 0.0 && now - at >= script.every);
        // one that takes longer than its turn is not started twice
        if due && run.answer.is_none() {
            run.at = Some(now);
            let (tx, rx) = mpsc::channel();
            run.answer = Some(rx);
            let (ctx, script) = (ctx.clone(), script.clone());
            let work = move || {
                let shown = script::output(&script.command, LIMIT).and_then(|out| read(&script.shows, &out));
                let _ = tx.send(shown);
                ctx.request_repaint();
            };
            if let Err(e) = std::thread::Builder::new().name("script-box".into()).spawn(work) {
                run.shown = Some(Err(format!("It could not start: {e}")));
            }
        }
        if script.every > 0.0 {
            let left = script.every - (now - run.at.unwrap_or(now));
            ctx.request_repaint_after(Duration::from_secs_f64(left.max(0.05)));
        }
        run.shown.as_ref()
    }
}

/// The window that sets a script box up.
#[derive(Debug)]
pub(super) struct ScriptDialog {
    id: String,
    title: String,
    script: Script,
    shows: usize,
    every: f64,
}

impl ScriptDialog {
    pub(super) fn new(tab: &TabView<'_>) -> ScriptDialog {
        let script = Script::read(tab);
        let shows = SHOWS.iter().position(|(k, _)| *k == script.shows).unwrap_or(0);
        ScriptDialog {
            id: tab.id().to_owned(),
            title: tab.title().to_owned(),
            every: script.every,
            shows,
            script,
        }
    }

    fn show(&mut self, ctx: &Context) -> Outcome {
        let mut outcome = Outcome::Open;
        let id = base_id().with("script-dialog");
        let (_, closed) = dialog::rounded(ctx, id, "Output of a script", 520.0, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let label = |ui: &mut Ui, text: &str| {
                ui.add(Text::new(text).px(12.5));
            };
            label(ui, "Name");
            ui.add(TextInput::new(&mut self.title).hint("What the box is called").name("Name"));
            label(ui, "Command");
            let hint = "~/scripts/weather.sh  \u{b7}  uptime -p  \u{b7}  checkupdates | wc -l";
            ui.add(TextInput::new(&mut self.script.command).hint(hint).mono().name("Command"));
            label(ui, "Shows");
            let names = SHOWS.map(|(_, name)| name);
            ui.add(Combo::new(id.with("shows"), &mut self.shows, &names).width(260.0));
            if SHOWS[self.shows].0 == "json" {
                let help = "{\"text\": \"21\u{b0}\", \"sub\": \"Sunny\", \"icon\": \"\u{2600}\", \"colour\": \"#ffcc00\", \"percent\": 60}. Each of them can be left out. What a Waybar module prints works too.";
                ui.add(Text::new(help).px(11.5).tone(Tone::Help).wrap());
            }
            label(ui, "Every so many seconds (0: only when the overlay opens)");
            ui.add(SpinBox::new(&mut self.every, 0.0..=86_400.0).width(130.0).name("Every so many seconds"));
            label(ui, "A click runs");
            ui.add(TextInput::new(&mut self.script.click).hint("Optional").mono().name("A click runs"));
            let help = "It only runs while its box is on screen, and is stopped after 5 seconds.";
            ui.add(Text::new(help).px(11.5).tone(Tone::Help).wrap());
            ui.add_space(4.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(Button::primary("Save")).clicked() {
                    outcome = Outcome::Accepted(String::new());
                }
                if ui.add(Button::ghost("Cancel")).clicked() {
                    outcome = Outcome::Cancelled;
                }
            });
            if dialog::enter_saves(ui.ctx()) {
                outcome = Outcome::Accepted(String::new());
            }
        });
        if closed { Outcome::Cancelled } else { outcome }
    }
}

impl DashboardUi {
    pub(super) fn script_dialog(&mut self, ctx: &Context) {
        let Some(mut asked) = self.script_dialog.take() else { return };
        match asked.show(ctx) {
            Outcome::Open => self.script_dialog = Some(asked),
            Outcome::Cancelled => {}
            Outcome::Accepted(_) => {
                let mut script = asked.script;
                script.shows = SHOWS[asked.shows].0.to_owned();
                script.every = asked.every;
                script.command = script.command.trim().to_owned();
                script.click = script.click.trim().to_owned();
                // whoever saves it has seen the command
                script.ask = false;
                let mut changes = vec![("script", script.write())];
                if !asked.title.trim().is_empty() {
                    changes.push(("title", json!(asked.title.trim())));
                }
                self.acts.push(Act::Geometry(asked.id, changes));
            }
        }
    }

    pub(super) fn script_box(&mut self, ui: &mut Ui, tab: &TabView<'_>, rect: Rect, tokens: &Tokens) {
        let script = Script::read(tab);
        if script.command.is_empty() {
            ui.add(Text::new("What a script of yours prints").px(12.5).tone(Tone::Muted));
            if ui.add(Button::new("Choose the script\u{2026}")).clicked() {
                self.script_dialog = Some(ScriptDialog::new(tab));
            }
            return;
        }
        if script.ask {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add(
                Text::new("This box came with a dashboard and wants to run:")
                    .px(12.0)
                    .tone(Tone::Muted)
                    .elide(),
            );
            let both = [script.command.as_str(), script.click.as_str()];
            let both = both.into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join("  \u{b7}  ");
            let line = ui.add(Text::new(&both).px(12.0).mono().elide());
            line.on_hover_text(&both);
            if ui.add(Button::new("Look at it\u{2026}")).clicked() {
                self.script_dialog = Some(ScriptDialog::new(tab));
            }
            return;
        }
        let tip = match self.scripts.follow(ui.ctx(), tab.id(), &script) {
            None => {
                ui.add(Text::new("Running\u{2026}").px(12.5).tone(Tone::Muted));
                String::new()
            }
            Some(Err(e)) => {
                ui.add(Text::new(e).px(12.0).tone(Tone::Danger).wrap());
                script.command.clone()
            }
            Some(Ok(shown)) => {
                paint(ui, rect, shown, &script.shows, tokens);
                shown.tip.clone()
            }
        };
        if script.click.is_empty() && tip.is_empty() {
            return;
        }
        let response = ui.interact(rect, ui.scope_id().with(("script", tab.id())), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tab.title()));
        let response = if tip.is_empty() { response } else { response.on_hover_text(tip) };
        if !script.click.is_empty() && response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let line = script.click.clone();
            std::thread::spawn(move || {
                if let Err(e) = runner::run_shell(&line) {
                    tracing::warn!("a script box's click failed: {e}");
                }
            });
            // what it changed shows soon after
            if let Some(run) = self.scripts.0.get_mut(tab.id()) {
                let soon = ui.input(|i| i.time) - script.every.max(1.0) + 0.5;
                run.at = if script.every > 0.0 { Some(soon) } else { None };
            }
        }
    }
}

fn paint(ui: &mut Ui, rect: Rect, shown: &Shown, shows: &str, tokens: &Tokens) {
    let ink = shown.colour.unwrap_or(tokens.p.text_primary);
    if shows == "text" || shows.is_empty() {
        // no more than there is room for: a script can print thousands of lines
        let room = (rect.height() / 15.0).ceil().max(1.0) as usize;
        let text = shown.text.lines().take(room).collect::<Vec<_>>().join("\n");
        ui.add(Text::new(text).px(12.0).mono().colour(ink));
        return;
    }
    let mut rect = rect;
    if let Some(percent) = shown.percent {
        let bar = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 8.0), pos2(rect.max.x, rect.max.y - 2.0));
        let fill = shown.colour.unwrap_or(tokens.p.primary);
        ui.painter().rect_filled(bar, 3.0, tokens.p.border);
        let to = bar.min.x + bar.width() * percent / 100.0;
        ui.painter().rect_filled(Rect::from_min_max(bar.min, pos2(to, bar.max.y)), 3.0, fill);
        rect.max.y = bar.min.y - 4.0;
    }
    if !shown.icon.is_empty() {
        let side = rect.height().min(44.0);
        let icon = Rect::from_min_size(pos2(rect.min.x, rect.center().y - side / 2.0), vec2(side, side));
        let font = tokens.font(side * 0.7, Weight::Regular, false);
        ui.painter().text(icon.center(), Align2::CENTER_CENTER, &shown.icon, font, ink);
        rect.min.x = icon.max.x + 8.0;
    }
    let mut room = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    room.spacing_mut().item_spacing.y = 0.0;
    let sub = if shown.sub.is_empty() { 0.0 } else { 16.0 };
    let px = ((rect.height() - sub) * 0.72).clamp(12.0, 64.0);
    // as big as fits across, too
    let wide = room.painter().layout_job(Text::new(&shown.text).px(px).medium().job(tokens)).size().x;
    let px = if wide > rect.width() { (px * rect.width() / wide).max(11.0) } else { px };
    room.add(Text::new(&shown.text).px(px).medium().colour(ink).elide());
    if !shown.sub.is_empty() {
        room.add(Text::new(&shown.sub).px(12.0).tone(Tone::Muted).elide());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_script_prints_is_read_each_way() {
        let text = |shows: &str, printed: &str| read(shows, printed).map(|s| s.text);
        assert_eq!(text("text", "\u{1b}[31mred\u{1b}[0m\n\tx\n\n").as_deref(), Ok("red\n    x"));
        assert_eq!(text("number", "\n42 updates\n").as_deref(), Ok("42 updates"));
        assert_eq!(read("bar", "173.2 %\n").map(|s| s.percent), Ok(Some(100.0)));
        assert!(read("bar", "none").is_err());
        let waybar = r##"{"text": "<span color='#fff'>21</span>", "percentage": 40, "color": "#ff0000", "tooltip": "a"}"##;
        let shown = read("json", waybar).expect("read");
        assert_eq!((shown.text.as_str(), shown.percent, shown.tip.as_str()), ("21", Some(40.0), "a"));
        assert_eq!(shown.colour, Some(Color32::from_rgb(255, 0, 0)));
        assert_eq!(read("json", "{\"text\": 1}\n{\"text\": 2}").map(|s| s.text).as_deref(), Ok("2"));
        assert!(read("json", "oops").is_err());
    }
}
