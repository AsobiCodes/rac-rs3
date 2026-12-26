//! The round plate of the arena (Annihilation Nation, map 7) and of the training on the Phoenix (map 3): widget group 0x150001.
//! PAL 07 3ca2f8 builds it: 150006 = "5 / 24", 150007 = the word ROUND or, in a timed round, the time left (3354a0), 150008.. = up to
//! eight signs of the round's conditions (330aa0 sets them), 150005 = a line without a picture.
use super::{word, Widgets};
use rac_engine::ui::hud::Panel;
use std::sync::Mutex;

/// Signs of the conditions. [C] 330aa0: +4 of the round record = a time limit, +0 = 0 = no hit allowed, +8 = one weapon only,
/// +2 = sleeping gas. Cycling weapons (+3) have no sign, only the game's notice.
const TIMED: u32 = 0xec5a;
const NO_HIT: u32 = 0xec56;
const ONE_WEAPON: u32 = 0xec58;
const GAS: u32 = 0xec57;
/// Texts of the game: "ROUND", "Timed Round", "Sleeping Gas Round".
const ROUND_TEXT: u32 = 0x1921;
const TIMED_TEXT: u32 = 0x125e;
const GAS_TEXT: u32 = 0x125f;

/// "00:17" or "01 : 55" as shown and in seconds.
pub(super) fn clock(text: &str) -> Option<(String, u32)> {
    let (m, s) = text.split_once(':')?;
    let (m, s) = (m.trim(), s.trim());
    let digits = |t: &str, n: std::ops::RangeInclusive<usize>| n.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(m, 1..=3) || !digits(s, 2..=2) { return None; }
    let secs = s.parse::<u32>().ok()?;
    if secs > 59 { return None; }
    Some((format!("{m}:{s}"), m.parse::<u32>().ok()? * 60 + secs))
}

/// How red a clock that runs down is: from 10 seconds on, with a pulse a second (50 fields).
pub(super) fn urgent(secs: u32, field: u64) -> f32 {
    if secs > 10 { return 0.; }
    let beat = (field % 50) as f32 / 50.;
    0.875 + 0.125 * (beat * std::f32::consts::TAU).cos()
}

/// The banner of a new round: about three seconds in fields of the game, with a short way in and out.
const BANNER: u64 = 165;
const FADE_IN: f32 = 8.;
const FADE_OUT: f32 = 16.;
/// A plate that was away this long shows its banner again (a new try starts at the same number).
const AWAY: u64 = 200;
struct Seen { last: u64, number: String, from: u64 }
static SEEN: Mutex<Seen> = Mutex::new(Seen { last: 0, number: String::new(), from: 0 });

fn banner(field: u64, number: &str) -> f32 {
    let mut s = super::super::locked(&SEEN);
    if s.number != number || field < s.last || field - s.last > AWAY {
        s.number = number.to_owned();
        s.from = field;
    }
    s.last = field;
    let age = field - s.from;
    if age >= BANNER { return 0.; }
    ((age + 1) as f32 / FADE_IN).min((BANNER - age) as f32 / FADE_OUT).min(1.)
}

fn game_text(ram: &[u8], id: u32) -> Option<String> {
    let (start, n) = crate::pause_root::draw::active_bank(ram)?;
    crate::pause_root::text(ram, start, n, id)
}

impl Widgets<'_> {
    /// The only weapon of the round is the one in the hand.
    fn only_weapon(&self) -> String {
        let name = word(self.ram, crate::weapon_keys::IN_HAND as u32).filter(|&id| id != 0 && id < 0xa0)
            .and_then(|id| word(self.ram, super::table(self.ram)? + 0xf0 * id + 4))
            .and_then(|id| game_text(self.ram, id));
        let Some(name) = name else { return crate::l10n::word(&["One weapon only", "Une seule arme", "Nur eine Waffe", "Solo un arma", "Una sola arma"]) };
        // "Disc Blade Gun V3": the level is no part of the rule.
        let short = crate::arsenal::bare_name(&name);
        crate::l10n::word(&["Only: {}", "Uniquement : {}", "Nur: {}", "Solo: {}", "Solo: {}"]).replace("{}", short)
    }

    pub(super) fn arena(&self, c: &[u32]) -> Option<Panel> {
        let number = self.text(c[2]).unwrap_or_default();
        let shown = self.text(c[3]).unwrap_or_default();
        let time = clock(&shown);
        if number.is_empty() && shown.is_empty() { return None; }
        let mut p = self.panel(if number.is_empty() { c[3] } else { c[2] }, 128.)?;
        p.lines[0] = if time.is_none() && !shown.is_empty() { shown } else {
            game_text(self.ram, ROUND_TEXT).unwrap_or_else(|| crate::l10n::word(&["ROUND", "MANCHE", "RUNDE", "RONDA", "ROUND"]))
        };
        p.lines[1] = number;
        let mut rules = Vec::new();
        for &v in &c[4..12] {
            if !self.visible(v)? { continue; }
            let rule = match word(self.ram, v + 72)? & 0xffff {
                TIMED => game_text(self.ram, TIMED_TEXT),
                GAS => game_text(self.ram, GAS_TEXT),
                NO_HIT => Some(crate::l10n::word(&["No hits allowed", "Aucun coup permis", "Kein Treffer erlaubt", "Sin recibir golpes", "Nessun colpo subito"])),
                ONE_WEAPON => Some(self.only_weapon()),
                other => { if rac_engine::draw_gate::diagnostic() { eprintln!("round: unknown sign {other:x}"); } None }
            };
            rules.extend(rule);
        }
        p.lines[3] = rules.join("\n");
        if let Some((text, secs)) = time {
            p.lines[2] = text;
            p.warning = urgent(secs, self.field);
        }
        p.fill[0] = banner(self.field, &p.lines[1]);
        Some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clocks_of_both_groups_are_read() {
        assert_eq!(clock("00:17"), Some(("00:17".into(), 17)));
        assert_eq!(clock("01 : 55"), Some(("01:55".into(), 115)));
        assert!(clock("ROUND").is_none() && clock("5 / 24").is_none() && clock("00:75").is_none());
        assert_eq!(urgent(11, 5), 0.);
        assert!((0..50).all(|f| urgent(10, f) >= 0.74));
    }
    #[test]
    fn a_new_round_shows_its_banner_once() {
        assert!(banner(1000, "1 / 24") > 0.);
        assert_eq!(banner(1050, "1 / 24"), 1.);
        assert_eq!(banner(1170, "1 / 24"), 0.);
        assert!(banner(1171, "2 / 24") > 0.);
        assert_eq!(banner(1340, "2 / 24"), 0.);
        assert!(banner(1700, "2 / 24") > 0.);
    }
}
