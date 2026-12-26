//! Finished walls of a map in the player's cache folder: made once, read at every later visit.
use super::grid::Columns;
use super::plan::{Exit,Plan,Post};
use std::path::PathBuf;

/// Another planner, other files.
const MAKE:u64=1;
/// The parts of a packet that say what stands where, and the collision, as one number.
#[derive(Clone,Copy)]
pub struct Sum(u64);
impl Default for Sum {fn default()->Self {Self(0xcbf2_9ce4_8422_2325^MAKE)}}
impl Sum {
    pub fn word(&mut self,v:u64) {self.0=(self.0.rotate_left(5)^v).wrapping_mul(0x9e37_79b9_7f4a_7c15);}
    pub fn bytes(&mut self,b:&[u8]) {
        self.word(b.len() as u64);
        for c in b.chunks(8) {let mut w=[0;8];w[..c.len()].copy_from_slice(c);self.word(u64::from_le_bytes(w));}
    }
    /// Of large tables only every 64th piece of 64 bytes.
    pub fn some(&mut self,b:&[u8]) {
        self.word(b.len() as u64);
        for c in b.chunks(4096) {self.bytes(&c[..c.len().min(64)]);}
    }
    pub fn end(self)->u64 {self.0}
}
fn file(level:usize,chunk:usize)->PathBuf {
    std::env::var_os("RAC_GSGPU_CACHEDIR").map(PathBuf::from).unwrap_or_else(crate::pcopts::player_dir).join("walls").join(format!("{level}_{chunk}.bin"))
}
fn text(sum:u64,p:&Plan)->Vec<u8> {
    let mut o:Vec<u8>=Vec::with_capacity(24+p.posts.all.len()*28+p.exits.all.len()*24);
    o.extend(sum.to_le_bytes());
    for n in [p.posts.all.len(),p.exits.all.len()] {o.extend((n as u64).to_le_bytes());}
    let mut w=|v:u32|o.extend(v.to_le_bytes());
    for (q,at) in p.posts.all.iter().zip(&p.posts.at) {
        for v in [at[0] as u32,at[1] as u32,q.lo.to_bits(),q.hi.to_bits(),q.body,q.hole[0].to_bits(),q.hole[1].to_bits()] {w(v);}
    }
    for (e,at) in p.exits.all.iter().zip(&p.exits.at) {
        for v in [at[0] as u32,at[1] as u32,e.z.to_bits(),e.hi.to_bits(),e.to[0] as u16 as u32|(e.to[1] as u16 as u32)<<16,e.body] {w(v);}
    }
    let mut s=Sum::default();s.bytes(&o);
    o.extend(s.end().to_le_bytes());
    o
}
fn plan(b:&[u8],sum:u64)->Option<Plan> {
    let (b,end)=b.split_at_checked(b.len().checked_sub(8)?)?;
    let long=|i:usize|b.get(8*i..8*i+8).map(|v|u64::from_le_bytes(v.try_into().unwrap_or_default()));
    if long(0)?!=sum {return None;}
    let (n,m)=(long(1)? as usize,long(2)? as usize);
    if b.len()!=n.checked_mul(28)?.checked_add(m.checked_mul(24)?)?.checked_add(24)? {return None;}
    let mut s=Sum::default();s.bytes(b);
    if s.end().to_le_bytes()!=end {return None;}
    let (p,e)=b[24..].split_at(n*28);
    let w=|c:&[u8],i:usize|u32::from_le_bytes([c[4*i],c[4*i+1],c[4*i+2],c[4*i+3]]);
    let f=|c:&[u8],i:usize|f32::from_bits(w(c,i));
    let at=|c:&[u8]|[w(c,0) as i32,w(c,1) as i32];
    Some(Plan{
        posts:Columns::new(p.chunks_exact(28).map(|c|(at(c),Post{lo:f(c,2),hi:f(c,3),body:w(c,4),hole:[f(c,5),f(c,6)]})).collect()),
        exits:Columns::new(e.chunks_exact(24).map(|c|(at(c),Exit{z:f(c,2),hi:f(c,3),to:[w(c,4) as i16,(w(c,4)>>16) as i16],body:w(c,5)})).collect()),
        ..Plan::default()
    })
}
pub fn read(level:usize,chunk:usize,sum:u64)->Option<Plan> {plan(&std::fs::read(file(level,chunk)).ok()?,sum)}
/// Under another name first: a file that is there is whole.
pub fn write(level:usize,chunk:usize,sum:u64,p:&Plan) {
    let to=file(level,chunk);
    let new=to.with_extension("new");
    let done=to.parent().map_or(Ok(()),std::fs::create_dir_all).and_then(|()|std::fs::write(&new,text(sum,p))).and_then(|()|std::fs::rename(&new,&to));
    if let Err(e)=done {eprintln!("solid: map {level} chunk {chunk}: not kept: {e}");}
}
