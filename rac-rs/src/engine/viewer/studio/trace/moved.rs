//! Scenery the game moves or hides (gpu/coverage/moved.rs) in the ray tracing scene. The room is one immutable soup, so its triangles inside
//! such an object's boxes are taken out of it once (they shrink to a point, every triangle keeps its number) and the object is handed in with
//! the moving bodies at the place the game has it. Back at home the room is whole again. The file is read beside the game.
use super::{Trace,kept::{self,Piece},build,geometry,read_room,size,Use};
use crate::viewer::gpu::coverage::{Cell,Guest};
use std::sync::Arc;
use wgpu::util::DeviceExt;

mod beside;

struct Cut {soup:Vec<u8>,parts:Vec<Piece>}
#[derive(Default)]
pub(super) struct Moved {
    path:Option<(usize,std::path::PathBuf)>,
    /// The ties the room is without.
    out:Vec<usize>,
    job:Option<(Vec<usize>,std::thread::JoinHandle<Option<Cut>>)>,
    /// By tie number, as the guests are.
    parts:Vec<Piece>,
    /// Counts the sets of `parts`.
    era:u32,
    guests:Vec<Guest>,
}
impl Moved {
    pub(super) fn of(path:Option<(usize,std::path::PathBuf)>)->Self {Self{path,..Self::default()}}
}
fn cut(mut soup:Vec<u8>,wanted:&[(usize,Arc<Vec<Cell>>)])->Cut {
    soup.drain(..16);
    soup.truncate(soup.len()/52*36);
    let mut parts:Vec<Piece>=wanted.iter().map(|w|Piece{tie:w.0,points:Vec::new(),faces:Vec::new(),centre:[0.;3]}).collect();
    for tri in soup.chunks_exact_mut(36) {
        let p:[[f32;3];3]=std::array::from_fn(|v|std::array::from_fn(|j|f32::from_le_bytes(tri[12*v+4*j..12*v+4*j+4].try_into().unwrap())));
        let Some(i)=wanted.iter().position(|w|w.1.iter().any(|c|p.iter().all(|&v|c.holds(v)))) else{continue};
        let n=parts[i].points.len() as u32;
        parts[i].points.extend(p);
        parts[i].faces.push((0,[n,n+1,n+2]));
        let (a,rest)=tri.split_at_mut(12);
        rest[..12].copy_from_slice(a);rest[12..].copy_from_slice(a);
    }
    for part in parts.iter_mut().filter(|p|!p.points.is_empty()) {
        let n=part.points.len() as f32;
        let c:[f32;3]=std::array::from_fn(|j|part.points.iter().map(|p|p[j]/n).sum());
        for p in &mut part.points {for j in 0..3 {p[j]-=c[j];}}
        part.centre=c;
    }
    Cut{soup,parts}
}
impl Trace {
    /// Empties the collection of a frame and puts the moved pieces in front, so that their places in the buffers stay while the bodies change.
    /// A piece that stands where this buffer has it is not touched (kept.rs).
    pub(super) fn add_moved(&mut self) {
        let _span=crate::viewer::profile::span("tr_moved");
        let m=&self.moved;
        let at=||m.guests.iter().map(|g|(g.tie,g.at));
        let groups=self.chunks.as_mut().map(|c|{let local=c.local();(&mut c.spans,local)});
        let mut out=kept::Out{pos:&mut self.pos,tri:&mut self.tri,groups};
        let keep=crate::devtune::f32("moved_keep",1.)>0.5;
        let previous=(keep && crate::devtune::f32("moved_update",1.)>0.5).then(||self.previous.scenery());
        kept::follow(&mut out,&m.parts,at(),m.era,&mut self.slots,keep,previous);
        if crate::devtune::f32("moved_check",0.)>0.5 {
            let (mut p,mut t,mut s,mut slots)=(Vec::new(),Vec::new(),Vec::new(),Vec::new());
            let local=out.groups.as_ref().map(|g|g.1);
            kept::follow(&mut kept::Out{pos:&mut p,tri:&mut t,groups:local.map(|l|(&mut s,l))},&m.parts,at(),m.era,&mut slots,false,None);
            let same=bytemuck::cast_slice::<_,u8>(&p)==bytemuck::cast_slice::<_,u8>(out.pos) && t==*out.tri && out.groups.as_ref().is_none_or(|g|*g.0==s);
            static SEEN:[std::sync::atomic::AtomicU32;2]=[const{std::sync::atomic::AtomicU32::new(0)};2];
            let n=SEEN[usize::from(!same)].fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            if !same && n<20 || n%300==299 {eprintln!("moved_check: {} pictures {}, {} pieces {} triangles",n+1,if same{"the same"}else{"DIFFERENT"},slots.len(),t.len());}
        }
    }
    /// Once a frame, before `record`: `guests` = the ties the game has elsewhere.
    pub(in crate::viewer) fn follow_moved(&mut self,d:&wgpu::Device,enc:&mut wgpu::CommandEncoder,guests:Vec<Guest>) {
        let key:Vec<usize>=guests.iter().map(|g|g.tie).collect();
        if self.moved.job.as_ref().is_some_and(|j|j.1.is_finished()) {
            let (made,job)=self.moved.job.take().unwrap();
            self.moved.out=made;
            if let Ok(Some(cut))=job.join() {
                let n=cut.soup.len()/36;
                let input=d.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("static triangle soup"),contents:&cut.soup,usage:Use::BLAS_INPUT});
                let sz=size(n*3,None);
                let room=geometry(d,false,sz.clone());
                self.top[0]=Some(wgpu::TlasInstance::new(&room,super::IDENTITY,0,1));
                enc.build_acceleration_structures([&build(&room,&sz,&input,None)],[&self.top]);
                self._room=room;
                self.moved.parts=cut.parts;
                self.moved.era+=1;
                eprintln!("studio: ray tracing room without {} moved or hidden objects, triangles {:?}",self.moved.out.len(),
                    self.moved.parts.iter().map(|p|(p.tie,p.faces.len())).collect::<Vec<_>>());
            }
        }
        if self.moved.job.is_none() && self.moved.out!=key && let Some((level,path))=self.moved.path.clone() {
            let (d,wanted)=(d.clone(),guests.iter().map(|g|(g.tie,g.cells.clone())).collect::<Vec<_>>());
            if let Ok(job)=std::thread::Builder::new().name("room-moved".into()).spawn(move||{let mut room=read_room(&d,&path)?.0;crate::viewer::own_shape::room(level,&mut room);super::far_rocks::cut(level,&mut room);Some(cut(room,&wanted))}) {
                self.moved.job=Some((key,job));
            } else {self.moved.path=None;}
        }
        self.moved.guests=guests;
    }
}
