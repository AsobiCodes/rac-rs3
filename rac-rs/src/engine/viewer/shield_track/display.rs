//! Display-only interpolation. The game, water suppression, hit tests and
//! the simulation's effect feed always keep the raw fitted sphere.
use super::{WaterBatch,find,near_hero};
use std::sync::{Arc,Weak};

type Ball=([f32;3],f32);
type Batch=Vec<WaterBatch>;
pub type History=[(u64,Arc<Batch>)];

#[derive(Default)]
struct Sample {
    id:u64,
    batch:Weak<Batch>,
    ball:Option<Ball>,
}

#[derive(Default)]
pub(super) struct Motion {
    pair:[Sample;2],
    pub(super) shown:Option<Ball>,
}

impl Motion {
    fn sample(&mut self, field:u64, batches:&Arc<Batch>, raw:&[WaterBatch], ball:Ball, hero:[f32;3])->Option<Ball> {
        let slot=&mut self.pair[(field&1) as usize];
        if std::ptr::eq(batches.as_slice(),raw) {
            *slot=Sample{id:field,batch:Arc::downgrade(batches),ball:Some(ball)};
            return Some(ball);
        }
        // A field number alone can be reused across a reset. The weak
        // allocation identity also prevents stale results after a rewind.
        if slot.id==field && slot.batch.as_ptr()==Arc::as_ptr(batches)
            && let Some(v)=slot.ball && near_hero(v.0,v.1,hero) {return Some(v);}
        let (_,c,r)=find(batches,Some(hero))?;
        *slot=Sample{id:field,batch:Arc::downgrade(batches),ball:Some((c,r))};
        Some((c,r))
    }

    pub(super) fn blend(&mut self, fields:&History, target:u64, fraction:f32,
        raw:&[WaterBatch], current:Ball, hero:[f32;3])->Option<Ball> {
        if !(0.0..=1.0).contains(&fraction) || target==0 {return None;}
        let idx=fields.iter().position(|f|f.0==target)?;
        let prior=idx.checked_sub(1)?;
        if fields[prior].0!=target-1 {return None;}
        let b=self.sample(target,&fields[idx].1,raw,current,hero)?;
        let a=self.sample(target-1,&fields[prior].1,raw,current,hero)?;
        if !continuous(a,b) || !continuous(b,current) {return None;}
        let p=std::array::from_fn(|i|a.0[i]+fraction*(b.0[i]-a.0[i]));
        let r=a.1+fraction*(b.1-a.1);
        near_hero(p,r,hero).then_some((p,r))
    }
}

fn continuous(a:Ball,b:Ball)->bool {
    let radius=a.1.min(b.1);
    let travel=(0..3).map(|i|(a.0[i]-b.0[i]).powi(2)).sum::<f32>();
    (a.1-b.1).abs()<=0.125*radius && travel<=radius*radius
}
