//! Render-only camera clearance for animated scenery. Test a narrow fan
//! to the subject against actual triangles. Keep the vehicle, its shadow,
//! the game camera and the player's aim in place.
use rac_formats::{anim, mobies::MobyClass, physics::{cross,dot,length,qmask,sub as diff,V3 as V,World}};

fn offset(a:V,b:V,s:f32)->V { std::array::from_fn(|i|a[i]+s*b[i]) }

pub fn near_wall(world:&World, eye:V, forward:V, right:V, reach:f32)->Option<V> {
	if !(0.05..=1.).contains(&reach) {return None;}
	let end=offset(eye,forward,reach);
	// Require a broad obstruction across the optical centre.
	for spread in [-0.27,0.,0.27] {
		world.line(eye,offset(end,right,reach*spread),qmask::TWO_SIDED)?;
	}
	Some(end)
}

pub struct Hull<'a> {
	pub model:&'a MobyClass,
	pub joints:Option<&'a [[f32;12]]>,
	pub origin:V,
	pub axes:[V;3],
	/// Full draw scale as recorded on the object, before removing the
	/// model scale already applied to the decoded vertices.
	pub draw_scale:f32,
}
#[derive(Clone,Copy)]
pub struct Sight {
	eye:V,
	ray:V,
	depth:f32,
	shift:f32,
	close_hits:u8,
	fan:[V;6],
}
impl Sight {
	pub fn new(eye:V,forward:V,right:V,up:V,subject:V)->Option<Self> {
		let d=diff(subject,eye);
		let depth=length(d);
		if !(2.85..=18.).contains(&depth) || dot(d,forward)<depth*0.81 {return None;}
		Some(Self{eye,ray:d.map(|k|k/depth),depth,shift:0.,close_hits:0,
			fan:[d,offset(d,right,0.34),offset(d,right,-0.34),offset(d,up,0.56),offset(d,up,-0.54),offset(d,up,-0.82)]})
	}
	pub fn nearby(&self,p:V,radius:f32)->bool {
		let at=dot(diff(p,self.eye),self.ray).clamp(0.,self.depth);
		let away=diff(p,offset(self.eye,self.ray,at));
		dot(away,away)<radius*radius
	}
	fn triangle(&mut self,a:V,b:V,c:V) {
		let ab=diff(b,a);
		let ac=diff(c,a);
		let w=diff(self.eye,a);
		let side=cross(w,ab);
		let plane=dot(ac,side);
		for (i,d) in self.fan.into_iter().enumerate() {
			let h=cross(d,ac);
			let det=dot(ab,h);
			if det.abs()<1e-7 {continue;}
			let t=plane/det;
			if !(0.001..0.83).contains(&t) {continue;}
			let u=dot(w,h)/det;
			let v=dot(d,side)/det;
			if u>=0. && v>=0. && u+v<=1. {
				self.shift=self.shift.max(t*self.depth+0.29);
				if t<0.6 && t*self.depth<3.2 {self.close_hits |= 1<<i;}
			}
		}
	}
	/// A loose piece should never jerk the camera forward. Count distinct
	/// subject rays obscured by this piece alone. The alpha ceiling uses
	/// the same 0..128 scale as the moving geometry's normal distance fade.
	pub fn debris_alpha(&self,hull:Hull<'_>,vertices:&mut Vec<V>)->u8 {
		let mut part=*self;
		part.close_hits=0;
		part.consider(hull,vertices);
		match part.close_hits.count_ones() {
			0 | 1 => 128,
			2 => 88,
			3 => 66,
			4 => 44,
			_ => 26,
		}
	}
	pub fn consider(&mut self, hull:Hull<'_>, vertices:&mut Vec<V>) {
		let class=hull.model;
		let scale=crate::prop::Prop::placement_scale(hull.draw_scale, class);
		if !scale.is_finite() || !(0.001..=64.).contains(&scale) {return;}
		let axes=hull.axes.map(|row|{
			let s=scale/length(row).max(0.001);
			row.map(|x|x*s)
		});
		vertices.clear();
		for (i,&local) in class.mesh.positions.iter().enumerate() {
			let p=match hull.joints {
				Some(j) if !class.skin.is_empty()=>{
					let (Some(s),Some(n))=(class.skin.get(i),class.normals.get(i)) else{return;};
					anim::skin_vertex(&local,n,s,j,class.scale/1024.).0
				}
				_=>local,
			};
			vertices.push(std::array::from_fn(|k|hull.origin[k]+p[0]*axes[0][k]+p[1]*axes[1][k]+p[2]*axes[2][k]));
		}
		for &(_,[i,j,k]) in &class.mesh.faces {
			if let (Some(&a),Some(&b),Some(&c))=(vertices.get(i as usize),vertices.get(j as usize),vertices.get(k as usize)) {
				self.triangle(a,b,c);
			}
		}
	}
}

// Follow a hard obstruction instantly. Ease out once, at field rate, even
// when the window redraws several times between game updates.
#[derive(Default)]
pub struct Clearance {
	pub vertices:Vec<V>,
	last:Option<(u64,u32,V,V,f32)>,
}
impl Clearance {
	pub fn finish(&mut self,field:u64,scene:u32,sight:Sight)->Option<V> {
		let mut shift=sight.shift;
		if let Some((old,map,eye,ray,prev))=self.last.take() {
			if field==old.saturating_add(1) && scene==map && length(diff(sight.eye,eye))<1.6 && dot(ray,sight.ray)>0.92 {
				shift=shift.max(prev-0.31);
			}
		}
		shift=shift.min(sight.depth-1.83);
		if shift<=0. {return None;}
		self.last=Some((field,scene,sight.eye,sight.ray,shift));
		Some(offset(sight.eye,sight.ray,shift))
	}
}
