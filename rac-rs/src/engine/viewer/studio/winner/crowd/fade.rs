//! A single independent layer for the last step of a character fade.
//! Retain the host when a page, pose or the draw-time modulation is ambiguous.
use super::{Crowd,Live,Scene,backend};

impl Crowd {
    pub(in crate::viewer::studio::winner) fn fade(
        &mut self,a:&Live<'_>,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,
        rows:&mut Vec<[f32;20]>,
    )->bool {
        if !self.general || !r.fade_supported() || a.alpha!=127 || a.additive || a.stretched {
            return false;
        }
        let c=&a.class;
        let typed=a.costume_crc!=0 || c.mesh.uvs.first().is_some_and(|&[u,v]| {
            (1105.0..1775.0).contains(&u) ||
            (((1034.0..1069.0).contains(&u) || (10.0..45.0).contains(&u)) && (-45.0.. -9.0).contains(&v))
        });
        if !typed || !c.flat.is_empty() || !c.mesh.colours.is_empty() {return false;}
        let first=self.live.len();
        self.place(a,r,q,rows);
        if self.live.len()==first {return false;}
        self.faded.insert(a.slot);
        true
    }

    pub(super) fn sort_fades(&mut self,scene:&Scene)->u32 {
        if self.faded.is_empty(){return 0;}
        let report=crate::devtune::f32("winner_report",0.)>0.5;
        let mut length=0;
        self.live.retain(|slot|{
            if !self.faded.contains(slot){return true;}
            let n=self.slots[slot].indices.len() as u32;
            let safe=scene.last_fade(*slot);
            if report {
                eprintln!("winner: last fade slot={slot} indices={n} complete={safe}");
            }
            if safe {length+=n;}
            safe
        });
        // Stable in each layer. Do this before comparing consecutive index streams.
        self.live.sort_by_key(|s|self.faded.contains(s));
        length
    }

    pub(in crate::viewer::studio::winner) fn faded(&self,slot:usize)->bool{
        self.covered.contains(&slot) && self.faded.contains(&slot)
    }

    pub(super) fn commit_fades(&mut self,r:&mut backend::Renderer,count:u32) {
        if count==0{return;}
        r.set_fade_count(count);
        if !self.reported_fade {
            eprintln!("winner: resident final fade layer {count} indices at 127/128");
            self.reported_fade=true;
        }
    }
}
