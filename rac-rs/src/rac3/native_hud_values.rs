//! SCES-52456. Read the game's widget values, never DMA, GS or raster texels.
//! Offsets below are from 07 RAM. Decline an unsupported variant as a whole.
use rac_engine::ui::hud::Panel;
use std::sync::Mutex;
#[path="hud_extras.rs"]
pub(super) mod extras;
#[path="hud_round.rs"]
mod round;
#[path="hud_lost.rs"]
mod lost;

// All failed reads retain the source location of the predicate in the proof.
trait Observe<T> { fn observed(self)->Option<T>; }
impl<T> Observe<T> for Option<T> {
    #[track_caller]
    fn observed(self)->Option<T>{
        if self.is_none() && rac_engine::draw_gate::diagnostic(){
            eprintln!("value38 missing={}",std::panic::Location::caller().line());
        }
        self
    }
}
struct Widgets<'a> {
    ram: &'a [u8],
    paint: u32,
    gp: u32,
    field: u64,
}

fn word(ram: &[u8], a: u32) -> Option<u32> {
    let i = a as usize;
    Some(u32::from_le_bytes(ram.get(i..i+4).observed()?.try_into().ok().observed()?))
}

fn health_hud() -> bool {
    rac_engine::devtune::f32("hud_health", 1.) > 0.5
}

fn checked(a:u32) -> Option<u32> {
    ((0x100000..0x1fff000).contains(&a) && a & 3 == 0).then_some(a)
}

