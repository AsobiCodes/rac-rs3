//! Index immutable source records once, before live scene submission.
use std::collections::HashMap;
use std::sync::OnceLock;
pub(in crate::viewer) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC_GF_RESIDUAL").is_ok_and(|v| v=="1"))
}
pub(in crate::viewer) fn logging() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC_GF_LEDGER").is_ok_and(|v| v=="1"))
}
mod sources;
pub(in crate::viewer) use super::p5::Skin;
mod layers;
pub(in crate::viewer) use layers::order as order_layers;
mod detail;
pub(in crate::viewer) mod error;
mod between;
pub(in crate::viewer) use between::limit as step_limit;
mod ends;
mod lod_check;mod form_scan;
mod inside;
mod elsewhere;
mod moved;mod near;mod pick;mod closed;mod shell;mod round;mod plate;mod bodies;mod foot;
pub(in crate::viewer) use foot::Foot;
pub(in crate::viewer) use sources::{Packet,Alternate};
pub(in crate::viewer) use moved::{Cell,Guest};
#[derive(Default)]
pub(in crate::viewer) struct Ledger {
    pub map:usize,pub field:u64,pub submitted:usize,pub dropped:usize,
    pub classes:std::collections::BTreeMap<&'static str,usize>,
    pub reasons:std::collections::BTreeMap<&'static str,usize>,
}
impl Ledger {
    pub(in crate::viewer) fn begin(map:usize)->Option<Self>{
        if !logging() {return None;}
        let field=crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed);
        static FIELDS:OnceLock<Vec<u64>>=OnceLock::new();
        let wanted=FIELDS.get_or_init(||std::env::var("RAC_GF_FIELDS").unwrap_or_default()
            .split(',').filter_map(|s|s.parse().ok()).collect());
        (wanted.is_empty() || wanted.contains(&field)).then(||Self{map,field,..Self::default()})
    }
    pub(in crate::viewer) fn claim(&mut self,name:&'static str,n:usize){
        self.submitted+=n;
        *self.classes.entry(name).or_default()+=n;
    }
    pub(in crate::viewer) fn residual(&mut self,why:&'static str,n:usize){
        self.claim("residual",n);
        *self.reasons.entry(why).or_default()+=n;
    }
    pub(in crate::viewer) fn missing(&mut self, why:&str,mesh:usize,material:usize,page:u32,rect:[i32;4]){
        self.submitted+=1;
        self.dropped+=1;
        eprintln!("GF_DROP map={} field={} mesh={mesh} material={material} page={page} bounds={rect:?} reason={why}",self.map,self.field);
    }
    pub(in crate::viewer) fn finish(self){
        eprintln!("GF_RULES map={} field={} repair={} scope=submission-only visibility=GF_VIS requires_picture=true",
            self.map,self.field,enabled());
        debug_assert_eq!(self.submitted,self.dropped+self.classes.values().sum::<usize>());
        eprintln!("GF_FRAME map={} field={} submitted={} dropped={} classes={:?} reasons={:?}",self.map,self.field,self.submitted,self.dropped,self.classes,self.reasons);
    }
}
