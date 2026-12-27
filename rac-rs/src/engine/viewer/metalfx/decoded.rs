//! Precompute the expensive serial RGB identity on the pack's decoder.
//! Weak references never hold decoded pixels beyond the pack's own budget.
//! The sparse key only selects a candidate. Compare all bytes before reuse.
use crate::texpack::hudrepl::HudImg;
use std::sync::{Arc,Weak,Mutex,LazyLock};
use std::collections::HashMap;
type Key=(usize,usize,[u8;64]);
static READY:LazyLock<Mutex<HashMap<Key,(Weak<HudImg>,u64)>>>=LazyLock::new(Default::default);
fn key(b:&[u8],w:usize,h:usize)->Key {
    (w,h,std::array::from_fn(|i|b[(b.len()/65)*(i+1)+i%3]))
}
pub(super) fn identity(b:&[u8],w:usize,h:usize)->u64 {
    let mut hash=0xcbf29ce484222325u64;
    let mut byte=|c:u8|hash=(hash^u64::from(c)).wrapping_mul(0x100000001b3);
    for c in (w as u32).to_le_bytes().into_iter().chain((h as u32).to_le_bytes()){byte(c);}
    for rgb in b.chunks_exact(4){byte(rgb[0]);byte(rgb[1]);byte(rgb[2]);}
    hash
}
pub(crate) fn prepare(img:&Arc<HudImg>) {
    if img.rgba.len()<65536 || std::env::var_os("RAC_STUDIO_DIR").is_none(){return;}
    let (w,h)=(img.w as usize,img.h as usize);
    let id=identity(&img.rgba,w,h);
    if let Ok(mut map)=READY.lock() {
        if map.len()>=4096{map.retain(|_,(im,_)|im.strong_count()!=0);}
        if map.len()<4096{map.insert(key(&img.rgba,w,h),(Arc::downgrade(img),id));}
    }
}
/// `identity` of a picture that no decoder prepared (a page with its companion, one the pack has let go of): kept by a sum over all its bytes,
/// so that the same picture is not read byte by byte again (2.5 ns a texel). RAC_TUNE hash_kept=0: read each time.
pub(super) fn kept(b:&[u8],w:usize,h:usize)->u64 {
    static KEPT:LazyLock<Mutex<HashMap<(usize,usize,u32),u64>>>=LazyLock::new(Default::default);
    if b.len()<65536 || crate::devtune::f32("hash_kept",1.)<0.5 {return identity(b,w,h);}
    let at=(w,h,crc32fast::hash(b));
    let had=KEPT.lock().ok().and_then(|m|m.get(&at).copied());
    if let Some(id)=had {return id;}
    let id=identity(b,w,h);
    if let Ok(mut m)=KEPT.lock() {
        if m.len()>=4096 {m.clear();}
        m.insert(at,id);
    }
    id
}
pub(super) fn lookup(b:&[u8],w:usize,h:usize)->Option<u64> {
    if b.len()<65536{return None;}
    let (img,id)=READY.lock().ok()?.get(&key(b,w,h))?.clone();
    (img.upgrade()?.rgba.as_slice()==b).then_some(id)
}
