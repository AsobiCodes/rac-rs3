//! Optional Lush family. Keep every live instance, rank, sway and tint.
use super::{VegVertex,VegInst,ModelCpu,KIND_BLADE,KIND_LEAF,GatedQueue};
#[derive(Default)]
struct Tier { lo:f32, hi:f32, slots:Vec<usize>, tris:usize }
pub(super) struct Kit {
    tiers:[[Tier;3];3], families:Vec<Option<usize>>, source:Vec<VegInst>,
    bins:Vec<Vec<usize>>, jobs:Vec<(usize,usize,usize)>, offers:Vec<Vec<(usize,usize)>>,pub(super) packed:Vec<VegInst>,
}
impl Kit {
    pub(super) fn install(v:&mut Vec<VegVertex>,i:&mut Vec<u32>,m:&mut Vec<ModelCpu>,plants:&[VegInst],blades:bool,leaves:bool)->Option<Self>{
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
        let families=m.iter().enumerate().map(|(slot,model)|match model.kind {
            KIND_BLADE if blades && slot<2=>Some(slot),
            KIND_LEAF if leaves=>Some(2), _=>None,
        }).collect();
        let mut tiers:[[Tier;3];3]=Default::default();
        let mut extra=Vec::new();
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
            extra.push(ModelCpu{kind,subs:vec![(None,(i.len()+start) as u32,count as u32)]});
        }
        if tiers.iter().any(|t|t.iter().any(|v|v.slots.is_empty()) || t[0].lo!=0. || t[2].hi.is_finite() ||
            t[0].hi!=t[1].lo || t[1].hi!=t[2].lo || t[2].tris>t[1].tris || t[1].tris>t[0].tris){return None;}
        let base=v.len() as u32;
        v.extend_from_slice(verts);i.extend(ids.iter().map(|n|n+base));m.extend(extra);
        eprintln!("veg: grouped Lush kit {}",dir.display());
        Some(Self{tiers,families,source:plants.to_vec(),bins:vec![Vec::new();m.len()],jobs:vec![],offers:vec![Vec::new();160],packed:vec![]})
    }
    pub(super) fn group(&mut self,q:&GatedQueue,buffer:&wgpu::Buffer,draws:&mut Vec<(u32,u32,u32)>,eye:[f32;3],vp:&[[f32;4];4]){
        let _span=crate::viewer::profile::span("lush_group");
        let (mut budget,mut reserved,mut desired)=(0usize,0usize,0usize);
        let margin:[f32;2]=std::array::from_fn(|r|0.615*(0..3).map(|k|vp[k][r]*vp[k][r]+vp[k][3]*vp[k][3]).sum::<f32>().sqrt());
        let reach=crate::devtune::f32("lush_play_scale",1.).clamp(0.25,1.);
        self.jobs.clear();
        for (m,first,n) in draws.drain(..){
            for k in first as usize..(first+n) as usize {
                let Some(f)=self.families[m as usize] else {self.bins[m as usize].push(k);continue;};
                let a=self.source[k].a;
                let d2=(0..3).map(|j|(a[j]-eye[j]).powi(2)).sum::<f32>();
                let d=d2.sqrt();
                let t=&self.tiers[f];
                let clip=|r:usize|vp[0][r]*a[0]+vp[1][r]*a[1]+vp[2][r]*a[2]+vp[3][r];
                let outer=(0..2).any(|r|clip(r).abs()>clip(3)+margin[r]);
                let tier=if outer || d>=t[1].hi*reach {2}else if d>=t[0].hi {1}else{0};
                desired+=t[tier].tris;
                self.jobs.push((tier,f,k));
                budget+=2*[70,122,32][f];
                reserved+=self.tiers[f][2].tris;
            }
        }
        if desired>budget {self.cap(eye,budget.saturating_sub(reserved));}
        for &(tier,f,k) in &self.jobs {
            let t=&self.tiers[f][tier];
            let n=t.slots.len();
            let j=(self.source[k].b[3]*(n as f32/std::f32::consts::TAU)) as usize;
            self.bins[t.slots[j.min(n-1)]].push(k);
        }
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
            let a=self.source[*k].a;
            let d=(0..3).map(|j|(a[j]-eye[j]).powi(2)).sum::<f32>().sqrt();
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
