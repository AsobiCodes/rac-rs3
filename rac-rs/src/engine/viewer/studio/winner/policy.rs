//! Decide once per immutable class before signed spans, ordered draws or skin allocation.
use crate::viewer::studio::snapshot::Live;
use std::collections::{HashSet,HashMap};
#[derive(Default)]
pub(super) struct Policy {
    versions:HashMap<u32,u8>, moving:HashSet<u32>,
    // Invalidate only when a second actual RAM animation frame arrives.
    animated:HashMap<(u64,usize),bool>,
    shared_tail:HashMap<(u64,usize),bool>,
    retained:HashSet<u32>, required:HashSet<u32>, pub raw:bool,
    veil:super::crowd::veil::Known,
    level:usize,picture_control:bool,control:bool, allow_head:bool, report_counts:bool,
}
// Source already held by the policy below. The switch is opt-in and
// partial routing requires a fresh proof at upload time.
pub(super) fn mixed_fixture(id:u64)->bool{
    id==0x58cd_a084_e472_9a3f && crate::devtune::f32("winner_split_material",0.)>0.5
}
impl Policy {
    pub fn changed(&mut self, key:u32) {
        let n=self.versions.entry(key).or_default();
        *n=n.saturating_add(1);
        if *n==2 && self.moving.insert(key) {self.animated.clear();}
    }
    pub fn configure(&mut self, _level:usize, _data:&[u8]) {
        self.level=_level;
        let test=std::env::var_os("RAC_TEST_WINDOW").is_some();
        let flag=|name|test && std::env::var_os(name).is_some();
        self.raw=flag("RAC_E28_RAW");
        self.control=flag("RAC_E28_PROPS_CONTROL");
        self.picture_control=flag("RAC_E33_PICTURE_CONTROL");
        self.allow_head=flag("RAC_E28_HEAD_CONTROL");
        self.report_counts=flag("RAC_E28_COUNTS");
    }
    // Stop before both the picture adapter and signed-stream suppression.
    pub fn native_picture(&mut self,a:&Live<'_>)->bool {
        if self.picture_control {return false;}
        if matches!((self.level,a.id),
            (13,0x3e24_dfb9_ae5a_2248 | 0x589e_152f_659f_738d) |
            (5,0xe38c_2629_5d0e_7905)) {
            self.retained.insert(a.record);
            return true;
        }
        false
    }
    /// Page `key` has the class `now` (crowd/veil.rs).
    pub(super) fn forget(&mut self,key:u32,now:super::crowd::veil::Cover){self.veil.forget(key,now);}
    pub(super) fn uses(&self,key:u32)->bool{self.veil.uses(key)}
    pub(super) fn reset_keys(&mut self){
        self.shared_tail.clear();
        self.veil.clear();
        self.versions.clear();
        self.moving.clear();
        self.animated.clear();
    }
    pub fn clear(&mut self){self.retained.clear();self.required.clear();}
    pub fn retain(&mut self,a:&Live<'_>,scroll:bool)->bool {
        // The transparent packet has no final live depth for a fractional
        // actor. Keep its opaque and ordered parts on the same host walk.
        if crate::viewer::gpu::coverage::enabled() && a.costume_crc==0 && !a.additive && a.alpha<96 {
            self.retained.insert(a.record);
            return true;
        }
        if super::backend::actor_requires_host_with_picture(a.id,false) {
            // [P88 HELMET] The pilot's helmet: the old draw deletes it beside the hero (`st_attachment`), so its detailed body is drawn here.
            // Its PS2 body has an opaque visor that would lie black over his face.
            if (a.detailed || self.allow_head) && a.id==0x7f5747e8bea34c02 {return false;}
            self.required.insert(a.record);
            return true;
        }
        if self.control || a.costume_crc!=0 {return false;}
        // Preserve the host material, including the occluded grille in the
        // painted housing and the authored teal lamps on the Florana approach.
        if !mixed_fixture(a.id) && matches!((self.level,a.id),(5,0x58cd_a084_e472_9a3f) |
            (1,0x111e_4daa_93f3_7b30 | 0x7d59_7525_c9bc_dab8)){
            self.retained.insert(a.record);
            return true;
        }
        // A self-lit base colour or a tinted tail does not imply a display.
        // Match the armory UV chart used by Crowd, including root gadgets.
        let class=a.class;
        if class.mesh.uvs.first().is_some_and(|&[u,v]| {
            ((1034.0..1069.0).contains(&u) || (10.0..45.0).contains(&u))
                && (-45.0.. -9.0).contains(&v)
        }) {return false;}
        // A rigid fixture can use one local material for both its body and
        // its live colour tail. Splitting the page into paint and a generic
        // diode loses the original surface response across that boundary.
        // Leave this draw with Studio, which has the current game colour,
        // surface row and aperture. Skinned actors still use painted pages.
        let shared = a.tint.is_some() && a.alpha == 128 && !a.additive
            && a.pose.is_none_or(|pose| pose.len() <= 1)
            && class.colour_start > 0 && class.colour_start < class.mesh.positions.len()
            && *self.shared_tail.entry((a.id,std::sync::Arc::as_ptr(class) as usize))
                .or_insert_with(|| super::admission::local_tail(a).is_some_and(|key| {
                    class.mesh.faces.iter().any(|&(material, face)| {
                        material == key && face.iter().all(|&i| (i as usize) < class.colour_start)
                    })
                }));
        let lit=shared || scroll || (!self.moving.is_empty() &&
            *self.animated.entry((a.id,std::sync::Arc::as_ptr(class) as usize)).or_insert_with(||
                class.mesh.faces.iter().any(|&(m,_)|self.moving.contains(&(m&rac_formats::mobies::KEY_MASK)))));
        let lit=lit || self.veil.of(a)==super::crowd::veil::Veil::All;
        if lit {self.retained.insert(a.record);}
        lit
    }
    /// Glass in a part of the body: only the split live copy may be drawn, never the room packet's solid one.
    pub fn split(&mut self,a:&Live<'_>)->bool{self.veil.of(a)==super::crowd::veil::Veil::Part}
    pub fn report(&self){
        if self.report_counts && crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed)==400 {
            eprintln!("cast policy: required={} material={} records={:x?}",self.required.len(),self.retained.len(),self.retained);
        }
    }
}
