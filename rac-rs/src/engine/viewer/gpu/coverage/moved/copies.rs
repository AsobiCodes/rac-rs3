//! What stands for which piece of the level, made once per scene for `Packet::take` (moved.rs). It went through every copy of the map again for
//! each piece the game hides: 1838 pieces at once on map 4 (109,494 copies) stood the picture still for 12 s. Same answers in the same order.
use std::collections::{HashMap,HashSet};

/// Sorted by the first number; a query gives the rest in the order the rows came in.
struct Table<T>(Vec<(u32,u32,T)>);
impl<T:Copy> Table<T> {
    fn new(rows:impl Iterator<Item=(usize,T)>)->Self {
        let mut v:Vec<_>=rows.enumerate().map(|(n,(k,t))|(k as u32,n as u32,t)).collect();
        v.sort_unstable_by_key(|r|(r.0,r.1));
        Self(v)
    }
    fn of(&self,key:usize)->&[(u32,u32,T)] {
        let Ok(key)=u32::try_from(key) else{return &[]};
        let from=self.0.partition_point(|r|r.0<key);
        &self.0[from..from+self.0[from..].partition_point(|r|r.0==key)]
    }
    /// For several keys: in the order the rows came in, not key by key.
    fn all<'a>(&self,keys:impl Iterator<Item=&'a usize>)->Vec<T> {
        let mut v:Vec<(u32,T)>=keys.flat_map(|&k|self.of(k)).map(|r|(r.1,r.2)).collect();
        v.sort_unstable_by_key(|r|r.0);
        v.into_iter().map(|r|r.1).collect()
    }
}
/// A piece number that means "none" (an ornament without a source of its own).
const NONE:usize=u32::MAX as usize;

