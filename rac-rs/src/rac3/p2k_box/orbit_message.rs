//! C187. Recovery for a short or colour-marked modal on the observed PAL
//! stack layout. Never infer answers from the message or synthesize input.
use super::{Facts, STACK, rd};
const BODY: u32 = 0x1fff8f0;
const FIRST: u32 = 0x1fff8c0;

// Validate the observed frame against this overlay, not a level-12 address range.
fn single(ram: &[u8], ptr: u32, caption: u32) -> Option<()> {
    let (b, n) = crate::orbit_passage::bank(ram)?;
    let table = ram.get(b as usize..(b + 16 * n) as usize)?;
    let mut others = std::collections::HashSet::new();
    for slot in (STACK.0..STACK.1).step_by(4) {
        let p = rd(ram, slot)?;
        if p == ptr || p == caption { continue; }
        if crate::kbm_prompts::prompt_original(ram, p).is_some() { return None; }
        if (0x100000..0x2000000).contains(&p) { others.insert(p); }
    }
    let mut found = false;
    let mut button = false;
    let original = crate::kbm_prompts::prompt_original(ram, caption);
    for row in table.chunks_exact(16) {
        let p = rd(row, 0)?;
        if others.contains(&p) { return None; }
        found |= ptr == p;
        button |= caption == p || (original.is_some() && rd(row, 4)? == 0x8de && super::bytes(ram, p) == original);
    }
    (found && button && ptr != caption).then_some(())
}

pub(super) fn body(raw: &[u8]) -> Option<Vec<String>> {
    if matches!(raw.first(), Some(0x10..=0x19)) {
        return None;
    }
    // Do not split an 0x80 accent pair at its second byte.
    let mut parts = Vec::new();
    let mut i = 0;
    let mut start = 0;
    while i < raw.len() {
        match raw[i] {
            0x80 => {
                i += 2;
                continue;
            }
            1 => {
                if i > start {
                    parts.push(crate::orbit_notices::decode(
                        &raw[start..i],
                        crate::kbm_prompts::keyboard(),
                    )?);
                } else if parts.last().is_some_and(|s: &String| !s.is_empty()) {
                    parts.push(String::new());
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < raw.len() {
        parts.push(crate::orbit_notices::decode(
            &raw[start..],
            crate::kbm_prompts::keyboard(),
        )?);
    }
    while parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    (!parts.is_empty() && parts.len() <= 8).then_some(parts)
}

pub(super) fn read(ram: &[u8]) -> Option<Facts> {
    if !crate::pause_root::draw::enabled() || crate::orbit_passage::dialog(ram)? != 1 {
        return None;
    }
    let ptr = rd(ram, BODY)?;
    let caption = rd(ram, FIRST)?;
    single(ram, ptr, caption)?;
    let raw = super::bytes(ram, ptr)?;
    let button = crate::kbm_prompts::prompt_original(ram, caption)
        .or_else(|| super::bytes(ram, caption))?;
    if raw.len() >= 0x300 || button.len() >= 0x300 || raw.contains(&b'?') || raw.contains(&b'%') {
        return None;
    }
    let action = super::label_bytes(button)?;
    if action.0 != 0x40 { return None; }
    let lines = if let Some(copy)=crate::pc_save::copy(raw) { vec![copy] } else {body(raw)?};
    Some(Facts {
        lines,
        buttons: vec![action],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_and_colour_runs_are_not_labels() {
        assert_eq!(body(b"Quit Game?").unwrap(), ["Quit Game?"]);
        assert_eq!(
            body(b"You got a \x0cSkill Point\x08!\x01\x01Next").unwrap(),
            ["You got a Skill Point!", "", "Next"]
        );
        assert!(body(b"\x10 Continue").is_none());
        assert!(body(b"\x80").is_none());
        assert!(body(b"\x01\x01").is_none());
    }
}
