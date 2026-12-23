//! The terminal with this theme: where its colours come from, the colours, how see-through it is, and what fish
//! shows when a terminal opens (the text, a picture and the info box).

use egui::{Id, Ui};
use lum_desktop::terminal::{DEFAULT_INFO, INFO_MODULES, IncludeState, Scheme, TerminalTheme};
use lum_theme::Rgb;
use serde_json::{Map, Value, json};

use super::super::pages::{card, head};
use super::super::tools::{Scope as ToolScope, Tool};
use super::super::{EditorOut, ThemeEditor};
use super::table::{TERM_GROUPS, info_name, slot_names, term_from_caelestia, term_label};
use super::{Kind, heading, note, put, row_label, set_row};
use crate::picker::{ColourDialog, Picked, swatch};
use crate::text::label;
use crate::theme::Tone;
use crate::themes::{EditorAsk, Env};
use crate::widgets::{Button, Checkbox, Combo, IconButton, SpinBox, TextArea, TextInput, tip};

const LOGO_KEYS: [&str; 6] =
    ["logo", "logo_width", "logo_height", "logo_padding", "logo_padding_top", "logo_position"];
const POSITIONS: [(&str, &str); 4] = [
    ("left", "Left of the info"),
    ("top", "Above the info"),
    ("right", "Right of the info"),
    ("auto", "Left, or above when narrow (fastfetch decides)"),
];
const INFO: [(&str, &str); 3] = [
    ("own", "Your own fastfetch setup"),
    ("luminescent", "Luminescent's (pick the lines below)"),
    ("none", "None"),
];
const NARROW: [(&str, &str); 3] = [
    ("hide", "leave the picture out"),
    ("top", "put a smaller picture above"),
    ("text", "show only the text"),
];

/// A choice from a list by key, with its index.
fn index_of(list: &[(&str, &str)], key: &str) -> usize {
    list.iter().position(|(k, _)| *k == key).unwrap_or(0)
}

impl ThemeEditor {
    /// The terminal colours the theme gives: its own on top of the ones worked out from its colours.
    pub(in crate::themes::editor) fn term_values(&self) -> lum_theme::tones::Colours {
        let theme = TerminalTheme::clean(self.t.0.get("terminal"));
        let s = Scheme::of(&self.palette(), &theme);
        lum_desktop::terminal::NAMES.iter().map(|k| ((*k).to_owned(), s.get(k).to_uppercase())).collect()
    }

    /// What the terminal colours would be from the theme's own colours alone.
    fn term_base(&self) -> Scheme {
        Scheme::of(&self.palette(), &TerminalTheme::default())
    }

    pub(super) fn terminal(
        &mut self,
        ui: &mut Ui,
        picker: &mut ColourDialog,
        env: &Env<'_>,
        out: &mut EditorOut,
    ) {
        head(
            ui,
            "Terminal",
            "Your terminal with this theme: its colours, how see-through it is, and what fish shows when a terminal opens (the text, a picture and the info box).",
        );
        if !cfg!(windows) {
            self.terminal_status(ui, env);
        }
        self.terminal_colours(ui, picker);
        let term = self.part(&["terminal"]);
        let mut changes: Vec<(&str, Value)> = Vec::new();
        card(ui, "WINDOW", "", |ui| {
            if let Some(v) = set_row(
                ui,
                "How solid the background is (kitty)",
                Kind::Percent { lo: 0.1 },
                term.get("opacity"),
                Some(&json!(1.0)),
                "",
                "terminal/opacity",
                &mut out.files,
            ) {
                changes.push(("opacity", v));
            }
        });
        self.startup_picture(ui, &term, &mut changes, out);
        self.greeting_card(ui, &term, env, &mut changes);
        if !changes.is_empty() {
            self.edit_part(&["terminal"], |d| {
                for (k, v) in changes {
                    put(d, k, v);
                }
            });
        }
    }