pub(super) struct Copies {
    ties:Table<usize>,layers:Table<usize>,stands:Table<usize>,slots:Table<(usize,usize)>,groups:Table<usize>,
    /// Centre along x, place in the order, instance.
    ornaments:Vec<(f32,u32,usize)>,
}
impl Copies {
    /// `ties` = (tie, piece); `layers` = (piece, instance); `replaced` = (instance, what is drawn for it); `slots` = (piece, (layer, slot));
    /// `groups` = the instances of each far group; `x` = the centre of an instance along x.
    pub(super) fn new<'a>(ties:&[(usize,usize)],layers:impl Iterator<Item=(usize,usize)>,replaced:&HashMap<usize,usize>,
        slots:impl Iterator<Item=(usize,(usize,usize))>,groups:impl Iterator<Item=&'a [u32]>,x:impl Fn(usize)->f32)->Self {
        let layers=Table::new(layers);
        let mut ornaments:Vec<_>=layers.of(NONE).iter().map(|r|(x(r.2),r.1,r.2)).filter(|o|o.0.is_finite()).collect();
        ornaments.sort_unstable_by(|a,b|a.0.total_cmp(&b.0));
        Self{ties:Table::new(ties.iter().copied()),layers,stands:Table::new(replaced.iter().map(|(&src,&dst)|(dst,src))),slots:Table::new(slots),
            groups:Table::new(groups.enumerate().flat_map(|(n,ids)|ids.iter().map(move |&id|(id as usize,n)))),ornaments}
    }
    /// The source pieces of a tie.
    pub(super) fn pieces(&self,tie:usize)->HashSet<usize> {self.ties.of(tie).iter().map(|r|r.2).collect()}
    /// The copies the layers have of these pieces.
    pub(super) fn copies(&self,own:&HashSet<usize>)->Vec<usize> {self.layers.all(own.iter())}
    /// Everything `dst` is drawn for belongs to `mine`.
    pub(super) fn only_for(&self,dst:usize,mine:&HashSet<usize>)->bool {self.stands.of(dst).iter().all(|r|mine.contains(&r.2))}
    pub(super) fn slots(&self,own:&HashSet<usize>)->Vec<(usize,usize)> {self.slots.all(own.iter())}
    /// The far groups one of these is a member of, in their order.
    pub(super) fn groups(&self,ids:&[u32])->Vec<usize> {
        let mut v:Vec<usize>=ids.iter().flat_map(|&id|self.groups.of(id as usize)).map(|r|r.2).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// The ornaments that one of `boxes` holds (their extent along x; `holds` = box, instance). Who lies in a box has its centre in there too.
    pub(super) fn held(&self,boxes:impl Iterator<Item=[f32;2]>,holds:impl Fn(usize,usize)->bool)->Vec<usize> {
        let mut v:Vec<(u32,usize)>=Vec::new();
        for (n,[lo,hi]) in boxes.enumerate() {
            let from=self.ornaments.partition_point(|o|o.0<lo);
            v.extend(self.ornaments[from..].iter().take_while(|o|o.0<=hi).filter(|o|holds(n,o.2)).map(|o|(o.1,o.2)));
        }
        v.sort_unstable();
        v.dedup();
        v.into_iter().map(|o|o.1).collect()
    }
}
/// Without the engine: `rustc --test -O` on a file with `#[path="copies.rs"] mod copies;`.
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    type Key=(usize,usize,usize);
    /// A level like map 4: (centre, half) of each copy, the copies by layer, what stands in, the slots, the far groups, the ties.
    struct Level {at:Vec<[f32;6]>,layers:HashMap<String,HashMap<Key,usize>>,replaced:HashMap<usize,usize>,places:Vec<Vec<Option<Key>>>,groups:Vec<Vec<u32>>,ties:Vec<(usize,usize)>}
    fn level(copies:usize,ties:usize)->Level {
        let mut seed=7u64;
        let mut r=|n:usize|{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);(seed>>33) as usize%n};
        let mut l=Level{at:vec![],layers:HashMap::new(),replaced:HashMap::new(),places:vec![vec![];5],groups:vec![],ties:(0..ties).map(|t|(t,t+100)).collect()};
        l.ties.extend((0..ties/9).map(|t|(t*3,t+20000)));
        for id in 0..copies {
            l.at.push([r(8000) as f32*0.1,r(3000) as f32*0.1,r(300) as f32*0.1,0.1+r(9) as f32*0.3,0.1+r(9) as f32*0.3,0.1+r(9) as f32*0.3]);
            let k=r(5);
            let piece=match r(20) {0=>NONE,1=>20000+r(ties/9),_=>100+r(ties*2)};
            let key=(id,r(90),piece);
            l.layers.entry(format!("layer {k}")).or_default().insert(key,id);
            l.places[k].push((r(30)>0).then_some(key));
            if r(6)==0 {l.replaced.insert(id,r(copies));}
        }
        l.groups=(0..4000).map(|_|(0..1+r(12)).map(|_|r(copies) as u32).collect()).collect();
        l
    }
    /// Copies, those drawn alone for them, ornaments, slots, groups.
    type Answer=(Vec<usize>,Vec<bool>,Vec<usize>,Vec<(usize,usize)>,Vec<usize>);
    fn inside(l:&Level,b:usize,id:usize)->bool {(0..3).all(|j|l.at[id][j]-l.at[id][j+3]>=l.at[b][j]-9.*l.at[b][j+3] && l.at[id][j]+l.at[id][j+3]<=l.at[b][j]+9.*l.at[b][j+3])}
    fn old(l:&Level,own:&HashSet<usize>)->Answer {
        let raw:Vec<usize>=l.layers.values().flatten().filter(|(k,_)|own.contains(&k.2)).map(|(_,&id)|id).collect();
        let mut of:HashMap<usize,Vec<usize>>=HashMap::new();
        for (&src,&dst) in &l.replaced {of.entry(dst).or_default().push(src);}
        let mine:HashSet<usize>=raw.iter().copied().collect();
        let alone=raw.iter().filter_map(|id|l.replaced.get(id)).map(|dst|of[dst].iter().all(|s|mine.contains(s))).collect();
        let extra=l.layers.values().flatten().filter(|(k,_)|k.2==NONE).map(|(_,&id)|id).filter(|&id|raw.iter().any(|&b|inside(l,b,id))).collect();
        let slots=l.places.iter().enumerate().flat_map(|(i,p)|p.iter().enumerate().filter_map(move |(j,k)|own.contains(&k.as_ref()?.2).then_some((i,j)))).collect();
        let ids:Vec<u32>=raw.iter().map(|&i|i as u32).collect();
        let groups=l.groups.iter().enumerate().filter(|(_,g)|g.iter().any(|id|ids.contains(id))).map(|(n,_)|n).collect();
        (raw,alone,extra,slots,groups)
    }
    fn table(l:&Level)->Copies {
        Copies::new(&l.ties,l.layers.values().flatten().map(|(k,&id)|(k.2,id)),&l.replaced,
            l.places.iter().enumerate().flat_map(|(i,p)|p.iter().enumerate().filter_map(move |(j,k)|Some((k.as_ref()?.2,(i,j))))),l.groups.iter().map(|g|&g[..]),|id|l.at[id][0])
    }
    fn new(c:&Copies,l:&Level,own:&HashSet<usize>)->Answer {
        let raw=c.copies(own);
        let mine:HashSet<usize>=raw.iter().copied().collect();
        let alone=raw.iter().filter_map(|id|l.replaced.get(id)).map(|&dst|c.only_for(dst,&mine)).collect();
        let extra=c.held(raw.iter().map(|&b|[l.at[b][0]-9.*l.at[b][3],l.at[b][0]+9.*l.at[b][3]]),|n,id|inside(l,raw[n],id));
        let ids:Vec<u32>=raw.iter().map(|&i|i as u32).collect();
        let groups=c.groups(&ids);
        (raw,alone,extra,c.slots(own),groups)
    }
    #[test]
    fn same_answers_as_the_search_through_the_whole_map() {
        let l=level(30_000,700);
        let c=table(&l);
        let mut found=[0;4];
        for t in 0..700 {
            let own:HashSet<usize>=l.ties.iter().filter(|p|p.0==t).map(|p|p.1).collect();
            assert_eq!(own,c.pieces(t));
            let a=old(&l,&own);
            for (f,n) in found.iter_mut().zip([a.0.len(),a.2.len(),a.3.len(),a.4.len()]) {*f+=n;}
            assert_eq!(a,new(&c,&l,&own),"tie {t}");
        }
        let many:HashSet<usize>=(100..400).chain([NONE,20001]).collect();
        assert_eq!(old(&l,&many),new(&c,&l,&many));
        assert!(found.iter().all(|&n|n>100),"{found:?}");
    }
    #[test]
    fn time_on_a_level_like_map_4() {
        let l=level(109_494,2227);
        let own=|t:usize|l.ties.iter().filter(|p|p.0==t).map(|p|p.1).collect::<HashSet<_>>();
        let t0=Instant::now();
        for t in 0..100 {std::hint::black_box(old(&l,&own(t)));}
        let was=t0.elapsed().as_secs_f64()*18.38;
        let t0=Instant::now();
        let c=table(&l);
        let made=t0.elapsed().as_secs_f64();
        for t in 0..1838 {std::hint::black_box(new(&c,&l,&c.pieces(t)));}
        eprintln!("1838 pieces: before {was:.2} s (from 100), now {:.4} s, of it the tables {made:.4} s",t0.elapsed().as_secs_f64());
    }
}
