//! The effect and actor banks take eight mips of RGBA8 sRGB, at 512 square.
use rac_formats::level::Texture;
pub(super) fn upload(q:&crate::viewer::GatedQueue,bank:&wgpu::Texture,layer:u32,t:&Texture)->Option<()> {
    let (w,h)=(t.w as usize,t.h as usize);
    if w==0 || h==0 || w.checked_mul(h)?!=t.rgba.len() || layer>=bank.depth_or_array_layers(){return None;}
    let write=|k:u32,pixels:&[[u8;4]]| put(q,bank,layer,k,pixels);
    let bytes=bytemuck::cast_slice(&t.rgba);
    let pixels = crate::viewer::gpu::pixels::epoch();
    if let Some(levels)=bank::ready(pixels,&t.rgba,w,h,crate::viewer::gpu::pixels::local()).or_else(|| prepared::take(bytes,w,h)) {
        for (k,v) in levels.iter().enumerate(){write(k as u32,v);}
    } else {
        generate(&t.rgba,w,h,write);
    }
    Some(())
}
fn put(q:&crate::viewer::GatedQueue,bank:&wgpu::Texture,layer:u32,k:u32,pixels:&[[u8;4]]) {
    // [P88 MEMORY] On a small card the bank goes without its largest mips (upload.rs): those of this page are left out as well.
    let skip=(512/bank.width().clamp(1,512)).ilog2();
    if k<skip {return;}
    let n=512usize>>k;
    q.write_texture(wgpu::TexelCopyTextureInfo{texture:bank,mip_level:k-skip,
        origin:wgpu::Origin3d{x:0,y:0,z:layer},aspect:wgpu::TextureAspect::All},
        bytemuck::cast_slice(pixels),wgpu::TexelCopyBufferLayout{
            offset:0,bytes_per_row:Some(4*n as u32),rows_per_image:Some(n as u32)},
        wgpu::Extent3d{width:n as u32,height:n as u32,depth_or_array_layers:1});
}
/// Levels that are made already (early.rs).
pub(super) fn upload_levels(q:&crate::viewer::GatedQueue,bank:&wgpu::Texture,layer:u32,levels:&[Vec<[u8;4]>])->Option<()> {
    if layer>=bank.depth_or_array_layers(){return None;}
    for (k,v) in levels.iter().enumerate(){put(q,bank,layer,k as u32,v);}
    Some(())
}
pub(crate) use prepared::{prepare, prepare_companion};
mod prepared;
mod bank;
pub(in crate::viewer) mod repaint;
pub(crate) use super::crowd::scan::warm as warm_cover;
pub(in crate::viewer) mod early;
fn generate(src:&[[u8;4]],w:usize,h:usize,mut emit:impl FnMut(u32,&[[u8;4]])){
    use rayon::prelude::*;
    // [P89 PAGES] Larger than 512: the average of all texels that belong to the point, whatever the size (1254, 2048, 2560). Alpha is doubled first, so a half covered point stays half covered.
    // [SK PAGES] Smaller than 512 (the game's own page of a body without a large one): blended between the four texels around it, as the PS2 and
    // our other pass draw it. One texel a point gave hard squares 2 to 16 points wide.
    let smooth=crate::devtune::f32("smooth_pages",1.)>0.5;
    let (across,down)=(Taps::of(w,smooth),Taps::of(h,smooth));
    let mut image=vec![[0u8;4];512*512];
    image.par_chunks_mut(512).with_min_len(64).enumerate().for_each(|(y,dst)|{
        for (x,out) in dst.iter_mut().enumerate(){
            let mut sum=[0u32;4];let mut n=0;
            for (row,b) in down.at(y) {for (col,a) in across.at(x) {
                let (p,k)=(&src[row*w+col],a*b);
                n+=k;
                for c in 0..4 {sum[c]+=(u32::from(p[c])*[1,1,1,2][c]).min(255)*k;}
            }}
            *out=std::array::from_fn(|c|((sum[c]+n/2)/n) as u8);
        }
    });
    let mut next=vec![[0u8;4];256*256];
    for k in 0..8 {
        let n=512usize>>k;
        emit(k,&image[..n*n]);
        if k==7{break;}
        // A separate destination lets workers read the previous level
        // without overlapping another worker's output. Keep integer rounding.
        next.truncate(n*n/4);
        let reduce=|(y,dst):(usize,&mut [[u8;4]])|{
            for (x,pixel) in dst.iter_mut().enumerate(){
                let i=y*2*n+x*2;
                *pixel=std::array::from_fn(|c|((image[i][c] as u16+image[i+1][c] as u16+
                    image[i+n][c] as u16+image[i+n+1][c] as u16+2)/4) as u8);
            }
        };
        if n>=256 {next.par_chunks_mut(n/2).with_min_len(32).enumerate().for_each(reduce);}
        else {next.chunks_mut(n/2).enumerate().for_each(reduce);}
        std::mem::swap(&mut image,&mut next);
    }
}
/// The texels of one axis of `n` texels that make up a point of the 512, with their weights.
#[derive(Clone,Copy)]
enum Taps { Average(usize), One(usize), Blend(usize) }
impl Taps {
    fn of(n:usize,smooth:bool)->Self{if n>512 {Self::Average(n)} else if n<512 && smooth {Self::Blend(n)} else {Self::One(n)}}
    fn at(self,i:usize)->impl Iterator<Item=(usize,u32)>+Clone{
        let (first,count,n,late)=match self {
            Self::Average(n)=>(i*n/512,(i+1)*n/512-i*n/512,n,None),
            Self::One(n)=>((i*2+1)*n/1024,1,n,None),
            // The middle of the point in texels, in 1/1024; the page repeats, as the sampler does.
            Self::Blend(n)=>{let p=(i*2+1)*n+1024*n-512;(p/1024,2,n,Some((p%1024) as u32))}
        };
        (0..count).map(move|k|((first+k)%n,match late {None=>1,Some(f)=>if k==0 {1024-f} else {f}}))
    }
}
#[cfg(test)]
mod tests {
    use super::Taps;
    #[test]
    fn a_small_page_is_blended_and_a_large_one_averaged(){
        assert_eq!(Taps::of(128,true).at(0).collect::<Vec<_>>(),[(127,384),(0,640)]);
        assert_eq!(Taps::of(128,true).at(2).collect::<Vec<_>>(),[(0,896),(1,128)]);
        assert_eq!(Taps::of(128,false).at(2).collect::<Vec<_>>(),[(0,1)]);
        assert_eq!(Taps::of(512,true).at(7).collect::<Vec<_>>(),[(7,1)]);
        assert_eq!(Taps::of(1024,true).at(7).collect::<Vec<_>>(),[(14,1),(15,1)]);
    }
}
