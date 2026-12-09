#![cfg(unix)]

use lum_desktop::borders::Borders;
use lum_hypr::fake::FakeHyprland;
use serde_json::json;

fn sent_lua(fake: &FakeHyprland) -> Vec<String> {
    fake.sent().into_iter().filter(|c| c.starts_with("eval hl.config")).collect()
}

fn fake() -> FakeHyprland {
    let fake = FakeHyprland::start();
    fake.answer(|c| {
        if c.starts_with("j/getoption general:col.active_border") {
            Some(r#"{"option": "general:col.active_border", "gradient": "ff33ccff ff00ff99 45deg"}"#.into())
        } else if c.starts_with("j/getoption general:col.inactive_border") {
            Some(r#"{"option": "general:col.inactive_border", "gradient": "ff595959"}"#.into())
        } else if c.starts_with("eval") {
            Some("ok".into())
        } else {
            None
        }
    });
    fake
}

#[test]
fn a_theme_sets_its_borders_and_the_next_one_without_puts_the_old_ones_back() {
    let fake = fake();
    let borders = Borders::default();
    let theme = json!({"active": "#FF0000", "active2": "#0000FF", "angle": 90, "inactive": "#222222"});
    borders.set(&fake.hypr(), theme.as_object()).expect("applied");
    assert_eq!(
        sent_lua(&fake),
        [
            r##"eval hl.config({ general = { col = { active_border = { colors = { "rgba(ff0000ff)", "rgba(0000ffff)" }, angle = 90 }, inactive_border = { colors = { "rgba(222222ff)" }, angle = 0 } } } })"##
        ]
    );
    fake.clear();
    borders.set(&fake.hypr(), None).expect("put back");
    assert_eq!(
        sent_lua(&fake),
        [
            r##"eval hl.config({ general = { col = { active_border = { colors = { "rgba(33ccffff)", "rgba(00ff99ff)" }, angle = 45 }, inactive_border = { colors = { "rgba(595959ff)" }, angle = 0 } } } })"##
        ]
    );
    // nothing remembered, nothing to put back
    fake.clear();
    borders.set(&fake.hypr(), None).expect("nothing to do");
    assert!(sent_lua(&fake).is_empty());
}

#[test]
fn the_first_old_value_is_kept_through_several_themes_and_a_reload_forgets_it() {
    let fake = fake();
    let borders = Borders::default();
    let one = json!({"active": "#111111"});
    let two = json!({"active": "#222222"});
    borders.set(&fake.hypr(), one.as_object()).expect("one");
    borders.set(&fake.hypr(), two.as_object()).expect("two");
    let reads = fake.sent().iter().filter(|c| c.starts_with("j/getoption general:col.active_border")).count();
    assert_eq!(reads, 1, "the config's own colour is read once");
    borders.forget();
    fake.clear();
    borders.set(&fake.hypr(), None).expect("nothing remembered");
    assert!(sent_lua(&fake).is_empty());
}
