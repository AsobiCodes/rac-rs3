//! Up to 48 pending pages (64 MiB).
//! The colour image stays in the pack's own budget. A miss, collision or
//! eviction runs the same integer resampler inline and never delays a draw.
use crate::texpack::hudrepl::HudImg;
use std::sync::{Arc,Weak,Mutex};
use std::collections::VecDeque;
pub(super) type Levels=Vec<Vec<[u8;4]>>;
enum Source {
    Colour(Weak<HudImg>),
    Companion(Vec<[u8;4]>),
}
impl Source {
    fn matches(&self, bytes: &[u8]) -> bool {
        match self {
            Self::Colour(img) => img.upgrade().is_some_and(|im| im.rgba.as_slice() == bytes),
            Self::Companion(pixels) => bytemuck::cast_slice::<_,u8>(pixels) == bytes,
        }
    }
}
struct Page { source:Source, key:(usize,usize,u32), levels:Arc<Levels> }
static PAGES:Mutex<VecDeque<Page>>=Mutex::new(VecDeque::new());
pub(crate) fn prepare(img:&Arc<HudImg>,at:crate::viewer::gpu::pixels::Epoch){
    let (w,h)=(img.w as usize,img.h as usize);
    if w<128 || h<128 || w*h*4!=img.rgba.len() || !super::super::requested(){return;}
    let src=bytemuck::cast_slice(&img.rgba);
    let _ = super::warm_cover(at,w,h,src);
    if super::bank::ready(at,src,w,h,false).is_some(){return;}
    let levels=generate(src,w,h);
    keep(Source::Colour(Arc::downgrade(img)), (w,h,crc32fast::hash(&img.rgba)), levels);
}

// Match crowd::halves before resampling. The two halves can arrive on different threads.
fn companion(src: &[[u8;4]]) -> Vec<[u8;4]> {
    src.iter().map(|&[r,g,b,a]| [r,g,b,a/2]).collect()
}

pub(crate) fn prepare_companion(src: &[[u8;4]],at:crate::viewer::gpu::pixels::Epoch) {
    let w=src.len().isqrt();
    if !(128..=1024).contains(&w) || w*w!=src.len() || !super::super::requested() {return}
    if super::bank::streaming() && super::bank::companion(at,src,w).is_some(){return;}
    let pixels=companion(src);
    if super::bank::ready(at,&pixels,w,w,false).is_some(){return;}
    let key=(w,w,crc32fast::hash(bytemuck::cast_slice(&pixels)));
    let levels=generate(&pixels,w,w);
    keep(Source::Companion(pixels),key,levels);
}

fn generate(src:&[[u8;4]],w:usize,h:usize)->Arc<Levels>{
    let mut levels=Levels::with_capacity(8);
    super::generate(src,w,h,|_,pixels|levels.push(pixels.to_vec()));
    Arc::new(levels)
}

fn keep(source:Source,key:(usize,usize,u32),levels:Arc<Levels>){
    if let Ok(mut pages)=PAGES.lock(){
        // At most eight owned source images (32 MiB), including unused guesses.
        if matches!(source, Source::Companion(_)) {
            let mut owned=pages.iter().enumerate().filter(|(_,p)|matches!(p.source,Source::Companion(_)));
            if let Some((first,_))=owned.next() && owned.count()>=7 {pages.remove(first);}
        }
        if pages.len()>=48 {pages.pop_front();}
        pages.push_back(Page{source,key,levels});
    }
}
pub(super) fn take(bytes:&[u8],w:usize,h:usize)->Option<Arc<Levels>>{
    if w<128 || h<128{return None;}
    let key=(w,h,crc32fast::hash(bytes));
    let mut pages=PAGES.lock().ok()?;
    let at=pages.iter().rposition(|p|p.key==key && p.source.matches(bytes))?;
    let page=pages.remove(at)?;
    let result=Arc::clone(&page.levels);
    pages.push_back(page);
    Some(result)
}

#[test]
fn companion_uses_the_uploaded_alpha_and_checks_every_byte() {
    let source=Source::Companion(companion(&[[1,2,3,255],[4,5,6,1]]));
    assert!(source.matches(&[1,2,3,127,4,5,6,0]));
    assert!(!source.matches(&[1,2,3,127,4,5,7,0]));
}
