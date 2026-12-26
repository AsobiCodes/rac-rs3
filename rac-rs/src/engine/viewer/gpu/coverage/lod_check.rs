//! RAC_LOD_CHECK=FIELD[,FIELD..]: every body of the scenery in view at that field with its form, its size and what the form lacks, both in
//! pixels of the picture on the screen; the ones over the limit are listed and counted. The count has to be 0.
use super::{Packet,error::{FOCAL,all,classes,scale}};
use crate::viewer::Scene;
use std::sync::OnceLock;
fn fields()->&'static [u64] {
    static F:OnceLock<Vec<u64>>=OnceLock::new();
    F.get_or_init(||std::env::var("RAC_LOD_CHECK").unwrap_or_default().split(',').filter_map(|s|s.trim().parse().ok()).collect())
}
#[derive(Default)]
struct Class {forms:[usize;OWN+3],most:f32,over:usize}
/// The most forms of our own a group can have (between.rs).
const OWN:usize=5;
impl Packet {
    /// The form of a placement at this depth (visibility.wgsl `form`, without the waiting of a form that is already drawn) and what it lacks.
    fn form(&self,row:&[f32;24],near:f32,px:f32)->(usize,f32) {
        let first=row[15] as usize;
        if row[22]<=1. {return (0,0.);}
        let scale=scale(row);
        let e=self.errors.get(&first).copied().unwrap_or([0.;2]);
        if near>=row[21] {return (OWN+2,e[1]*scale);}
        if near>=row[20] {return (OWN+1,e[0]*scale);}
        if let Some(&(to,n))=self.moved.get(&first) {
            for t in (1..n-2).rev() {
                let from=f32::from_bits(self.cuts.line(to+n+t-1)[0]);
                if near>=from*scale {return (t,from*px/FOCAL*scale);}
            }
        }
        (0,0.)
    }
    pub(in crate::viewer) fn lod_check(&self,eye:[f32;3],[right,up,forward]:[[f32;3];3],tan:[f32;2],wide:f32,scene:&Scene) {
        static LAST:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(u64::MAX);
        use std::sync::atomic::Ordering::Relaxed;
        let field=crate::viewer::framecsv::FIELD.load(Relaxed);
        if !fields().contains(&field) || LAST.swap(field,Relaxed)==field {return;}
        let dot=|a:[f32;3],b:[f32;3]|a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
        let focal=wide*0.5/tan[0];
        let limit=super::step_limit();
        let pace=if self.paces>0. {self.paces} else {1.};
        let quality=pace*focal/FOCAL; // the Draw distance row alone
        let class=classes(self);
        let mut table:std::collections::BTreeMap<&str,Class>=Default::default();
        for (id,row) in self.rows.iter().enumerate() {
            if row[23]<0. || self.replaced.contains_key(&id) || self.hidden.contains(&(id as u32)) || self.away.hides(id as u32) {continue;}
            let c:[f32;3]=std::array::from_fn(|i|row[12+i]-eye[i]);
            let half=[row[16],row[17],row[18]];
            let reach=|a:[f32;3]|(0..3).map(|i|a[i].abs()*half[i]).sum::<f32>();
            let (z,d)=(dot(c,forward),reach(forward));
            if z+d<=0.1 || dot(c,right).abs()>(z+d)*tan[0]+reach(right) || dot(c,up).abs()>(z+d)*tan[1]+reach(up) {continue;}
            let near=(z-d).max(0.1);
            let (form,lacks)=self.form(row,near*pace,limit);
            let (size,off)=(2.*half.iter().fold(0f32,|a,b|a.max(*b))*focal/near,lacks*focal/near);
            let t=table.entry(&class[id]).or_default();
            t.forms[form]+=1;
            t.most=t.most.max(off.min(size));
            if off>limit*quality*1.01 && size>limit*quality {
                t.over+=1;
                if t.over<=6 {eprintln!("LOD_CHECK over: {} placement {id} at {:.1?} depth {near:.1} form {form}: {size:.0} px large, {off:.1} px off",class[id],&row[12..15]);}
            }
        }
        // Groups that stand in the PS2's own faces instead of this packet's.
        let mut groups=0;
        for g in self.switches.iter().filter(|g|g.active) {
            let c:[f32;3]=std::array::from_fn(|i|g.center[i]-eye[i]);
            let z=dot(c,forward);
            if z+g.radius<=0. || dot(c,right).abs()>(z+g.radius)*tan[0]+g.radius*1.3 {continue;}
            groups+=1;
            if groups<=6 {eprintln!("LOD_CHECK over: a group of {} pieces in the PS2's own faces at {:.1?}, {:.0} px large",g.ids.len(),g.center,2.*g.radius*focal/z.max(1.));}
        }
        let over=table.values().map(|t|t.over).sum::<usize>()+groups;
        for (name,t) in &table {
            eprintln!("LOD_CHECK {name}: full {}, own forms {:?}, middle {}, far {}; most off {:.2} px; over the limit {}",t.forms[0],&t.forms[1..=OWN],t.forms[OWN+1],t.forms[OWN+2],t.most,t.over);
        }
        eprintln!("LOD_CHECK field {field} rule {} limit {limit} px x {quality:.2}, {focal:.0} px a metre at one metre, live bodies drawn {}: OVER THE LIMIT {over} (groups in PS2 faces {groups})",
            all(),scene.props_drawn.iter().filter(|d|**d).count());
    }
}
