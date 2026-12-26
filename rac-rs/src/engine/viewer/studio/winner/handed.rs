//! [P88 HELMET] Bodies the new renderer hands back to the old draw, and that nobody draws there: one line in the log per body and level.
//! Found with the pilot's helmet: `Policy::retain` gave it back, and the material library deletes it beside the hero (`st_attachment`).
use crate::viewer::{Scene,studio::snapshot::Live};
use std::collections::{HashMap,HashSet};
/// Pictures in a row before the line is written: a new slot has no triangles for a moment.
const PATIENCE:u32=50;
#[derive(Default)]
pub(super) struct Handed {
    pub level:usize,
    /// slot, body, class, the library deletes it here
    now:Vec<(usize,u64,u32,bool)>,
    pages:HashMap<u64,bool>,
    missing:HashMap<u64,u32>,
    told:HashSet<(usize,u64)>,
}
/// The page test of `st_attachment` (scene.wgsl), on the page's first level. `full` = the value of an opaque texel (128 or 255).
pub(super) fn signed(w:usize,h:usize,texel:impl Fn(usize,usize)->[u8;4])->bool {
    if w!=h || (w!=128 && w!=512) {return false;}
    let at=|u:f32,v:f32|texel((u*w as f32) as usize,(v*h as f32) as usize);
    let (a,b,c)=(at(0.125,0.375),at(0.675,0.835),at(42.5/128.,65.5/128.));
    let full=if a[3]>128 {255.}else{128.};
    let part=|p:[u8;4]|f32::from(p[3])/full;
    let top=|p:[u8;4]|p[..3].iter().copied().max().unwrap_or(0);
    let far=|p:[u8;4],q:[f32;3]|(0..3).map(|k|(f32::from(p[k])-q[k]).powi(2)).sum::<f32>().sqrt();
    let reflective=far(a,[244.,239.,221.])<4. && far(b,[0,1,2].map(|k|f32::from(a[k])))<2.55 && part(c)<0.32;
    let layered=(part(c)*255.-96.).abs()<2. && part(a)>0.98 && part(b)>0.98 && top(a).max(top(b))<84;
    reflective || layered
}
impl Handed {
    pub fn clear(&mut self){self.now.clear();}
    /// Every live body, before anybody has decided about it.
    pub fn note(&mut self,a:&Live<'_>,hero:Option<[f32;3]>) {
        if self.told.contains(&(self.level,a.id)) {return;}
        let near=hero.is_some_and(|h|(0..3).map(|k|(a.origin[k]-h[k]).powi(2)).sum::<f32>()<1.94*1.94);
        let cut=near && a.costume_crc==0 && self.pages.get(&a.id).copied().unwrap_or_else(||{
            let keys=a.class.mesh.faces.iter().map(|f|f.0&rac_formats::mobies::KEY_MASK).collect::<HashSet<_>>();
            let hit=keys.iter().filter_map(|k|a.textures.get(k)).any(|t|t.rgba.len()==t.w*t.h && signed(t.w,t.h,|x,y|t.rgba[y*t.w+x]));
            // Pages still on their way: asked again.
            if keys.iter().all(|k|a.textures.contains_key(k)) {self.pages.insert(a.id,hit);}
            hit
        });
        self.now.push((a.slot,a.id,a.class_id,cut));
    }
    /// After the upload. `ours`: the new renderer draws this slot.
    pub fn check(&mut self,scene:&Scene,ours:impl Fn(usize)->bool) {
        let runs=|s:usize|scene.slot_runs.get(s).is_some_and(|r|r.iter().any(|x|x.2>0));
        for (id,class,why) in self.verdict(runs,ours) {
            eprintln!("handed back and drawn by nobody: {id:016x} class {class:x} level {} ({why})",self.level);
        }
    }
    fn verdict(&mut self,runs:impl Fn(usize)->bool,ours:impl Fn(usize)->bool)->Vec<(u64,u32,&'static str)> {
        let mut lost=HashMap::<u64,(u32,&'static str)>::new();
        let mut seen=HashSet::new();
        for &(slot,id,class,cut) in &self.now {
            if ours(slot) || (runs(slot) && !cut) {seen.insert(id);}
            else {lost.insert(id,(class,if cut {"the material library deletes it beside the hero"}else{"no triangles in the old draw"}));}
        }
        lost.retain(|id,_|!seen.contains(id));
        self.missing.retain(|id,_|lost.contains_key(id));
        let mut out=Vec::new();
        for (id,(class,why)) in lost {
            let n=self.missing.entry(id).or_default();
            *n+=1;
            if *n>=PATIENCE && self.told.insert((self.level,id)) {out.push((id,class,why));}
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The helmet's page as measured: 512 x 512, opaque dark leather, (42.5, 65.5) of 128 at alpha 48 of 128.
    fn page(w:usize,scale:u32)->impl Fn(usize,usize)->[u8;4] {
        move |x,y|{
            let hole=(x*128/w,y*128/w)==(42,65);
            [30,28,27,(if hole {48}else{128}*scale).min(255) as u8]
        }
    }
    #[test]
    fn the_helmets_page_is_recognised() {
        assert!(signed(512,512,page(512,1)) && signed(128,128,page(128,1)));
        assert!(signed(512,512,page(512,2)));
        assert!(!signed(1024,1024,page(1024,1)) && !signed(512,1024,page(512,1)), "other sizes and a page with a companion below it stay");
        assert!(!signed(512,512,|_,_|[30,28,27,128]) && !signed(512,512,|x,y|{let p=page(512,1)(x,y);[200,p[1],p[2],p[3]]}));
    }
    #[test]
    fn one_line_per_body_and_level_after_a_while() {
        let mut h=Handed{level:2,now:vec![(1,7,0x50a,true),(2,8,1,false),(3,9,1,true),(4,10,1,false)],..Default::default()};
        let mut lines=Vec::new();
        for _ in 0..200 {lines.extend(h.verdict(|s|s!=4,|s|s==3));}
        lines.sort_unstable();
        assert_eq!(lines.iter().map(|l|l.0).collect::<Vec<_>>(),[7,10]);
        h.level=3;
        assert_eq!((0..60).map(|_|h.verdict(|_|true,|_|false).len()).sum::<usize>(),2, "7 and 9 on the next level");
    }
    #[test]
    fn a_body_seen_in_between_starts_again() {
        let mut h=Handed{now:vec![(1,7,1,true)],..Default::default()};
        for k in 0..400 {assert!(h.verdict(|_|true,|_|k%40==0).is_empty());}
    }
}
