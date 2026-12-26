//! Preserve the original material lookup for the live, local texture.
//! The last descriptor lane remains the pivot reference. Negative mask
//! values are private to the typed finish, never indices into the mask bank.
use rac_formats::level::Texture;
use crate::viewer::{studio,metalfx};

#[derive(Default)]
pub(super) struct Registry {
    level:Option<usize>,
    energy:Vec<f32>,
    audit:bool,
}
impl Registry {
    pub(super) fn new(level:usize,data:&[u8])->Self {
        if !studio::profile().and_then(|p|p.presets.get(&level)).is_some_and(|p|p.family==1 && !p.match_keys.is_empty()){
            return Self::default();
        }
        let energy=data.get(1040*16..).unwrap_or_default().chunks_exact(80).take(2048)
            .map(|r|f32::from_le_bytes(r[32..36].try_into().unwrap())).collect();
        Self{level:Some(level),energy,audit:std::env::var("RAC_GR_AUDIT").as_deref()==Ok("1")}
    }
    pub(super) fn encode(&self,key:u32,t:&Texture,page:u32,style:u32,prior:i32)->f32 {
        let Some(level)=self.level else {return prior as f32};
        let row=(studio::actor_surface(Some(level),Some(t))>>20)&2047;
        let Some(&energy)=self.energy.get(row as usize) else {return prior as f32};
        let mask=-4096.-row as f32;
        if self.audit {
            let hash=metalfx::texture_hash(t);
            eprintln!("GR_PAGE level={level} page={page} key={key:08x} hash={hash:016x} style={style} host={row} energy={energy} mask={mask}");
        }
        mask
    }
}
