//! New bodies of scenery are walls for the player.
pub mod grid;
pub mod kept;
pub mod live;
pub mod plan;
pub mod push;
pub type V3=[f32;3];
/// One placed body: its number in the renderer.
#[derive(Clone,Copy,Debug)]
pub struct Body {pub id:u32}
/// So many columns of one body lie unjoined at most (15 MB per thread).
const RAW:usize=1<<19;
/// The placed bodies of a map as columns of 10 cm: only what can stand in the player's way (`plan::Ways::matters`).
#[derive(Default)]
pub struct Soup {pub bodies:Vec<Body>,
    /// The columns of the new bodies, and of the game's own shapes.
    pub new:Vec<([i32;2],plan::Post)>,pub old:Vec<([i32;2],plan::Post)>,pub tris:usize}
impl Soup {
    /// Adds a body; the triangles are those that matter.
    pub fn add(&mut self,id:u32,old:bool,tris:&mut dyn Iterator<Item=[V3;3]>) {
        let body=self.bodies.len() as u32;
        let mut raw=Vec::new();
        // A fine mesh fills a column many times over: joined on the way, or the ground of a large map takes gigabytes here.
        let mut full=RAW;
        for t in tris {
            self.tris+=1;grid::columns(&t,|x,y,lo,hi|raw.push(([x,y],plan::Post::new(lo,hi,body))));
            if raw.len()>=full {plan::join_here(&mut raw);full=RAW.max(raw.len()*2);}
        }
        if raw.is_empty() {return;}
        self.bodies.push(Body{id});
        plan::joined(&mut raw);
        if old {self.old.append(&mut raw);} else {self.new.append(&mut raw);}
    }
    /// Room for all of them at once: lists that grow by doubling take three times their size.
    pub fn room<'a>(&mut self,o:impl Iterator<Item=&'a Soup>) {
        let (a,b)=o.fold((0,0),|n,s|(n.0+s.new.len(),n.1+s.old.len()));
        self.new.reserve_exact(a);self.old.reserve_exact(b);
    }
    pub fn join(&mut self,mut o:Soup) {
        let n=self.bodies.len() as u32;
        for p in o.new.iter_mut().chain(&mut o.old) {p.1.body+=n;}
        self.bodies.append(&mut o.bodies);self.new.append(&mut o.new);self.old.append(&mut o.old);self.tris+=o.tris;
    }
}
/// Threads for the short work at a level load.
pub fn hands()->usize {std::thread::available_parallelism().map_or(2,|n|(n.get()/2).clamp(1,12))}
/// A triangle of the game's collision with its kind of ground.
pub type Face=([V3;3],u8);
pub fn noting()->bool {std::env::var_os("RAC_SOLID_NOTE").is_some()}
