//! Floors of the game's collision in columns of 10 cm, and the columns that the bodies fill, by tiles.
use super::V3;
use std::collections::HashMap;

/// Width of a column, metres.
pub const H:f32=0.1;
/// Columns of a tile along one side.
pub const T:i32=16;
const N:usize=(T*T) as usize;

/// Hashing of tile numbers (they are small and even).
#[derive(Default,Clone,Copy)]
pub struct Mix(u64);
impl std::hash::Hasher for Mix {
    fn finish(&self)->u64 {self.0}
    fn write(&mut self,b:&[u8]) {for &x in b {self.write_u64(x as u64);}}
    fn write_u32(&mut self,v:u32) {self.write_u64(v as u64);}
    fn write_i32(&mut self,v:i32) {self.write_u64(v as u32 as u64);}
    fn write_u64(&mut self,v:u64) {self.0=(self.0.rotate_left(23)^v).wrapping_mul(0x9e37_79b9_7f4a_7c15);}
}
pub type Tiles<V>=HashMap<(i32,i32),V,std::hash::BuildHasherDefault<Mix>>;

pub fn cell(v:f32)->i32 {(v/H).floor() as i32}
pub fn tile(x:i32,y:i32)->((i32,i32),usize) {((x.div_euclid(T),y.div_euclid(T)),(y.rem_euclid(T)*T+x.rem_euclid(T)) as usize)}

/// Tile, then the column in it, as one number: the rows of a tile lie together.
pub fn key(p:&[i32;2])->u64 {let (t,k)=tile(p[0],p[1]);((t.0+(1<<23)) as u64)<<40|((t.1+(1<<23)) as u64)<<16|k as u64}
/// Sorts in pieces side by side; the last pass only joins the sorted pieces.
pub fn sorted<V:Send>(v:&mut [V],by:impl Fn(&V,&V)->std::cmp::Ordering+Sync) {
    let step=v.len().div_ceil(super::hands()).max(1);
    if v.len()<20_000 {v.sort_unstable_by(&by);return;}
    std::thread::scope(|s|for p in v.chunks_mut(step) {let by=&by;s.spawn(move||p.sort_unstable_by(by));});
    v.sort_by(&by);
}

/// Values by column: gathered in any order, then sorted into one row per tile.
pub struct Columns<V> {tiles:Tiles<Box<[u32;N+1]>>,pub all:Vec<V>,pub at:Vec<[i32;2]>}
impl<V> Default for Columns<V> {fn default()->Self {Self{tiles:Tiles::default(),all:Vec::new(),at:Vec::new()}}}
impl<V:Copy+Send> Columns<V> {
    pub fn new(mut raw:Vec<([i32;2],V)>)->Self {
        // In place: who cares for the order inside a column gives it sorted.
        if !raw.is_sorted_by_key(|r|key(&r.0)) {sorted(&mut raw,|a,b|key(&a.0).cmp(&key(&b.0)));}
        let mut tiles:Tiles<Box<[u32;N+1]>>=Tiles::default();
        let mut i=0;
        while i<raw.len() {
            let t=tile(raw[i].0[0],raw[i].0[1]).0;
            let mut row=Box::new([0u32;N+1]);
            let mut j=i;
            for k in 0..N {
                row[k]=j as u32;
                while j<raw.len() && tile(raw[j].0[0],raw[j].0[1])==(t,k) {j+=1;}
            }
            row[N]=j as u32;
            tiles.insert(t,row);
            i=j;
        }
        Self{tiles,at:raw.iter().map(|r|r.0).collect(),all:raw.into_iter().map(|r|r.1).collect()}
    }
    pub fn range(&self,x:i32,y:i32)->std::ops::Range<usize> {
        let (t,k)=tile(x,y);
        self.tiles.get(&t).map_or(0..0,|r|r[k] as usize..r[k+1] as usize)
    }
    /// Many lookups near each other: the last tile is kept.
    pub fn look(&self)->Look<'_,V> {Look{c:self,tile:(i32::MIN,0),row:None}}
    pub fn of(&self,x:i32,y:i32)->&[V] {&self.all[self.range(x,y)]}
}

pub struct Look<'a,V> {c:&'a Columns<V>,tile:(i32,i32),row:Option<&'a [u32;N+1]>}
impl<V:Copy> Look<'_,V> {
    pub fn range(&mut self,x:i32,y:i32)->std::ops::Range<usize> {
        let (t,k)=tile(x,y);
        if t!=self.tile {self.tile=t;self.row=self.c.tiles.get(&t).map(|b|&**b);}
        self.row.map_or(0..0,|r|r[k] as usize..r[k+1] as usize)
    }
}

/// The part of a convex outline on one side of a line across the axis `ax`.
fn cut(p:&mut Vec<V3>,scratch:&mut Vec<V3>,ax:usize,at:f32,above:bool) {
    scratch.clear();
    let side=|v:&V3|if above {v[ax]-at}else{at-v[ax]};
    for i in 0..p.len() {
        let (a,b)=(p[i],p[(i+1)%p.len()]);
        let (da,db)=(side(&a),side(&b));
        if da>=0. {scratch.push(a);}
        if (da<0.)!=(db<0.) {
            let t=da/(da-db);
            scratch.push(std::array::from_fn(|j|a[j]+(b[j]-a[j])*t));
        }
    }
    std::mem::swap(p,scratch);
}
/// Every column a triangle touches, with the heights it has inside it.
pub fn columns(t:&[V3;3],put:impl FnMut(i32,i32,f32,f32)) {columns_in(t,[i32::MIN,i32::MAX],put);}
/// The same for the columns between two x only.
pub fn columns_in(t:&[V3;3],only:[i32;2],mut put:impl FnMut(i32,i32,f32,f32)) {
    let lim=|ax:usize|{let v=t.map(|p|p[ax]);(cell(v[0].min(v[1]).min(v[2])),cell(v[0].max(v[1]).max(v[2])))};
    let (xs,ys)=(lim(0),lim(1));
    let z=|v:&[V3]|v.iter().fold((f32::MAX,f32::MIN),|a,p|(a.0.min(p[2]),a.1.max(p[2])));
    if xs.0==xs.1 && ys.0==ys.1 {let (a,b)=z(t);if xs.0>=only[0] && xs.0<=only[1] {put(xs.0,ys.0,a,b);}return;}
    let (mut row,mut one,mut s)=(Vec::with_capacity(9),Vec::with_capacity(9),Vec::with_capacity(9));
    for y in ys.0..=ys.1 {
        row.clear();row.extend_from_slice(t);
        if y>ys.0 {cut(&mut row,&mut s,1,y as f32*H,true);}
        if y<ys.1 {cut(&mut row,&mut s,1,(y+1) as f32*H,false);}
        if row.is_empty() {continue;}
        let e=row.iter().fold((f32::MAX,f32::MIN),|a,p|(a.0.min(p[0]),a.1.max(p[0])));
        let (x0,x1)=(cell(e.0).max(xs.0),cell(e.1).min(xs.1));
        for x in x0.max(only[0])..=x1.min(only[1]) {
            one.clear();one.extend_from_slice(&row);
            if x>x0 {cut(&mut one,&mut s,0,x as f32*H,true);}
            if x<x1 {cut(&mut one,&mut s,0,(x+1) as f32*H,false);}
            if one.is_empty() {continue;}
            let (a,b)=z(&one);
            put(x,y,a,b);
        }
    }
}
