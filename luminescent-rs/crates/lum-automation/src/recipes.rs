//! Ready-made workspaces to start from, as `.lumflow` files that come with the app.

use serde_json::Value;

#[derive(Debug)]
pub struct Recipe {
    pub id: &'static str,
    pub name: &'static str,
    /// One line on what it does.
    pub about: &'static str,
    file: &'static str,
}

pub const RECIPES: [Recipe; 5] = [
    Recipe {
        id: "break",
        name: "Break reminder",
        about: "A card every 50 minutes. Being away counts as a break.",
        file: include_str!("../recipes/break.lumflow"),
    },
    Recipe {
        id: "game",
        name: "Game mode when a game starts",
        about: "On with the game, off when it closes.",
        file: include_str!("../recipes/game.lumflow"),
    },
    Recipe {
        id: "slideshow",
        name: "Wallpaper slideshow",
        about: "A random picture from a folder every half hour.",
        file: include_str!("../recipes/slideshow.lumflow"),
    },
    Recipe {
        id: "battery",
        name: "Low battery warning",
        about: "A big warning under 20 %.",
        file: include_str!("../recipes/battery.lumflow"),
    },
    Recipe {
        id: "morning",
        name: "Morning set-up",
        about: "Opens your pages and sets the volume, at 9 or with a button.",
        file: include_str!("../recipes/morning.lumflow"),
    },
];

pub fn recipe(id: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.id == id)
}

impl Recipe {
    /// The workspace as an export holds it.
    pub fn flow(&self) -> Value {
        serde_json::from_str(self.file).expect("the recipes are part of the build and valid JSON")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{doc, spec};

    #[test]
    fn every_recipe_is_whole_and_wired_to_ports_that_exist() {
        for r in &RECIPES {
            let ws = doc::imported_workspace(&r.flow()).unwrap_or_default();
            assert_eq!((ws["name"].as_str(), doc::unknown_nodes(&ws)), (Some(r.name), 0));
            assert_eq!(ws["enabled"], false, "{}: switched off until you look at it", r.id);
            let spec_of =
                |id: &Value| doc::node_in(&ws, id.as_str()?).and_then(|n| spec::spec(doc::str_of(n, "type")));
            for n in r.flow()["nodes"].as_array().into_iter().flatten() {
                let spec = spec::spec(doc::str_of(n, "type")).expect("known");
                for key in n["fields"].as_object().into_iter().flat_map(|f| f.keys()) {
                    assert!(spec.field(key).is_some(), "{}: {} has no field {key}", r.id, spec.id);
                }
            }
            for w in ws["wires"].as_array().into_iter().flatten() {
                let (from, to) =
                    (spec_of(&w["src"][0]).expect("there"), spec_of(&w["dst"][0]).expect("there"));
                let (out, into) = (w["src"][1].as_str().unwrap_or(""), w["dst"][1].as_str().unwrap_or(""));
                assert!(from.outs.iter().any(|p| out == format!("out:{p}")), "{}: {out}", r.id);
                assert!(to.ins.iter().any(|p| into == format!("in:{p}")), "{}: {into}", r.id);
            }
        }
    }
}
