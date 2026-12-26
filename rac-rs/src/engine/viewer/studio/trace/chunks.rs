//! The backend currently maps PreferUpdate to Build. Partition at mesh boundaries
//! so unchanged groups need neither an upload nor another acceleration build.
//! Every dynamic instance still has custom index 1 and mask 2. Only room hits
//! dereference primitive IDs. Mode 3 leaves rigid placement in the TLAS.
use super::{Trace, GatedQueue, POS_LIMIT, TRI_LIMIT, build, geometry, size, kept::{self, Span, MAX}};
use std::ops::Range;
mod early;
#[cfg(windows)]
mod refit;
#[cfg(feature="scene-winner")]
mod cluster;
#[cfg(feature="scene-winner")]
mod bounds;

struct Block {
	span: Span, capacity: usize, object: wgpu::Blas, refittable:bool, age:u32,
}

pub(super) struct Chunks {
    uncommitted: bool,
    #[cfg(windows)]
    refit:Option<refit::Refit>,
	dev: wgpu::Device, pub(super) spans: Vec<Span>, blocks: Vec<Block>,
	live: usize, errors: u32, local: bool,
}

impl Chunks {
	pub(super) fn new(dev: &wgpu::Device) -> Option<Self> {
		if dev.limits().max_tlas_instance_count <= MAX as u32 || crate::devtune::f32("studio_chunks", 0.) < 0.5 { return None; }
		Some(Self { uncommitted: false,
            #[cfg(windows)] refit:refit::Refit::new(dev), dev: dev.clone(), spans: Vec::new(), blocks: Vec::new(), live: 0, errors: 0, local: crate::devtune::f32("studio_chunks",0.)>=3. })
	}
	#[cfg(not(feature="scene-winner"))]
	pub(super) fn begin(&mut self) { self.spans.clear(); }
	pub(super) fn local(&self) -> bool { self.local }
	pub(super) fn placement(&self, rows:[[f32;3];3], origin:[f32;3])->Option<[f32;12]> { kept::placement(self.spans.len(), self.local, rows, origin) }
	pub(super) fn end(&mut self, vertices: usize, triangles: usize, matrix:[f32;12]) { kept::end(&mut self.spans, self.local, vertices, triangles, matrix); }
	pub(super) fn hide(&mut self, top: &mut wgpu::Tlas) {
		for i in 1..=self.live { top[i] = None; }
		self.live = 0;
	}
	fn block(&mut self, i: usize, span: &Span) -> &mut Block {
		if self.blocks.get(i).is_none_or(|b| b.capacity < span.faces.len()) {
			let capacity = span.faces.len().next_power_of_two().min(TRI_LIMIT);
            let _alloc = crate::viewer::framecsv::events::event("blas_alloc", "tri_capacity", capacity);
			#[cfg(windows)]
            let refittable=self.refit.is_some() && capacity>=32768;
            #[cfg(not(windows))]
            let refittable=false;
            #[cfg(windows)]
            let object=if refittable{refit::Refit::mesh(&self.dev,capacity)}
                else{geometry(&self.dev,true,size(POS_LIMIT,Some(capacity)))};
            #[cfg(not(windows))]
            let object=geometry(&self.dev,true,size(POS_LIMIT,Some(capacity)));
			let b = Block { object, span: Span::default(), capacity, refittable, age:0 };
			if self.blocks.len() == i { self.blocks.push(b); } else { self.blocks[i] = b; }
		}
		&mut self.blocks[i]
	}
}

// Merge only adjoining dirty spans of the same stream. A clean gap
// ends a write, and the per-BLAS build ranges remain unchanged.
fn extend_write(queue: &GatedQueue, buffer: &wgpu::Buffer, data: &[u8],
	pending: &mut Range<usize>, next: Range<usize>) {
	if !pending.is_empty() && pending.end != next.start {
		queue.write_buffer(buffer, pending.start as u64, &data[pending.clone()]);
		*pending = 0..0;
	}
	if pending.is_empty() { *pending = next; } else { pending.end = next.end; }
}

impl Trace {
	pub(super) fn record_chunks(&mut self, queue: &GatedQueue, enc: &mut wgpu::CommandEncoder, staged: Option<(u32,u32)>) {
		let c = self.chunks.as_mut().unwrap();
		let count = c.spans.len();
		let errors = crate::viewer::gpu_errors::count();
		let retry = c.errors != errors || (c.uncommitted && staged.is_none());
        c.uncommitted = false;
        let staged = staged.filter(|_| !retry);
		c.errors = errors;
		let previous=self.previous.chunked();
		// The moved scenery in front is known (kept.rs): only what has another place, and the bodies, are compared and sent.
		let known=previous.filter(|_| staged.is_none() && !retry && crate::devtune::f32("moved_keep",1.)>0.5).and_then(|p|kept::known(p.2,&self.slots));
		let _cmp=crate::viewer::profile::span("as_chunks");
        let mut updates = Vec::with_capacity(count);
        #[cfg(windows)]
        let mut candidate:Option<(usize,usize)>=None;
		let mut bytes = 0;
				let mut moved=false;
        let rebase = !retry && crate::devtune::f32("r10_rebase",0.)>0.5;
		let merge = crate::devtune::f32("r5_join_as", 0.) > 0.5;
		let (mut points, mut faces) = (0..0, 0..0);
		let vertices: &[u8] = bytemuck::cast_slice(&self.pos);
		let indices: &[u8] = bytemuck::cast_slice(&self.tri);
		for i in 0..count {
			let span = c.spans[i].clone();
			let pos = &self.pos[span.points.clone()];
			let tri = &self.tri[span.faces.clone()];
			let block = c.block(i, &span);
			let verts = bytemuck::cast_slice::<_,u8>(pos);
			if block.span.matrix.map(f32::to_bits)!=span.matrix.map(f32::to_bits) {
				block.span.matrix=span.matrix;
				moved=true;
			}
			let mut send = Vec::new(); // corners that are not on the card
			let open = kept::open_faces(known.as_ref(), &span.faces);
			let (changed, indexed) = if let Some((v,t)) = staged {
                (v & (1 << i) != 0, t & (1 << i) != 0)
            } else {
                send = kept::open_points(known.as_ref(), &span.points);
                send.retain(|r| retry || known.is_none() && block.span.points != span.points || previous.is_some_and(|(v,_,_)|
                    v.get(r.clone()).map(bytemuck::cast_slice::<_,u8>)!=Some(bytemuck::cast_slice::<_,u8>(&self.pos[r.clone()]))));
                (!send.is_empty() || block.span.points != span.points,
                 retry || block.span.faces != span.faces || previous.is_some_and(|(_,v,_)|
                    v.get(open.clone())!=Some(&self.tri[open.clone()])))
            };
			// A neighbouring block can overwrite old buffer offsets when a
			// group changes length. Refresh both spans whenever it moves.
			if changed || indexed {
				if changed && staged.is_none() {
					for r in send {
						if merge { extend_write(queue, &self.vertex, vertices, &mut points, r.start * 12..r.end * 12); }
						else { queue.write_buffer(&self.vertex, (r.start * 12) as u64, bytemuck::cast_slice(&self.pos[r.clone()])); }
						bytes += r.len() * 12;
					}
				}
				if indexed && staged.is_none() && !open.is_empty() {
					if merge {
						extend_write(queue, &self.index, indices, &mut faces, open.start * 12..open.end * 12);
					} else { queue.write_buffer(&self.index, (open.start * 12) as u64, bytemuck::cast_slice(&self.tri[open.clone()])); }
					bytes += open.len()*12;
				}
				                // The built BLAS owns geometry. Moving its input is harmless if
                // every vertex bit and ordered, local triangle index still matches.
                // Keep both uploads above so future comparisons describe GPU memory.
                let old=&block.span;
                let same = rebase && (old.points.start!=span.points.start || old.faces.start!=span.faces.start)
                    && old.faces.len()==tri.len() && old.points.len()==pos.len()
                    && previous.is_some_and(|(v,t,_)| {
                        v.get(old.points.clone()).map(bytemuck::cast_slice::<_,u8>)==Some(verts)
                            && t.get(old.faces.clone()).is_some_and(|prior|
                                prior.iter().zip(tri).all(|(a,b)| (0..3).all(|k|
                                    a[k] as usize + span.points.start == b[k] as usize + old.points.start)))
                    });
                if !same {
                    // For a refittable block keep maxVertex local to this
                    // range. Changes in later meshes cannot change this BLAS.
                    let end=if block.refittable{span.points.end}else{self.pos.len()};
                    updates.push((i,size(end,Some(span.faces.len()))));
                    #[cfg(windows)]
                    if !indexed && staged.is_none() && !retry && !rebase && self.visible &&
                        previous.is_some() && refit::Refit::eligible(block,&span,pos) &&
                        candidate.is_none_or(|(_,length)|span.faces.len()>length) {
                        candidate=Some((i,span.faces.len()));
                    }
                }
				block.span = span;
			}
		}
		if !points.is_empty() { queue.write_buffer(&self.vertex, points.start as u64, &vertices[points]); }
		if !faces.is_empty() { queue.write_buffer(&self.index, faces.start as u64, &indices[faces]); }
        #[cfg(windows)]
        let mut front=None;
        #[cfg(windows)]
        if let (Some((i,_)),Some(refit))=(candidate,&mut c.refit) {
            let b=&mut c.blocks[i];
            if let Some(native)=refit.record(&c.dev,enc,b,&self.vertex,&self.index) {
                let prior=std::mem::replace(enc,c.dev.create_command_encoder(&Default::default()));
                front=Some((prior.finish(),native));
                updates.retain(|(j,_)|*j!=i);
                b.age+=1;
                moved=true;
            }
        }
        for (i,_) in &updates {c.blocks[*i].age=0;}
		if moved || !updates.is_empty() || count != c.live || !self.visible {
			for i in count..c.live { self.top[i+1] = None; }
			for (i,b) in c.blocks.iter().take(count).enumerate() {
				self.top[i+1] = Some(wgpu::TlasInstance::new(&b.object, b.span.matrix, 1, 2));
			}
			let entries: Vec<_> = updates.iter().map(|(i, sz)| {
				let b = &c.blocks[*i];
				let mut e = build(&b.object, sz, &self.vertex, Some(&self.index));
				let wgpu::BlasGeometries::TriangleGeometries(g) = &mut e.geometry else { unreachable!("triangle builder") };
				g[0].first_index = Some((b.span.faces.start*3) as u32);
				e
			}).collect();
            let _build = crate::viewer::framecsv::events::event("as_record", "chunks+TLAS", entries.len());
			{ let _s = crate::viewer::profile::span("as_build"); enc.build_acceleration_structures(entries.iter(), [&self.top]); }
            #[cfg(windows)]
            if let Some((prior,native))=front{
                // Submit as one unit. The ordinary commands track all input
                // buffers and the TLAS holds the updated BLAS for this submit.
                let tail=std::mem::replace(enc,c.dev.create_command_encoder(&Default::default()));
                queue.sync().submit([prior,native,tail.finish()]);
            }
			c.live = count;
			// Retain the BLAS allocation across visibility changes, but
            // invalidate its shared-buffer ranges before it can return.
            for b in &mut c.blocks[count..] { b.span=Span::default(); }
			self.visible = true;
		}
		if (crate::devtune::f32("studio_chunks", 0.) as u32 & 1)==0 {
			eprintln!("studio moving: {count} groups {} changed {bytes} bytes", updates.len());
		}
	}
}

impl Chunks {
    #[cfg(feature="scene-winner")]
    pub(super) fn ready_for_map(&self)->bool { self.live>0 && self.live<=MAX && !self.uncommitted }
    // Read the committed block spans, including blocks whose BLAS was reused.
    pub(super) fn replay_spans(&self) -> Vec<(usize, usize, [f32;12])> {
        self.blocks.iter().take(self.live).map(|b| (b.span.faces.start, b.span.faces.len(), b.span.matrix)).collect()
    }
}

#[cfg(feature="scene-winner")]
impl Trace {
    /// Conservative world-space bounds of every committed mask-2 mesh. Build
    /// from this view's vertices, even when only a TLAS transform changed.
    pub(in crate::viewer) fn caster_boxes(&self,out:&mut Vec<[f32;8]>) {
        out.clear();
        let Some(chunks)=self.chunks.as_ref() else{return};
        if !self.visible || chunks.live==0 || chunks.uncommitted || chunks.live>MAX{return;}
        let precise=crate::devtune::f32("studio_pose_bounds",0.)>0.5;
        for block in &chunks.blocks[..chunks.live] {
            let Some(points)=self.pos.get(block.span.points.clone()) else{out.clear();return};
            if precise {
                let Some(b)=bounds::posed(points,block.span.matrix) else{out.clear();return};
                out.push(b);
                continue;
            }
            let slots=if crate::devtune::f32("moved_keep",1.)>0.5 {&self.slots[..]}else{&[]};
            let Some((low,high))=kept::extent(slots,&self.pos,&block.span.points) else{out.clear();return};
            let mut bounds=[0.;8];
            for (i,row) in block.span.matrix.chunks_exact(4).enumerate(){
                let mut a=row[3];let mut b=a;
                for j in 0..3 {
                    let x=low[j]*row[j];let y=high[j]*row[j];
                    a+=x.min(y);b+=x.max(y);
                }
                if !a.is_finite() || !b.is_finite() || a>b {out.clear();return;}
                bounds[i]=a-0.125;
                bounds[i+4]=b+0.125;
            }
            out.push(bounds);
        }
        cluster::group(out);
    }
}
