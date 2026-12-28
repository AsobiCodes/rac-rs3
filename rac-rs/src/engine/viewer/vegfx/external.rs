//! Optional Lush family. Keep every live instance, rank, sway and tint.
mod clip;
use super::{VegVertex,VegInst,ModelCpu,KIND_BLADE,KIND_LEAF,GatedQueue};
#[derive(Default)]
struct Tier { lo:f32, hi:f32, slots:Vec<usize>, tris:usize }
impl Tier {
    fn variant(&self,phase:f32)->usize {
        let n=self.slots.len();
        let j=(phase*(n as f32/std::f32::consts::TAU)) as usize;
        j.min(n-1)
    }
}
pub(super) struct Kit {
    bounds:Vec<clip::Bounds>,
    projected:Vec<clip::Projection>,
    variants:Vec<[u8;3]>,
    tiers:[[Tier;3];3], families:Vec<Option<usize>>, source:Vec<VegInst>,
    bins:Vec<Vec<usize>>, jobs:Vec<(usize,usize,usize)>, offers:Vec<Vec<(usize,usize)>>,pub(super) packed:Vec<VegInst>,
}
impl Kit {
    pub(super) fn install(v:&mut Vec<VegVertex>,i:&mut Vec<u32>,m:&mut Vec<ModelCpu>,plants:&[VegInst],cells:&[super::Cell],blades:bool,leaves:bool)->Option<Self>{
        let dir=std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_LUSH_KIT")?);
        let read=|name:&str|{
            let p=dir.join(name);
            if !(1..=16<<20).contains(&crate::slim::size(&p).ok()?){return None;}
            crate::slim::read(p).ok()
        };
        let (vb,ib,table)=(read("vertices.bin")?,read("indices.bin")?,read("models.tsv")?);
        let verts:&[VegVertex]=bytemuck::try_cast_slice(&vb).ok()?;
        let ids:&[u32]=bytemuck::try_cast_slice(&ib).ok()?;
        if bytemuck::cast_slice::<_,f32>(verts).iter().any(|a|!a.is_finite() || a.abs()>32.)
            || ids.iter().any(|&a|a as usize>=verts.len()){return None;}
        let families:Vec<_>=m.iter().enumerate().map(|(slot,model)|match model.kind {
            KIND_BLADE if blades && slot<2=>Some(slot),
            KIND_LEAF if leaves=>Some(2), _=>None,
        }).collect();
        let mut tiers:[[Tier;3];3]=Default::default();
        let mut extra=Vec::new();
        let clipping=clip::enabled();
        let mut bounds=if clipping {vec![clip::Bounds::default();m.len()]} else {vec![]};
        for row in std::str::from_utf8(&table).ok()?.lines().skip(1) {
            let c:Vec<_>=row.split('\t').collect();
            let f=match *c.first()? {"grass"=>0,"flowers"=>1,"leaf"=>2,"fern"|"weed"=>continue,_=>return None};
            let num=|n:usize|c.get(n)?.parse::<usize>().ok();
            let tier=tiers[f].get_mut(num(2)?)?;
            let (start,count)=(num(6)?,num(7)?);
            let stop=start.checked_add(count)?;
            let (lo,hi)=(c.get(9)?.parse::<f32>().ok()?,match *c.get(10)?{"-"=>f32::INFINITY,s=>s.parse().ok()?});
            let kind=if f==2{KIND_LEAF}else{KIND_BLADE};
            if num(1)?!=kind as usize || num(3)?!=tier.slots.len() || num(3)?>31 ||
                count%3!=0 || stop>ids.len() || count==0 || !(lo>=0. && hi>lo) ||
                (!tier.slots.is_empty() && (tier.lo!=lo || tier.hi!=hi || tier.tris!=count/3)){return None;}
            tier.lo=lo;tier.hi=hi;tier.tris=count/3;tier.slots.push(m.len()+extra.len());
            if clipping {bounds.push(clip::Bounds::indexed(verts,&ids[start..stop]));}
            extra.push(ModelCpu{kind,subs:vec![(None,(i.len()+start) as u32,count as u32)]});
        }
        if tiers.iter().any(|t|t.iter().any(|v|v.slots.is_empty()) || t[0].lo!=0. || t[2].hi.is_finite() ||
            t[0].hi!=t[1].lo || t[1].hi!=t[2].lo || t[2].tris>t[1].tris || t[1].tris>t[0].tris){return None;}
        // Phase and family are immutable for this kit. Save one index
        // per possible final tier (each table is capped at 32 entries).
        let mut variants=Vec::new();
        if clipping && crate::devtune::f32("plant_trim",0.)>0.5 {
            variants.resize(plants.len(),[0u8;3]);
            for c in cells {
                let Some(f)=families[c.model as usize] else {continue};
                let start=c.first as usize;
                for k in start..start+c.ranks.len() {
                    variants[k]=std::array::from_fn(|t| tiers[f][t].variant(plants[k].b[3]) as u8);
                }
            }
        }
        let base=v.len() as u32;
        v.extend_from_slice(verts);i.extend(ids.iter().map(|n|n+base));m.extend(extra);
        eprintln!("veg: grouped Lush kit {}",dir.display());
        Some(Self{bounds,projected:vec![],variants,tiers,families,source:plants.to_vec(),bins:vec![Vec::new();m.len()],jobs:vec![],offers:vec![Vec::new();160],packed:vec![]})
    }
    pub(super) fn group(&mut self,q:&GatedQueue,buffer:&wgpu::Buffer,draws:&mut Vec<(u32,u32,u32)>,eye:[f32;3],vp:&[[f32;4];4],uni:&super::VegU,no_burn:bool,trim:bool,selective:bool){
        let _span=crate::viewer::profile::span("lush_group");
        let (mut budget,mut reserved,mut desired)=(0usize,0usize,0usize);
        let margin:[f32;2]=std::array::from_fn(|r|0.615*(0..3).map(|k|vp[k][r]*vp[k][r]+vp[k][3]*vp[k][3]).sum::<f32>().sqrt());
        let reach=crate::devtune::f32("lush_play_scale",1.).clamp(0.25,1.);
        let mut filter=if (no_burn || selective) && !self.bounds.is_empty() && (trim || crate::devtune::f32("plant_clip",0.)>=0.5) {
            clip::Frame::new(vp,eye,uni,draws)
        } else {None};
        self.jobs.clear();
        self.projected.clear();
        let cache=trim && filter.is_some() && self.variants.len()==self.source.len();
        for (m,first,n) in draws.drain(..){
            let Some(f)=self.families[m as usize] else {
                self.bins[m as usize].extend(first as usize..(first+n) as usize);
                continue;
            };
            let t=&self.tiers[f];
            for k in first as usize..(first+n) as usize {
                let a=self.source[k].a;
                let d2=(0..3).map(|j|(a[j]-eye[j]).powi(2)).sum::<f32>();
                let d=d2.sqrt();
                let clip=|r:usize|vp[0][r]*a[0]+vp[1][r]*a[1]+vp[2][r]*a[2]+vp[3][r];
                let outer=if cache {
                    let w=clip(3);
                    let xy=[clip(0).abs(),clip(1).abs()];
                    self.projected.push(clip::Projection{d2,d,w,xy});
                    xy[0]>w+margin[0] || xy[1]>w+margin[1]
                }else{(0..2).any(|r|clip(r).abs()>clip(3)+margin[r])};
                let tier=if outer || d>=t[1].hi*reach {2}else if d>=t[0].hi {1}else{0};
                desired+=t[tier].tris;
                self.jobs.push((tier,f,k));
                budget+=2*[70,122,32][f];
                reserved+=self.tiers[f][2].tris;
            }
        }
        if desired>budget {self.cap(eye,budget.saturating_sub(reserved));}
        // Every source still pays for its requested tier before any
        // exclusion. Only the final tier determines the variant and bounds.
        for (index,&(tier,f,k)) in self.jobs.iter().enumerate() {
            let t=&self.tiers[f][tier];
            let j=if cache {self.variants[k][tier] as usize}else{t.variant(self.source[k].b[3])};
            let slot=t.slots[j];
            if let Some(frame)=&mut filter {
                // Leaf positions never read the burn map or jet touches. For
                // blades prove every indexed root is clear before reusing skip.
                let bounds=&self.bounds[slot];
                let plant=&self.source[k];
                if (no_burn || f==2 || bounds.clear_of_burn(plant,uni))
                    && frame.skip(plant,bounds,f==2,t.tris,self.projected.get(index)){continue;}
            }
            self.bins[slot].push(k);
        }
        if let Some(frame)=filter {frame.report(self.jobs.len());}
        self.packed.clear();
        for (m,bin) in self.bins.iter_mut().enumerate() {
            if bin.is_empty(){continue;}
            draws.push((m as u32,self.packed.len() as u32,bin.len() as u32));
            self.packed.extend(bin.drain(..).map(|k|self.source[k]));
        }
        if !self.packed.is_empty(){q.write_buffer(buffer,0,bytemuck::cast_slice(&self.packed));}
    }
    // Reserve all far meshes first. Prefer spreading the play tier
    // over a larger patch before upgrading an individual tuft to close.
    fn cap(&mut self,eye:[f32;3],mut left:usize) {
        for (i,(tier,_,k)) in self.jobs.iter_mut().enumerate(){
            let wanted=std::mem::replace(tier,2);
            if wanted>=2{continue;}
            let d=self.projected.get(i).map_or_else(|| {
                let a=self.source[*k].a;
                (0..3).map(|j|(a[j]-eye[j]).powi(2)).sum::<f32>().sqrt()
            },|p|p.d);
            if d<0.8{continue;}
            for level in (wanted..2).rev(){
                let at=(d*if level==1{2.}else{6.5})as usize;
                if let Some(bin)=self.offers.get_mut(at){bin.push((i,level));}
            }
        }
        for bin in &mut self.offers {
            for (i,level) in bin.drain(..) {
                let (current,f,_)=&mut self.jobs[i];
                let t=&self.tiers[*f];
                let extra=t[level].tris-t[level+1].tris;
                if *current==level+1 && extra<=left {*current=level;left-=extra;}
            }
        }
    }
}
