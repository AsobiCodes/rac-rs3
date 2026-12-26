//! Marks in the fraction of a page's row number, set by the engine for pages with pictures of ours:
//! three quarters = a covering laid over the floor (flat.rs: carpet). The map's lamps reach it without the hard one-ray shadows of the
//! scenery round it, which stand on an even cloth as steps of brightness. Shadows of moving bodies stay.
//! one eighth = a page that got a new picture (bare_page.rs). The small relief and the overlay of the page's material were drawn for the
//! old picture and would lie over the new one as a second set of lines.
const EDITS: [(&str, &str); 5] = [
    ("if(rayQueryGetCommittedIntersection(&rq).kind!=0u){attenuation=", "if(!openLamps && rayQueryGetCommittedIntersection(&rq).kind!=0u){attenuation="),
    ("let key=room[1028];let k=max(0.,dot(n,key.xyz));", "openLamps=!actors && fract(pages[slot].gain.a)==.75;let key=room[1028];let k=max(0.,dot(n,key.xyz));"),
    ("let pageCode=pageTicket(slot);", "let newPaint=!actors && fract(pages[slot].gain.a)==.125;let pageCode=pageTicket(slot);"),
    ("&&!rockPage&&!pageOwn", "&&!rockPage&&!pageOwn&&!newPaint"),
    ("if(response.w< -.5){", "if(response.w< -.5 && !newPaint){"),
];
/// A page with a new picture whose old plate had lamps keeps that plate for their light alone (bare_page.rs leaves the plate's number only
/// there): no depth, so no relief and no shift, and neither its colour nor its shade.
const LAMPS: [(&str, &str); 2] = [
    ("(hy.w&4095u)!=slot){depth=0.;}", "(hy.w&4095u)!=slot||fract(pages[slot].gain.a)==.125){depth=0.;}"),
    ("print=dye*dye*(.79+.21*dye);cavity=relief.w;", "if(fract(pages[slot].gain.a)!=.125){print=dye*dye*(.79+.21*dye);cavity=relief.w;}"),
];
pub(crate) fn surface(s: &mut String) {
    if s.contains("fn shade(") {
        for (old, new) in LAMPS {
            if s.matches(old).count() == 1 { *s = s.replacen(old, new, 1); } else { eprintln!("covering: this program has no place for the lamps: {old}"); }
        }
    }
    if !s.contains("fn shade(") || s.contains("fn e28row(") { return }
    if let Some((old, _)) = EDITS.iter().find(|(old, _)| s.matches(old).count() != 1) {
        eprintln!("covering: this program has no place for {old}");
        return;
    }
    for (old, new) in EDITS { *s = s.replacen(old, new, 1); }
    s.push_str("\nvar<private> openLamps:bool=false;\n");
}