impl Widgets<'_> {
    fn ptr(&self, a:u32) -> Option<u32> { checked(word(self.ram,a).observed()?) }
    fn value(&self, a:u32) -> Option<f32> {
        let v = f32::from_bits(word(self.ram,a).observed()?);
        v.is_finite().then_some(v)
    }
    fn visible(&self, v:u32) -> Option<bool> { Some(word(self.ram,v+12).observed()? & 1 != 0) }

    // 5157a8 -> 514b08 -> 514080 -> 5143a8. Get the live root, not a stale
    // level's matching data. Search at most 8 KiB, tolerating hash collisions.
    fn kind(&self, group:u32) -> Option<u32> {
        let site = self.paint-0x7298;
        let hi = word(self.ram,site+4).observed()?;
        let lo = word(self.ram,site+24).observed()?;
        if hi>>16 != 0x3c02 || lo>>16 != 0x2444 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let mgr = checked((hi<<16).wrapping_add_signed(lo as i16 as i32)).observed()?;
        let pool = self.ptr(mgr+4).observed()?;
        let active = word(self.ram,pool+20).observed()?;
        if active > 4 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let owner = self.ptr(pool+active*4).observed()?;
        let table = self.ptr(owner).observed()? as usize+0x1c4+8;
        let key = self.ram.get(table..table+8192).observed()?.chunks_exact(8)
            .find(|kv| kv[4..] == group.to_le_bytes()).observed()?;
        word(key,0)
    }

    fn class(&self, v:u32) -> Option<u32> {
        let vt = self.ptr(v+8).observed()?;
        word(self.ram,vt+28).observed()?.checked_sub(self.paint)
    }

    // Text is packed bytewise in the language bank. Only the widget and
    // the pointer field are word-aligned, not the string they refer to.
    fn text_bytes(&self, v:u32) -> Option<(u32, &[u8])> {
        let addr = word(self.ram, v + 60).filter(|a| *a >= 0x100000)?;
        let start = addr as usize;
        Some((addr, self.ram.get(start..start.checked_add(64)?)?))
    }

    fn text(&self, v:u32) -> Option<String> {
        if self.class(v).observed()? != 0x1c08 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        if !self.visible(v).observed()? { return Some(String::new()); }
        let bytes = self.text_bytes(v).observed()?.1;
        let part = &bytes[..bytes.iter().position(|&b| b==0).observed()?];
        // [b159 P12c-1] accented letters: 0x80 + a code byte
        let (mut s, mut it) = (String::new(), part.iter().copied());
        while let Some(b) = it.next() {
            s.push(match b { 32..=126 => char::from(b), 0x80 => crate::l10n::letter(it.next()?), _ => return None });
        }
        Some(s)
    }

    fn text_colour(&self, v:u32) -> Option<u32> {
        word(self.ram,v+0x50)
    }

    fn panel(&self, main:u32, normal:f32) -> Option<Panel> {
        let alpha = ((self.text_colour(main).observed()? >> 24) as f32 / normal).min(1.);
        Some(Panel { alpha, line_alpha:[alpha;5], ..Panel::default() })
    }

    fn bolts(&self, c:&[u32]) -> Option<Panel> {
        let mut p = self.panel(c[2],112.).observed()?;
        for (i,k) in [2,3,4,6].into_iter().enumerate() {
            p.lines[i] = self.text(c[k]).observed()?;
            p.line_alpha[i] = ((self.text_colour(c[k]).observed()? >> 24) as f32 / 112.).min(1.);
        }
        // Never substitute the wallet. Both gain rows can be active together.
        p.lines[0].parse::<u32>().ok().observed()?;
        Some(p)
    }

    // PAL Veldin 47a4f8..47a58c. Only two mounts replace the pilot's
    // digits with a vehicle percentage. Other hulls use a separate gauge.
    fn health_values(&self) -> Option<(u32,u32,bool)> {
        let mounted = word(self.ram,0x1a71a4).observed()? == 0x31;
        let old_mount = mounted && !health_hud();
        if mounted {
            let obj = self.ptr(0x1a65c0);
            let class = obj.and_then(|m| word(self.ram,m+0xaa)).map(|k| k & 0xffff);
            // 443828 can return null while the vehicle is entering. PAL
            // leaves the pilot values intact on the branch at 47a558.
            let damage = obj.filter(|_| matches!(class, Some(0x1a17 | 0x107e)))
                .filter(|&m| word(self.ram, m+0x34).is_some_and(|bits| bits & 0x20 != 0))
                .and_then(|m| self.ptr(m+0x68)).and_then(|vars| self.ptr(vars));
            if let Some(damage) = damage {
                let limit = word(self.ram,damage+4).observed()? as i16;
                let value = self.value(damage).observed()?;
                if limit<=0 || !(0.0..=limit as f32).contains(&value) { return None; }
                return Some(((value*100./limit as f32).trunc() as u32,100,true));
            }
            if old_mount && !(obj.is_none() && crate::retail_ui::locked(self.field)
                || matches!(self.paint,0x526cd0|0x5285b0) && class == Some(0x1ad5)) {
                return None;
            }
        }
        let max = if !old_mount && *self.ram.get(0x1a71c4).observed()? == 1 { 4 } else { word(self.ram,0x142668).observed()? };
        Some((word(self.ram,0x1a7430).observed()?,max,false))
    }

    // [UI-H]
    // 26, 3bf048 -> 3c1208 and 04, 3d3f00. Both halves share the ratio.
    // Keep PAL on a missing wing, different icon, damage lag or unknown alpha.
    fn hull(&self, c:&[u32]) -> Option<Panel> {
        let full = match (self.paint,word(self.ram,0x1d545c).observed()?) {
            (0x526cd0,26) => 0x2074, // raw GP + 1ff4
            (0x5285b0,4) => 0x2414,  // raw GP + 2354
            _ => return None,
        };
        if word(self.ram,0x1a71a4).observed()?!=0x31 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let obj = self.ptr(0x1a65c0).observed()?;
        if word(self.ram,obj+0xaa).observed()? & 0xffff != 0x1ad5 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let vars = self.ptr(obj+0x68).observed()?;
        if self.ptr(vars).observed()? != vars+0x30 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let hp = self.value(vars+0x30).observed()?;
        let limit = word(self.ram,vars+0x34).observed()? as i16;
        if limit<=0 || !(0.0..=limit as f32).contains(&hp) { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let ratio = hp/limit as f32;
        let width = self.value(self.gp+full).observed()?;
        if (width-0.099).abs()>0.00001 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        for (i,&v) in c.iter().enumerate() {
            if !self.visible(v).observed()? || self.kind(v).observed()? != 0x490001+i as u32 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        }
        if word(self.ram,c[5]+72).observed()? != 0xed42 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        for &v in &c[3..5] {
            if (self.value(v+24).observed()?-width*ratio).abs()>0.00001 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        }
        let opacity = |v:u32| word(self.ram,v+56).map(|a| a>>24);
        let a = opacity(c[3]).observed()?;
        if a!=opacity(c[4]).observed()? || a>96 || opacity(c[5]).observed()?>112 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let alpha = (a as f32/96.).max(opacity(c[5]).observed()? as f32/112.);
        let mut p = Panel { alpha, line_alpha:[alpha;5], ..Panel::default() };
        p.lines[0] = "HULL".into();
        let percent = if hp==0. { 0 } else if hp==limit as f32 { 100 }
            else { ((ratio*100.).round() as u32).clamp(1,99) };
        p.lines[1] = format!("{percent}%");
        p.fill[0] = self.value(c[3]+24).observed()? / width;
        p.warning = warning(word(self.ram,c[3]+56).observed()?);
        Some(p)
    }

    // The clock of a mission: the same routine on the maps 1, 4, 9, 12, 16, 18, 20, 22 and 26 (01 3b4840 builds, 01 3b4d80 counts).
    // It rounds the remaining PAL fields up and formats 140004. Read that string, do not start a host clock.
    fn countdown(&self, c:&[u32]) -> Option<Panel> {
        let (time,secs) = round::clock(&self.text(c[3]).observed()?).observed()?;
        let mut p = self.panel(c[3],128.).observed()?;
        p.lines[0] = time;
        p.warning = warning(self.text_colour(c[3]).observed()?).max(round::urgent(secs,self.field));
        Some(p)
    }
    // [/UI-H]

    fn health(&self, c:&[u32]) -> Option<Panel> {
        let mut p = self.panel(c[4],127.).observed()?;
        let (hp,max,vehicle) = self.health_values().observed()?;
        if !(1..=999).contains(&max) || hp>max { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let cap = self.text(c[4]).observed()?;
        // PAL pads the four-point cap to /04. Validate the digits, not their padding.
        let digits = cap.strip_prefix('/').observed()?;
        if !(1..=3).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit())
            || digits.parse::<u32>().ok().observed()? != max { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        // Even an alternate value must agree with the exact visible digits and cap.
        let mut shown = 0;
        for &v in c[7..10].iter().rev() {
            if !self.visible(v).observed()? { continue; }
            let digit = (word(self.ram,v+72).observed()? & 0xffff).checked_sub(0xed1c).observed()?;
            if digit>9 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
            shown = shown*10+digit;
        }
        if hp != shown || !self.visible(c[7]).observed()? { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        // PAL 47aab8..47abf0 (Veldin). HP, XP and the Nano-pak share a
        // parent. A secondary meter must not invalidate verified HP digits.
        let width = |i:usize, full:u32| {
            if !self.visible(c[i])? { return None; }
            self.value(c[i] + 24).map(|w| w / f32::from_bits(full))
        };
        let progress = width(5, 0x3e039581);
        let xp = if health_hud() {
            p.extra = width(6, 0x3d3077cd).map(|v| v.clamp(0., 1.));
            p.lines[1] = self.text(c[10]).unwrap_or_default();
            progress.unwrap_or(0.).clamp(0., 1.)
        } else {
            let value = progress.observed()?;
            if !(0.0..=1.001).contains(&value) || self.visible(c[6]).observed()? { return None; }
            p.lines[1] = self.text(c[10]).observed()?;
            value
        };
        p.lines[0] = format!("{hp} / {max}");
        if vehicle {
            p.vehicle_percent = true;
            p.lines[2] = "HULL".into();
        }
        p.fill = [hp as f32/max as f32,xp];
        p.warning = warning(word(self.ram,c[7]+56).observed()?);
        Some(p)
    }

    fn weapon(&self, c:&[u32]) -> Option<Panel> {
        let mut p = self.panel(c[8],127.).observed()?;
        let t = table(self.ram).observed()?;
        let hand = word(self.ram,crate::weapon_keys::IN_HAND as u32).observed()?;
        let mut displayed = None;
        if !self.visible(c[5]).observed()? || !self.visible(c[9]).observed()? { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        for (i,&v) in c[5..8].iter().enumerate() {
            if !self.visible(v).observed()? { continue; }
            let icon = word(self.ram,v+72).observed()? & 0xffff;
            let mut candidates = crate::arsenal::ALL.iter().filter(|f| {
                let rec = t+0xf0*u32::from(f.base);
                word(self.ram,rec+0x38).is_some_and(|id| id & 0xffff == icon)
            });
            let Some(f) = candidates.next() else {
                if i == 0 || !crate::retail_ui::active() { return None; }
                // The two history slots can contain owned gadgets, not just
                // weapon families. Resolve the visible icon against this level.
                let names = crate::pause_root::draw::active_bank(self.ram);
                let mut matching = (1..0xa0u32).filter(|&id| {
                    let rec=t+240*id;
                    self.ram.get(0x142ca0+id as usize).is_some_and(|&v|v!=0)
                        && self.ram.get(0x1425c0+id as usize)==Some(&(id as u8))
                        && self.ram.get(rec as usize)==Some(&0)
                        && word(self.ram,rec+0x38).is_some_and(|v|v & 0xffff == icon)
                }).map(|id|crate::modern2_grid::cell_for(self.ram,t,names,id))
                  .filter(|cell|cell.model.is_some());
                if let Some(cell) = matching.next().filter(|_|matching.next().is_none()) {
                    let class = cell.model?;
                    p.models[i] = Some(class);
                    p.icons[i] = Some(rac_engine::vendor_page::profile_id(class));
                    if !cell.name.starts_with('#') { p.icon_names[i] = cell.name; }
                    p.icon_weight[i] = ((word(self.ram,v+56)? >> 24) as f32 / 112.).min(1.);
                } else if rac_engine::draw_gate::diagnostic() {
                    eprintln!("ui-unowned class=history slot={i} icon={icon:x}");
                }
                continue;
            };
            if candidates.next().is_some() { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
            p.icon_weight[i] = ((word(self.ram,v+56).observed()? >> 24) as f32 / 112.).min(1.);
            // A mod says the version itself: the game's text and memory may be a pause or a level behind it.
            let own = crate::arsenal::own(f.base.into());
            let current = match own {
                Some((id,_)) => id as u8,
                None => *self.ram.get(0x1425c0+f.base as usize).observed()?,
            };
            if current==0 || !f.records.contains(&current) { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
            let mut record = t+240*u32::from(current);
            if let (0,Some((_,o))) = (i,own) {
                displayed = Some((f,o.version,record));
            } else if i==0 {
                let (_,version) = crate::arsenal::record(current.into()).observed()?;
                // Match the visible icon and tier to one real family record.
                // Hand changes and level-ups lead the displayed widget.
                let label = self.text(c[10])?;
                let shown = label.strip_prefix('V')?.parse::<u8>().ok()?;
                let id = *f.records.get(usize::from(shown.checked_sub(1)?))?;
                let (family, tier) = crate::arsenal::record(id.into())?;
                if family.base != f.base || tier != shown || shown.abs_diff(version) > 1 { return None; }
                record = t + 240 * u32::from(id);
                displayed = Some((f,shown,record));
            }
            let class = crate::modern2_grid::model_class(self.ram,record).observed()?;
            p.models[i] = Some(class);
            p.icon_names[i] = f.name.into();
            p.icons[i] = Some(rac_engine::vendor_page::profile_id(class));
        }
        let (held,version,record) = displayed?;
        // The shown record's own name. Its number is no item number: the item list would answer with another weapon.
        let name = crate::pause_root::draw::active_bank(self.ram).zip(word(self.ram,record+4))
            .and_then(|((start,n),id)| crate::pause_root::text(self.ram,start,n,id));
        p.lines[0] = name.filter(|n| !n.is_empty()).unwrap_or_else(|| held.name.into());
        // "N60 Storm V4": the level has its own sign.
        if let Some(short) = p.lines[0].strip_suffix(&format!(" V{version}")) { p.lines[0] = short.to_owned(); }
        let mods = crate::arsenal::own(held.base.into()).map(|(_,o)| o);
        p.lines[1] = self.text(c[10]).observed()?;
        if mods.is_none() && p.lines[1] != format!("V{version}") { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        let ammo = self.text(c[8]).observed()?;
        let plain = ammo.trim().parse::<u32>().ok().filter(|_| crate::retail_ui::active());
        let capacity = word(self.ram,record+0x88).observed()? >> 16;
        if held.base==0x87 && ammo==" " && capacity==0 && hand!=0 {
            // The Suck Cannon leaves the numeric line blank. Keep its icon and XP.
        } else if let Some(n) = plain {
            // Weapons that change on their own (07 335558): one figure, the shots until the next one.
            p.lines[2] = n.to_string();
        } else if let Some(o) = mods.filter(|o| o.max>0) {
            // The rounds of the game's memory and the ones the mod keeps for it, over the mod's magazine.
            let item = u32::from(held.base);
            let n = word(self.ram,0x1427f0+4*item).observed()?;
            let (n,limit) = crate::modern2_grid::shown_ammo(crate::arsenal::rounds(item,n),o.max);
            p.warning = warning(self.text_colour(c[8]).observed()?);
            p.lines[2] = format!("{n} / {limit}");
        } else {
            let (now,max) = ammo.split_once('/').observed()?;
            let n = now.parse::<u32>().ok().observed()?;
            let limit = max.parse::<u32>().ok().observed()?;
            // While the level-up returns control the hand and inventory can
            // already denote the new tier. The visible PAL widget still shows
            // the old one. Its icon, family, displayed tier and capacity agree.
            if hand == 0 && !crate::retail_ui::active() && (limit == 0 || limit != capacity || (n > limit && n != 0xffff)) {
                if rac_engine::draw_gate::diagnostic() {
                    eprintln!("ammo42 refused tier={version} n={n} limit={limit} cap={capacity}");
                }
                return None;
            }
            p.warning = warning(self.text_colour(c[8]).observed()?);
            p.lines[2] = if n==0xffff && limit>0 && (limit==capacity || crate::retail_ui::active()) {
                format!("{limit} / {limit}")
            } else { format!("{n} / {limit}") };   // the game writes "08"
        }
        // The clipped graphic itself follows the PAL tier thresholds, including
        // returning weapons and the last tier. 47a818 -> 4772a8 -> 5156d0.
        // A mod with levels of its own (omni/hud_items.rs) gives both numbers for
        // the weapon the card shows. The game's clip means nothing then.
        let mut level = u32::from(version);
        let own = rac_engine::omni::hud_items::get(u32::from(held.base));
        let from_mod = own.is_some();
        if let Some(own) = own {
            p.fill[0] = own.share;
            level = own.label.bytes().filter(u8::is_ascii_digit).fold(0,|n,b| n*10+u32::from(b-b'0'));
            p.lines[1] = own.label;
        } else {
            let width = self.value(c[9]+60).observed()?;
            let full = self.value(self.gp-0x48a0).observed()?;
            if !(0.0..=1.001).contains(&(width/full)) { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
            p.fill[0] = width/full;
        }
        let load = mods.and_then(|o| o.rise).map_or(0,|r| r.epoch);
        if hand!=0 { p.flash = level_flash(self.field,(held.base,from_mod,load),level); }
        card_log(self.field,held.base,from_mod,&p);
        Some(p)
    }
}

// PAL mixes 8066ccff -> 60202080 in ABGR below 15% (47977c, 47a6d0).
// Its live green channel includes the pulse and the tail after recovery.
fn warning(abgr:u32) -> f32 {
    ((204.-((abgr>>8)&255) as f32)/172.).clamp(0.,1.)
}

// RAC_HUD_LOG=1: one line each time the level, its bar or their source change.
fn card_log(field:u64, family:u8, from_mod:bool, p:&Panel) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("RAC_HUD_LOG").is_ok_and(|v| v=="1")) { return; }
    static LAST: Mutex<String> = Mutex::new(String::new());
    let now = format!("base {family:x} level {} bar {:.4} from {}",p.lines[1],p.fill[0],if from_mod { "the mod" } else { "the game" });
    let mut last = super::locked(&LAST);
    if *last!=now { eprintln!("hud card: field {field} {now} flash {:.2}",p.flash); *last=now; }
}

// Family, whether the level is a mod's, and the mod's count of loads: a change of the source is no level-up.
type Source = (u8,bool,u32);
static TIER: Mutex<(u64,Source,u32,u64)> = Mutex::new((0,(0,false,0),0,0));
pub(super) fn reset() { *super::locked(&TIER)=(0,(0,false,0),0,0); }
fn level_flash(field:u64, family:Source, version:u32) -> f32 {
    { let mut state=super::locked(&TIER);
        let (last,id,tier,until) = *state;
        let same = id==family && field.checked_sub(last).is_some_and(|d| d<=1);
        let end = if !same || version<tier { 0 }
            else if version>tier { field.saturating_add(18) } else { until };
        *state=(field,family,version,end);
        end.saturating_sub(field) as f32/18.
    }
}

// The name and the level sign stay for 3 s after a weapon change or a new level, then fade in a quarter of a second. Counted in the
// game's own fields, so a paused game keeps them as they are.
const SIGN: u64 = 150;
const SIGN_FADE: u64 = 13;
struct Shown { last: u64, name: String, level: String, until: u64 }
static SHOWN: Mutex<Shown> = Mutex::new(Shown { last: 0, name: String::new(), level: String::new(), until: 0 });
fn sign_time(field:u64, p:&mut Panel) {
    let mut s = super::locked(&SHOWN);
    if s.name != p.lines[0] || s.level != p.lines[1] || field < s.last {
        s.name.clone_from(&p.lines[0]);
        s.level.clone_from(&p.lines[1]);
        s.until = field + SIGN;
    }
    s.last = field;
    let a = if field <= s.until { 1. } else { 1. - (field - s.until).min(SIGN_FADE) as f32 / SIGN_FADE as f32 };
    p.line_alpha[0] = a;
    p.line_alpha[1] = a;
}

static TABLE: Mutex<u32> = Mutex::new(0);
fn table(ram:&[u8]) -> Option<u32> {
    { let mut cache=super::locked(&TABLE);
        let mut t = *cache;
        if !crate::modern2_grid::refill_table_ok(ram,t) {
            t = crate::modern2_grid::find_table(ram).observed()?;
            if !crate::modern2_grid::refill_table_ok(ram,t) { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
            *cache=t;
        }
        Some(t)
    }
}

pub(super) fn read(ram:&[u8], paint:u32, group:u32, gp:u32, field:u64) -> Option<(usize,Panel)> {
    let panel = read_group(ram, paint, group, gp, field, false);
    if panel.is_none() { lost::log(&Widgets { ram, paint, gp, field }, group); }
    panel
}

// Only the no-dispatch push may read a parent disabled after its world was submitted.
// Its children, class, current widget table, values and alpha must still validate.
pub(super) fn read_group(ram:&[u8], paint:u32, group:u32, gp:u32, field:u64, push:bool) -> Option<(usize,Panel)> {
    let g = Widgets { ram, paint, gp:checked(gp).observed()?, field };
    checked(group).observed()?;
    // The full XP clip constant also identifies this overlay's small-data base.
    let comic=super::sites::COMIC.iter().any(|&(_,a,_)|a==paint);
    if !comic && (g.value(gp-0x48a0).observed()?-0.855).abs()>0.001 { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
    if g.class(group).observed()? != 0 || (!push && !g.visible(group).observed()?) { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
    let list = g.ptr(group+44).observed()?;
    let n = word(ram,list+72).observed()? as usize;
    if !matches!(n,3|4|6|7|8|11|13|15) { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
    let id = g.kind(group).observed()?;
    if rac_engine::draw_gate::diagnostic(){eprintln!("value38 group={group:x} id={id:x} children={n}");}
    if comic || matches!(id,0x4a0000|0x30000) || (id==0x140000 && n==7) {
        return extras::group(&g,group,id);
    }
    const G:u32 = 0x3970; // graphic
    const S:u32 = 0x13c8; // sprite
    const T:u32 = 0x1c08; // text
    let shape:&[u32] = match id {
        0x10000 => &[G,G,T,T,T,S,T],
        0x20000 => &[G,G,G,G,S,S,S,S,T,G,T],
        0x90000 => &[G,G,S,S,T,S,S,S,S,S,T],
        0x150001 => &[G,G,T,T,S,S,S,S,S,S,S,S,S],
        // [UI-H]
        0x490000 => &[S,0x410,0x410,S,S,S],
        0x140000 => &[G,G,S,T],
        // [/UI-H]
        _ => return None,
    };
    if n != shape.len() { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
    let mut children = [0;13];
    for (i,&kind) in shape.iter().enumerate() {
        let v = g.ptr(list+4*i as u32).observed()?;
        if g.class(v).observed()? != kind { if rac_engine::draw_gate::diagnostic() { eprintln!("value38 reject={}",line!()); } return None; }
        children[i] = v;
    }
    let c = &children[..n];
    // One text leaf serves the whole widget system. Attribute it by source
    // widget, before format, shadow, line splitting or panel decoding.
    let own = || if crate::retail_ui::locked(field) {
        for (&node,&class) in c.iter().zip(shape) {
            if class==T {
                let source = if health_hud() {
                    g.text_bytes(node).map(|(addr, _)| addr)
                } else {
                    g.ptr(node + 60)
                };
                if let Some(addr) = source {
                    crate::retail_ui::text::owned_source(field, addr);
                }
            }
        }
    };
    // Weapon, health and bolts own their texts also in a field that cannot be read (the hand changes, the bar grows). A text of any other
    // group belongs to nobody until its panel stands: else a round or a clock is on no picture at all.
    if matches!(id,0x10000 | 0x20000 | 0x90000) { own(); }
    let (index,mut panel) = match id {
        0x20000 => (0,g.weapon(c).observed()?),
        0x90000 => (1,g.health(c).observed()?),
        0x10000 => (2,g.bolts(c).observed()?),
        0x150001 => (3,g.arena(c).observed()?),
        // [UI-H]
        0x490000 => (4,g.hull(c).observed()?),
        0x140000 => (5,g.countdown(c).observed()?),
        // [/UI-H]
        _ => return None,
    };
    own();
    if let Some(&offset) = [0x48a8u32,0x48d0,0x4920].get(index) {
        // Live timers from 47b0d8, 47a410, 4781f0. PAL still paints at zero.
        let remaining = word(ram,gp-offset).observed()?;
        let fade = if index == 1 && crate::retail_ui::locked(field) {
            // The final PAL zero-timer health sample remains legible.
            ((remaining.min(6)+3) as f32/7.).min(1.)
        } else { ((remaining.min(6)+1) as f32/7.).min(1.) };
        panel.alpha *= fade;
        for alpha in &mut panel.line_alpha { *alpha *= fade; }
    }
    if index == 0 { sign_time(field,&mut panel); }
    Some((index,panel))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_name_goes_after_three_seconds() {
        let at = |field, name: &str| {
            let mut p = Panel { lines: [name.into(), "V1".into(), String::new(), String::new(), String::new()], ..Panel::default() };
            sign_time(field, &mut p);
            p.line_alpha[0]
        };
        assert_eq!((at(100, "a"), at(250, "a"), at(263, "a"), at(264, "b")), (1., 1., 0., 1.));
        assert!((0.1..0.9).contains(&{ at(420, "b") }));
    }
    #[test]
    fn pulse_and_upgrade_use_game_fields() {
        assert_eq!(warning(0x8066ccff),0.);
        assert_eq!(warning(0x60202080),1.);
        reset();
        let (a,b) = ((0x7f,false,0),(0x2f,false,0));
        assert_eq!(level_flash(5,a,2),0.);
        assert_eq!(level_flash(6,a,3),1.);
        assert_eq!(level_flash(6,a,3),1.);
        assert!(level_flash(7,a,3)<1.);
        assert_eq!(level_flash(8,b,5),0.);
        assert_eq!(level_flash(15,b,6),0.);
        // A mod comes in with a level of its own, rises, and goes.
        assert_eq!(level_flash(16,(0x2f,true,1),49),0.);
        assert_eq!(level_flash(17,(0x2f,true,1),50),1.);
        assert_eq!(level_flash(18,(0x2f,true,2),80),0.); // a further save
        assert_eq!(level_flash(19,b,6),0.);
    }
}