    fn terminal_status(&mut self, ui: &mut Ui, env: &Env<'_>) {
        let own = env.desktop.own_terminal;
        let Some(now) = env.now else { return };
        card(ui, "WHERE YOUR TERMINAL GETS ITS COLOURS", "", |ui| {
            let line = |ui: &mut Ui, mark: &str, text: &str, button: Option<&str>| -> bool {
                let mut clicked = false;
                ui.horizontal(|ui| {
                    let tone = if mark == "✓" { Tone::Accent } else { Tone::Secondary };
                    ui.add_sized([18.0, 18.0], label(mark).px(13.0).semibold().tone(tone));
                    let room = (ui.available_width() - if button.is_some() { 140.0 } else { 0.0 }).max(120.0);
                    ui.scope(|ui| {
                        ui.set_width(room);
                        ui.add(label(text).px(11.5).wrap());
                    });
                    if let Some(b) = button {
                        clicked = ui.add(Button::new(b)).clicked();
                    }
                });
                clicked
            };
            if own {
                line(ui, "✓", "Your own terminals follow the theme (Settings → Overlay & Interface).", None);
            } else if line(
                ui,
                "✕",
                "Only the terminals Luminescent opens get these colours. Your own kitty windows keep theirs until \"your own terminal follows the theme\" is on.",
                Some("Make them follow"),
            ) {
                self.asks.push(EditorAsk::Setting("ui.own_terminal".into(), json!(true)));
            }
            if now.kitty_installed && now.kitty_include == IncludeState::Broken {
                let fix = if own { Some("Put it right") } else { None };
                if line(
                    ui,
                    "⚠",
                    "kitty.conf has an include line with a typo (luminescent-theme.con instead of .conf), so kitty never loads the colours. Luminescent can put it right; a copy of kitty.conf is kept first.",
                    fix,
                ) {
                    self.asks.push(EditorAsk::LinkOwnTerminal);
                }
            } else if now.kitty_installed && own && now.kitty_include == IncludeState::Ok {
                line(
                    ui,
                    "✓",
                    "kitty.conf includes luminescent-theme.conf, so new kitty windows load the colours.",
                    None,
                );
            }
            if now.fish_loads_caelestia {
                let then = if own {
                    "Luminescent puts this theme's colours in that file too, and sends them to the terminals that are already open."
                } else {
                    "So right now Caelestia's colours win; turn the option on and Luminescent's go there too."
                };
                line(
                    ui,
                    "ℹ",
                    &format!(
                        "Every new fish shell loads Caelestia's terminal colours on top (your config.fish prints ~/.local/state/caelestia/sequences.txt). {then}"
                    ),
                    None,
                );
            }
            line(
                ui,
                "ℹ",
                "Open terminals change as soon as you save. How see-through kitty is changes in new windows.",
                None,
            );
        });
    }

