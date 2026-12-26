//! Up to 48 pending pages (64 MiB).
//! The original image stays in the pack's own budget. A miss, collision or
//! eviction runs the same integer resampler inline and never delays a draw.
use crate::texpack::hudrepl::HudImg;
use std::sync::{Arc,Weak,Mutex};
use std::collections::VecDeque;
type Levels=Vec<Vec<[u8;4]>>;
struct Page { source:Weak<HudImg>, key:(usize,usize,u32), levels:Arc<Levels> }
static PAGES:Mutex<VecDeque<Page>>=Mutex::new(VecDeque::new());
pub(crate) fn prepare(img:&Arc<HudImg>){
    let (w,h)=(img.w as usize,img.h as usize);
    if w<128 || h<128 || w*h*4!=img.rgba.len() || !super::super::requested(){return;}
    let mut levels=Levels::with_capacity(8);
    super::generate(bytemuck::cast_slice(&img.rgba),w,h,|_,pixels|levels.push(pixels.to_vec()));
    let key=(w,h,crc32fast::hash(&img.rgba));
    if let Ok(mut pages)=PAGES.lock(){
        if pages.len()>=48 {pages.pop_front();}
        pages.push_back(Page{source:Arc::downgrade(img),key,levels:Arc::new(levels)});
    }
}
pub(super) fn take(bytes:&[u8],w:usize,h:usize)->Option<Arc<Levels>>{
    if w<128 || h<128{return None;}
    let key=(w,h,crc32fast::hash(bytes));
    let mut pages=PAGES.lock().ok()?;
    let at=pages.iter().rposition(|p|p.key==key && p.source.upgrade().is_some_and(|im|im.rgba.as_slice()==bytes))?;
    let page=pages.remove(at)?;
    let result=Arc::clone(&page.levels);
    pages.push_back(page);
    Some(result)
}
