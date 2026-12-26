//! Whether a theme's texts can be read on what they are drawn on, and putting one right that can not.

use crate::colour::Rgb;
use crate::gradient::Gradient;
use crate::palette::{Palette, Role};
use crate::theme::RoleValue;
use crate::tones::{READABLE, contrast, ensure_contrast, readable_on};

/// Muted text is allowed to stand back: what WCAG asks of large text.
const MUTED: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Check {
    /// The worst contrast it has anywhere, 1 to 21.
    pub ratio: f64,
    pub least: f64,
    /// "on cards and the background"
    pub on: &'static str,
}

impl Check {
    pub fn reads(&self) -> bool {
        self.ratio >= self.least
    }
}

/// What a text role is drawn on, how much it has to stand out, and what that is called. `None` for other roles.
fn needs(role: Role) -> Option<(&'static [Role], f64, &'static str)> {
    const PAGE: &[Role] = &[Role::BgBase, Role::BgCard];
    const ON: &str = "on the background and on cards";
    match role {
        Role::TextPrimary | Role::TextSecondary | Role::PrimaryText => Some((PAGE, READABLE, ON)),
        Role::TextMuted => Some((PAGE, MUTED, ON)),
        // buttons have large, heavy words
        Role::OnPrimary => Some((&[Role::Primary, Role::PrimaryHover], MUTED, "on the accent")),
        _ => None,
    }
}

/// Every colour a role shows: its own, or all stops of its gradient.
fn stops(palette: &Palette, role: Role) -> Vec<Rgb> {
    match palette.gradient(role) {
        Some(g) => g.stops.iter().map(|(_, c)| *c).collect(),
        None => vec![palette.get(role)],
    }
}

pub fn check(palette: &Palette, role: Role) -> Option<Check> {
    let (behind, least, on) = needs(role)?;
    let behind: Vec<Rgb> = behind.iter().flat_map(|r| stops(palette, *r)).collect();
    let ratio = stops(palette, role)
        .into_iter()
        .flat_map(|c| behind.iter().map(move |b| contrast(c, *b)))
        .fold(f64::INFINITY, f64::min);
    Some(Check { ratio, least, on })
}

/// The role with its tone moved until it reads, keeping its hue. A gradient keeps its shape. Where one tone can not do
/// for everything behind it, it gets as near as it can.
pub fn fixed(palette: &Palette, role: Role) -> RoleValue {
    let Some((behind, least, _)) = needs(role) else { return RoleValue::Colour(palette.get(role)) };
    let behind: Vec<Rgb> = behind.iter().flat_map(|r| stops(palette, *r)).collect();
    let worst = |c: Rgb| behind.iter().map(|b| contrast(c, *b)).fold(f64::INFINITY, f64::min);
    let put_right = |c: Rgb| {
        let moved = behind.iter().fold(c, |c, b| ensure_contrast(c, *b, least));
        if worst(moved) >= least {
            return moved;
        }
        // it started on the wrong side: the other way round
        let other = readable_on(behind[0], Some(c));
        if worst(other) > worst(moved) { other } else { moved }
    };
    match palette.gradient(role) {
        Some(g) => RoleValue::Gradient(Gradient {
            stops: g.stops.iter().map(|(at, c)| (*at, put_right(*c))).collect(),
            ..g.clone()
        }),
        None => RoleValue::Colour(put_right(palette.get(role))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_too_close_to_its_card_is_found_and_put_right() {
        for (mut p, near) in [(Palette::dark(), 0x26262C), (Palette::light(), 0xE6E6E2)] {
            for role in [Role::TextPrimary, Role::TextSecondary, Role::OnPrimary] {
                assert!(check(&p, role).expect("a text").reads(), "the built-in themes read: {role:?}");
            }
            p.set(Role::TextMuted, Rgb::from_u32(near));
            let bad = check(&p, Role::TextMuted).expect("a text");
            assert!(!bad.reads(), "{bad:?}");
            let RoleValue::Colour(c) = fixed(&p, Role::TextMuted) else { panic!("a plain colour stays one") };
            p.set(Role::TextMuted, c);
            assert!(check(&p, Role::TextMuted).expect("a text").reads());
        }
        assert_eq!(check(&Palette::dark(), Role::Border), None);
    }

    #[test]
    fn the_worst_stop_of_a_gradient_counts() {
        let mut p = Palette::dark();
        let white_to_dark = vec![(0.0, Rgb::from_u32(0x131317)), (1.0, Rgb::WHITE)];
        let g = Gradient::new(crate::GradientKind::Linear, 0.0, white_to_dark).expect("two stops");
        p.gradients.push((Role::BgBase, g));
        assert!(!check(&p, Role::TextPrimary).expect("a text").reads());
    }
}