    fn terminal_colours(&mut self, ui: &mut Ui, picker: &mut ColourDialog) {
        let own = self.part(&["terminal", "colours"]);
        let base = self.term_base();
        let mut clear: Option<String> = None;
        let mut bulk: Option<(Map<String, Value>, &str)> = None;
        let mut tool: Option<Tool> = None;
        card(ui, "COLOURS", "Left on Theme, a colour is worked out from the theme's own colours.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for t in [Tool::Main, Tool::Harmony, Tool::Adjust, Tool::Follow, Tool::Flip] {
                    let (text, about) = t.entry();
                    if tip(ui.add(Button::ghost(text)), about).clicked() {
                        tool = Some(t);
                    }
                }
            });
            for (gid, title, names) in TERM_GROUPS {
                heading(ui, &title.to_uppercase());
                if gid == "extra" {
                    note(ui, "Fish greetings and fastfetch boxes often use these (Caelestia's does).");
                }
                egui::Grid::new(("theme-editor-term", gid)).num_columns(6).spacing([10.0, 4.0]).show(
                    ui,
                    |ui| {
                        for (i, name) in names.iter().enumerate() {
                            let text = term_label(name);
                            let set = own.get(*name).and_then(Value::as_str).and_then(Rgb::parse_strict);
                            crate::widgets::label_column(ui, 124.0, label(text.clone()).px(12.0));
                            let title = format!("Terminal: {text}");
                            let response =
                                swatch(ui, set.map(Picked::Colour).as_ref(), "Theme", 110.0, &title);
                            let response = tip(response, format!("Theme: {}", base.get(name)));
                            if response.clicked() {
                                let start = set.or_else(|| Rgb::parse(base.get(name))).unwrap_or(Rgb::BLACK);
                                self.pick_optional(
                                    picker,
                                    format!("editor:term:{name}"),
                                    &title,
                                    Picked::Colour(start),
                                    set.is_some(),
                                );
                            }
                            let back = IconButton::close()
                                .size(22.0)
                                .font_px(10.0)
                                .ghost()
                                .tooltip("Back to the theme's");
                            if ui.add(back).clicked() {
                                clear = Some((*name).to_owned());
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    },
                );
            }
            ui.horizontal(|ui| {
                let all = Button::ghost("All from the theme");
                if tip(ui.add(all), "Forget every terminal colour set here").clicked() {
                    bulk = Some((
                        own.keys().map(|k| (k.clone(), Value::Null)).collect(),
                        "Terminal colours from the theme",
                    ));
                }
                let cael = self.cael_values();
                if !cael.is_empty() {
                    let same = Button::ghost("Same as Caelestia's");
                    if tip(ui.add(same), "Take the terminal colours this theme gives Caelestia").clicked() {
                        let from: Map<String, Value> =
                            term_from_caelestia(&cael).into_iter().map(|(k, v)| (k, json!(v))).collect();
                        bulk = Some((from, "Terminal colours from Caelestia"));
                    }
                }
            });
        });
        if let Some(name) = clear {
            let changes = Map::from_iter([(name.clone(), Value::Null)]);
            self.apply_bulk_in("term", changes, &term_label(&name));
        }
        if let Some((changes, text)) = bulk {
            self.apply_bulk_in("term", changes, text);
        }
        if let Some(t) = tool {
            self.open_scoped_tool(ToolScope::Term, t);
        }
    }

    fn startup_picture(
        &mut self,
        ui: &mut Ui,
        term: &Map<String, Value>,
        changes: &mut Vec<(&'static str, Value)>,
        out: &mut EditorOut,
    ) {
        let mut forget = false;
        card(
            ui,
            "START-UP PICTURE",
            "fastfetch shows it when a terminal opens. Only its logo setting is changed in your fastfetch config (a copy goes to data/terminal-backups first).",
            |ui| {
                if let Some(v) = set_row(
                    ui,
                    "Picture",
                    Kind::Image,
                    term.get("logo"),
                    None::<&Value>,
                    "",
                    "terminal/logo",
                    &mut out.files,
                ) {
                    if v.is_null() {
                        forget = true;
                    } else {
                        if !term.contains_key("logo_width") {
                            changes.push(("logo_width", json!(30)));
                        }
                        changes.push(("logo", v));
                    }
                }
                let has_logo = term.get("logo").and_then(Value::as_str).is_some();
                ui.add_enabled_ui(has_logo, |ui| {
                    for (key, text, lo, hi, default) in [
                        ("logo_width", "Width (columns)", 4.0, 120.0, 30.0),
                        ("logo_height", "Height (rows, 0 = keep its shape)", 0.0, 60.0, 0.0),
                        ("logo_padding", "Space either side", 0.0, 12.0, 2.0),
                        ("logo_padding_top", "Space above", 0.0, 12.0, 0.0),
                    ] {
                        ui.horizontal(|ui| {
                            let mut v = term.get(key).and_then(Value::as_f64).unwrap_or(default);
                            let room = (ui.available_width() - 110.0).max(120.0);
                            crate::widgets::label_column(ui, room, label(text).px(12.0));
                            if ui.add(SpinBox::new(&mut v, lo..=hi).width(96.0).name(text)).changed() {
                                changes.push((key, json!(v as i64)));
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        row_label(ui, "Where it goes");
                        let mut at = index_of(
                            &POSITIONS,
                            term.get("logo_position").and_then(Value::as_str).unwrap_or("left"),
                        );
                        let names: Vec<&str> = POSITIONS.iter().map(|p| p.1).collect();
                        if ui
                            .add(
                                Combo::new(Id::unique("theme-editor-logo-position"), &mut at, &names)
                                    .width(300.0),
                            )
                            .changed()
                        {
                            changes.push(("logo_position", json!(POSITIONS[at].0)));
                        }
                    });
                });
            },
        );
        if forget {
            for k in LOGO_KEYS {
                changes.push((k, Value::Null));
            }
        }
    }

    fn greeting_card(
        &mut self,
        ui: &mut Ui,
        term: &Map<String, Value>,
        env: &Env<'_>,
        changes: &mut Vec<(&'static str, Value)>,
    ) {
        let g = term.get("greeting").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut greeting = g.clone();
        let narrow = term.get("narrow").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut new_narrow = narrow.clone();
        card(
            ui,
            "WHEN A TERMINAL OPENS (FISH)",
            "Luminescent runs the start-up for fish: your text, then fastfetch, made smaller when the terminal is narrow so nothing wraps. Your own fish_greeting file is not changed; Luminescent adds conf.d/luminescent-greeting.fish, which takes its place while this is on.",
            |ui| {
                let mut on = g.get("on").and_then(Value::as_bool).unwrap_or(false);
                if ui.add(Checkbox::new(&mut on, "Luminescent runs the start-up with this theme")).changed() {
                    greeting.insert("on".into(), json!(on));
                    if on && !greeting.contains_key("text") {
                        let (text, args) = env.now.map(|n| n.own_greeting.clone()).unwrap_or_default();
                        greeting.insert("text".into(), json!(text));
                        greeting.insert("args".into(), json!(args));
                    }
                }
                ui.add_enabled_ui(on, |ui| {
                    row_label(ui, "Text at the top (leave empty for none)");
                    let mut text =
                        greeting.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
                    if ui.add(TextArea::new(&mut text).rows(6).mono().name("Text at the top")).changed() {
                        greeting.insert("text".into(), json!(text));
                    }
                    ui.horizontal(|ui| {
                        let take = Button::ghost("Take my current greeting's text");
                        if tip(ui.add(take), "The echo lines of ~/.config/fish/functions/fish_greeting.fish")
                            .clicked()
                            && let Some(now) = env.now
                        {
                            greeting.insert("text".into(), json!(now.own_greeting.0));
                        }
                        row_label(ui, "Its colour");
                        let slots = slot_names();
                        let names: Vec<&str> = slots.iter().map(|s| s.1.as_str()).collect();
                        let key = greeting.get("colour").and_then(Value::as_str).unwrap_or("colour16");
                        let mut at = slots.iter().position(|s| s.0 == key).unwrap_or(0);
                        if ui
                            .add(
                                Combo::new(Id::unique("theme-editor-greeting-colour"), &mut at, &names)
                                    .width(170.0),
                            )
                            .changed()
                        {
                            greeting.insert("colour".into(), json!(slots[at].0));
                        }
                    });
                    let info = greeting.get("info").and_then(Value::as_str).unwrap_or("own").to_owned();
                    ui.horizontal(|ui| {
                        row_label(ui, "Info box");
                        let mut at = index_of(&INFO, &info);
                        let names: Vec<&str> = INFO.iter().map(|p| p.1).collect();
                        if ui
                            .add(Combo::new(Id::unique("theme-editor-info"), &mut at, &names).width(280.0))
                            .changed()
                        {
                            greeting.insert("info".into(), json!(INFO[at].0));
                            if INFO[at].0 == "luminescent"
                                && greeting
                                    .get("lines")
                                    .is_none_or(|l| l.as_array().is_none_or(Vec::is_empty))
                            {
                                greeting.insert("lines".into(), Value::Array(default_lines()));
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        row_label(ui, "Extra fastfetch options");
                        let mut args =
                            greeting.get("args").and_then(Value::as_str).unwrap_or_default().to_owned();
                        ui.add_enabled_ui(info != "none", |ui| {
                            let input = TextInput::new(&mut args)
                                .hint("e.g. --key-padding-left 5")
                                .width(260.0)
                                .name("Extra fastfetch options");
                            if ui.add(input).changed() {
                                greeting.insert("args".into(), json!(args.trim()));
                            }
                        });
                    });
                    heading(ui, "NARROW TERMINALS");
                    ui.horizontal(|ui| {
                        row_label(ui, "When it is narrower than");
                        let mut below = narrow.get("below").and_then(Value::as_f64).unwrap_or(90.0);
                        let mut then =
                            index_of(&NARROW, narrow.get("then").and_then(Value::as_str).unwrap_or("hide"));
                        let names: Vec<&str> = NARROW.iter().map(|p| p.1).collect();
                        let a = ui
                            .add(
                                SpinBox::new(&mut below, 20.0..=300.0)
                                    .suffix(" columns")
                                    .width(130.0)
                                    .name("Narrower than"),
                            )
                            .changed();
                        let b = ui
                            .add(
                                Combo::new(Id::unique("theme-editor-narrow"), &mut then, &names).width(220.0),
                            )
                            .changed();
                        if a || b {
                            new_narrow = Map::from_iter([
                                ("below".to_owned(), json!(below as i64)),
                                ("then".to_owned(), json!(NARROW[then].0)),
                            ]);
                        }
                    });
                    note(
                        ui,
                        "Four terminals side by side on a 1920 px screen are about 45 to 60 columns each.",
                    );
                    if info == "luminescent" {
                        self.info_lines(ui, &mut greeting);
                    }
                });
            },
        );
        if greeting != g {
            changes.push(("greeting", Value::Object(greeting)));
        }
        if new_narrow != narrow {
            changes.push(("narrow", Value::Object(new_narrow)));
        }
    }

    /// Luminescent's own info lines: which, their labels and colours.
    fn info_lines(&mut self, ui: &mut Ui, greeting: &mut Map<String, Value>) {
        heading(ui, "INFO LINES");
        ui.horizontal(|ui| {
            row_label(ui, "Style");
            let styles = [("box", "A box down the side"), ("plain", "Plain lines")];
            let mut at = index_of(&styles, greeting.get("style").and_then(Value::as_str).unwrap_or("box"));
            let names: Vec<&str> = styles.iter().map(|s| s.1).collect();
            if ui
                .add(Combo::new(Id::unique("theme-editor-info-style"), &mut at, &names).width(200.0))
                .changed()
            {
                greeting.insert("style".into(), json!(styles[at].0));
            }
        });
        let lines = greeting.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut have: Vec<Map<String, Value>> =
            lines.iter().filter_map(Value::as_object).filter(|l| l.contains_key("type")).cloned().collect();
        if have.is_empty() {
            have = default_lines().into_iter().filter_map(|v| v.as_object().cloned()).collect();
        }
        let type_of =
            |l: &Map<String, Value>| l.get("type").and_then(Value::as_str).unwrap_or_default().to_owned();
        let mut order: Vec<String> = have.iter().map(type_of).collect();
        order.extend(
            INFO_MODULES
                .iter()
                .map(|(t, _)| (*t).to_owned())
                .filter(|t| !have.iter().any(|l| type_of(l) == *t)),
        );
        let slots = slot_names();
        let slot_texts: Vec<&str> = slots.iter().map(|s| s.1.as_str()).collect();
        let mut rows: Vec<(String, bool, String, String)> = Vec::new();
        let mut changed = false;
        egui::Grid::new("theme-editor-info-lines").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
            for t in &order {
                let line = have.iter().find(|l| type_of(l) == *t);
                let default_label = INFO_MODULES.iter().find(|m| m.0 == t).map_or("", |m| m.1);
                let mut tick = line.is_some();
                let mut text = line
                    .and_then(|l| l.get("label"))
                    .and_then(Value::as_str)
                    .unwrap_or(default_label)
                    .to_owned();
                let colour = line.and_then(|l| l.get("colour")).and_then(Value::as_str).unwrap_or("colour16");
                let mut at = slots.iter().position(|s| s.0 == colour).unwrap_or(0);
                changed |= ui.add(Checkbox::new(&mut tick, info_name(t))).changed();
                changed |=
                    ui.add(TextInput::new(&mut text).hint("label").width(110.0).name("label")).changed();
                changed |= ui
                    .add(
                        Combo::new(
                            Id::unique(("theme-editor-info-colour", t.as_str())),
                            &mut at,
                            &slot_texts,
                        )
                        .width(170.0),
                    )
                    .changed();
                ui.end_row();
                rows.push((t.clone(), tick, text, slots[at].0.to_owned()));
            }
        });
        if changed {
            let lines: Vec<Value> = rows
                .into_iter()
                .filter(|r| r.1)
                .map(|(t, _, text, colour)| json!({"type": t, "label": text, "colour": colour}))
                .collect();
            greeting.insert("lines".into(), Value::Array(lines));
        }
    }

    pub(in crate::themes::editor) fn set_term_colour(&mut self, name: &str, value: Option<Rgb>) {
        let mut changes = Map::new();
        changes.insert(name.to_owned(), value.map_or(Value::Null, |c| json!(c.hex())));
        self.edit_desktop_colours("term", changes, &term_label(name));
    }
}

fn default_lines() -> Vec<Value> {
    DEFAULT_INFO
        .iter()
        .map(|t| {
            let text = INFO_MODULES.iter().find(|m| m.0 == *t).map_or("", |m| m.1);
            json!({"type": t, "label": text, "colour": "colour16"})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_lines_are_the_python_ones() {
        let lines = default_lines();
        assert_eq!(lines.len(), DEFAULT_INFO.len());
        assert_eq!(lines[0], json!({"type": "os", "label": "distro", "colour": "colour16"}));
        assert_eq!(index_of(&POSITIONS, "top"), 1);
    }
}
