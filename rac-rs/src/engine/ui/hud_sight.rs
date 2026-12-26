// [UI-H]
//! Orbit sight ink. The game supplies all four live corners, signal and opacity.
//! Eight cells in one immutable atlas so a lock change never replaces GPU art.
use crate::overlay::hud_icon::Icon;
use rac_formats::level::Texture;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Shape { Ring, Wide, Dial, Cross, Focus, Target, Direct, Lock }
use Shape::*;

const SIDE: usize = 256;
const SHAPES: [Shape; 8] = [Ring, Wide, Dial, Cross, Focus, Target, Direct, Lock];

// Distances in a 128-unit square. Each stroke has a dark keyline on both
// edges. Keep the centre aperture empty even on the smallest direct sight.
fn ink(shape: Shape, u: f32, v: f32) -> [u8; 4] {
    let (x, y) = (u.abs(), v.abs());
    let (lo, hi) = (x.min(y), x.max(y));
    let r = (x*x+y*y).sqrt();
    let arc = |radius:f32, width:f32, gap:f32| ((r-radius).abs()-width).max(gap-lo);
    let ticks = |start:f32, end:f32, width:f32| (lo-width).max(start-hi).max(hi-end);
    let chevron = |at:f32, width:f32| ((hi+lo-at).abs()*0.707-width).max(lo-8.);
    let (rim, core) = match shape {
        Ring => (arc(53.,1.65,5.), ticks(45.,60.,1.65)),
        Wide => {
            // The producer turns the long axis by a quarter turn.
            let outer = ((r-47.).abs()-3.).max(32.-y).min(((r-56.).abs()-1.).max(46.-y));
            let inner = ((r-24.).abs()-1.6).max(10.-y).min((x-1.6).max(17.-y).max(y-30.));
            (outer,inner)
        }
        Dial => (arc(50.,2.,4.).min(arc(57.,0.9,12.)), arc(29.,1.5,3.).min(ticks(39.,53.,1.5))),
        Cross => (arc(48.,1.8,5.),ticks(40.,60.,2.).min(ticks(5.,11.,1.25))),
        Focus => (arc(51.,2.8,7.).min(arc(57.,1.,18.)),arc(11.,1.5,2.).min(ticks(11.,19.,1.4))),
        Target => {
            let tri = |d:f32| (0.866*x+0.5*v-d).max(-v-d);
            ((tri(25.).abs()-2.3).max(4.-x),tri(12.).abs()-1.7)
        }
        Direct => (ticks(21.,56.,4.),ticks(13.,27.,2.6)),
        Lock => (arc(47.,2.6,9.).min(chevron(41.,2.4)),ticks(6.,15.,1.8)),
    };
    let d = rim.min(core);
    let a = ((2.65-d)*2.).clamp(0.,1.);
    let weight = ((0.25-d)*2.).clamp(0.,1.);
    let bright = if core < rim { [250.,253.,255.] } else { [77.,235.,255.] };
    let channel = |k:usize| {
        let low = [4.,15.,33.][k];
        (low+(bright[k]-low)*weight+0.5) as u8
    };
    [channel(0),channel(1),channel(2),(255.*a+0.5) as u8]
}

fn atlas() -> Arc<Texture> {
    static ART: OnceLock<Arc<Texture>> = OnceLock::new();
    ART.get_or_init(|| {
        let (w,h) = (SIDE*4,SIDE*2);
        let mut rgba = vec![[0;4];w*h];
        for (i,pixel) in rgba.iter_mut().enumerate() {
            let (x,y) = (i%w,i/w);
            let unit = |v:usize| (v%SIDE) as f32*0.5-63.75;
            *pixel = ink(SHAPES[x/SIDE+4*(y/SIDE)],unit(x),unit(y));
        }
        Arc::new(Texture { w,h,rgba })
    }).clone()
}

pub fn sight(source:&Icon, shape:Shape, locked:bool) -> Icon {
    let i = shape as usize;
    let (x,y) = ((i%4) as f32/4., (i/4) as f32/2.);
    let [red,green,blue,a] = source.colour;
    // The white-to-green cycle is encoded by the red and blue channels.
    // Preserve independent red warnings. Opacity follows the packet to zero.
    let alert = locked || (red>green*1.5 && red>blue*1.5);
    let alpha = (a*1.8).min(1.);
    let colour = if alert {
        [3.25,0.31+green*0.34,0.22+blue*0.22,alpha]
    } else {
        [0.64+red*0.32,(0.65+green*0.27).min(1.13),0.84+blue*0.14,alpha]
    };
    Icon { texture:atlas(), corners:source.corners, uv:[x,y,x+0.25,y+0.5], colour }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apertures_and_gutters() {
        for s in SHAPES {
            assert_eq!(ink(s,0.,0.)[3],0);
            for j in -64..=64 {
                for edge in [-63.75,63.75] {
                    assert_eq!(ink(s,edge,j as f32)[3],0);
                    assert_eq!(ink(s,j as f32,edge)[3],0);
                }
            }
        }
    }
}
// [/UI-H]
