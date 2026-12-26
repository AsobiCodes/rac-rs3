//! `--form-scan MAPS OUTDIR`: how much the coarser forms of every body of a map are off at the distance where they come, without a window or
//! a game. A line a body and class, the worst first; the measure is always the strict one (same material, same side, both ways), whatever rule
//! the class has in the game, so a class with a looser rule shows up here. Pixels are those of a 2560 x 1440 picture, Draw distance High.
use super::{Packet,error::{self,FOCAL,Rule,classes,scale}};
use std::collections::{BTreeMap,HashMap};
/// What is over by less than this counts as within the limit (the numbers are rounded on their way).
const SLACK:f32=1.02;

/// A form (triangles, local error) and the nearest depth it is drawn at, at a scale of 1 or of the placement.
struct Step {tris:u32,off:f32}
#[derive(Default)]
struct Body {class:String,name:String,count:usize,over:usize,packet:[f32;2],now:f32,form:usize,from:f32,size:f32,at:[f32;3],tris:Vec<u32>}

fn px(off:f32,depth:f32,size:f32)->f32 {
    // Nothing can be off by more than the body is large.
    if depth>=1e8 {0.} else {off.min(size)*FOCAL/depth.max(0.1)}
}
impl Packet {
    /// The strict errors of the packet's own forms, asked before `prepare_detail`, and the switch depths as they stand in the packet.
    pub(in crate::viewer) fn form_scan_before(&self,data:&scene_winner::Data)->Option<(HashMap<usize,[f32;2]>,Vec<[f32;2]>)> {
        Some((error::measure(data,&|_|Rule::Whole)?,self.rows.iter().map(|r|[r[20],r[21]]).collect()))
    }
    /// The strict errors of our own forms (between.rs), per group from the finest on.
    fn own_steps(&self,data:&scene_winner::Data)->Option<HashMap<usize,Vec<Step>>> {
        use rayon::prelude::*;
        let v:&[[f32;8]]=bytemuck::try_cast_slice(data.get("vertices")?).ok()?;
        let ix:&[u32]=bytemuck::try_cast_slice(data.get("indices")?).ok()?;
        let batches:Vec<[u32;4]>=data.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
        let faces=|k:usize|{let [a,n,m,_]=*batches.get(k)?;ix.get(a as usize..(a+n+m) as usize)};
        let list:Vec<(usize,usize,usize)>=self.moved.iter().map(|(&f,&(to,n))|(f,to,n)).collect();
        Some(list.par_iter().map(|&(first,to,n)|(first,(1..n.saturating_sub(2)).map(|t|{
            let off=faces(to).zip(faces(to+t)).and_then(|(full,form)|error::between(v,full,form,Rule::Whole)).unwrap_or(f32::INFINITY);
            Step {tris:(batches[to+t][1]+batches[to+t][2])/3,off}
        }).collect())).collect())
    }
    pub(in crate::viewer) fn form_scan(&self,data:&scene_winner::Data,map:usize,(errors,old):&(HashMap<usize,[f32;2]>,Vec<[f32;2]>))->Option<Vec<String>> {
        let limit=super::step_limit()*SLACK;
        let own=self.own_steps(data)?;
        let batches:Vec<[u32;4]>=data.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
        let tris=|k:usize|batches.get(k).map_or(0,|b|(b[1]+b[2])/3);
        let mut name=vec![String::new();self.rows.len()];
        for (id,l) in std::str::from_utf8(data.get("instances.tsv")?).ok()?.lines().skip(1).enumerate() {
            let w:Vec<&str>=l.split_whitespace().collect();
            if let (Some(n),[_,asset,mesh,..])=(name.get_mut(id),&w[..]) {*n=format!("{asset}:{mesh}");}
        }
        for (&from,&to) in &self.replaced {if let Some(n)=name.get(from).cloned() && let Some(t)=name.get_mut(to) {*t=format!("new_{n}");}}
        let class=classes(self);
        let mut table:BTreeMap<(String,usize),Body>=BTreeMap::new();
        for (id,row) in self.rows.iter().enumerate() {
            if row[22]<=1. || row[23]<0. || self.replaced.contains_key(&id) {continue;}
            let first=row[15] as usize;
            let (scale,size)=(scale(row),2.*row[16].max(row[17]).max(row[18]));
            let e=errors.get(&first).copied().unwrap_or([0.;2]);
            let b=table.entry((class[id].clone(),first)).or_insert_with(||Body {class:class[id].clone(),name:name[id].clone(),
                tris:(0..row[22] as usize).map(|k|tris(first+k)).chain(own.get(&first).into_iter().flatten().map(|s|s.tris)).collect(),..Default::default()});
            b.count+=1;
            // A form counts only where it is drawn: the middle one not when the far one comes first.
            let shown=|d:[f32;2]|[if d[0]<d[1] || row[22]<3. {px(e[0]*scale,d[0],size)} else {0.},if row[22]>2. {px(e[1]*scale,d[1],size)} else {0.}];
            let before=shown(old[id]);
            for k in 0..2 {b.packet[k]=b.packet[k].max(before[k]);}
            let now=shown([row[20],row[21]]);
            let mut worst=[(1,now[0],row[20]),(2,now[1],row[21])].into_iter().fold((0,0.,0.),|a,b|if b.1>a.1 {b} else {a});
            if let (Some(steps),Some(&(to,n)))=(own.get(&first),self.moved.get(&first)) {
                for (t,s) in steps.iter().enumerate() {
                    let from=f32::from_bits(self.cuts.line(to+n+t)[0])*scale;
                    if from>=row[20].min(row[21]) {continue;}
                    let p=px(s.off*scale,from,size);
                    if p>worst.1 {worst=(3+t,p,from);}
                }
            }
            b.over+=usize::from(worst.1>limit);
            if worst.1>b.now {(b.now,b.form,b.from,b.size,b.at)=(worst.1,worst.0,worst.2,size,[row[12],row[13],row[14]]);}
        }
        let mut list:Vec<Body>=table.into_values().collect();
        list.sort_by(|a,b|b.now.total_cmp(&a.now).then(b.packet[0].max(b.packet[1]).total_cmp(&a.packet[0].max(a.packet[1]))));
        let sum=|f:&dyn Fn(&Body)->usize|list.iter().map(f).sum::<usize>();
        let bad=|b:&&Body|b.packet[0].max(b.packet[1])>limit;
        eprintln!("form scan: map {map}: {} bodies with coarser forms ({} placements); over {limit:.2} px at the packet's distances {} bodies ({} placements), at ours {} bodies ({} placements), most {:.1} px",
            list.len(),sum(&|b|b.count),list.iter().filter(bad).count(),list.iter().filter(bad).map(|b|b.count).sum::<usize>(),
            list.iter().filter(|b|b.over>0).count(),sum(&|b|b.over),list.first().map_or(0.,|b|b.now));
        const FORMS:[&str;8]=["-","middle","far","own1","own2","own3","own4","own5"];
        let head="map\tclass\tbody\tplacements\tover the limit\tpx now\tform\tfrom m\tpx packet middle\tpx packet far\tsize m\tat\ttriangles (full, packet's, own)".to_owned();
        Some(std::iter::once(head).chain(list.iter().map(|b|format!("{map}\t{}\t{}\t{}\t{}\t{:.1}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.2}\t{:.1} {:.1} {:.1}\t{:?}",
            b.class,b.name,b.count,b.over,b.now,FORMS[b.form.min(7)],b.from,b.packet[0],b.packet[1],b.size,b.at[0],b.at[1],b.at[2],b.tris))).collect())
    }
}
