//! Rasterize static menu thumbnails once from the same model and textures
//! used by the rotating preview. No capture of the previous game frame.
use crate::{level::Texture, mesh::Mesh, mobies::KEY_MASK};
use std::collections::HashMap;

const N: usize = 128;
type Point = [f32;3];

fn project(mesh: &Mesh) -> Option<Vec<Point>> {
	let mut lo = [f32::INFINITY;3];
	let mut hi = [f32::NEG_INFINITY;3];
	for &p in &mesh.positions {
		for i in 0..3 {
			if !p[i].is_finite() { return None; }
			lo[i] = lo[i].min(p[i]);
			hi[i] = hi[i].max(p[i]);
		}
	}
	let along_x = hi[0]-lo[0] >= hi[1]-lo[1];
	let mut points = Vec::with_capacity(mesh.positions.len());
	lo = [f32::INFINITY;3];
	hi = [f32::NEG_INFINITY;3];
	for &[x,y,z] in &mesh.positions {
		let (x,y) = if along_x { (x,y) } else { (y,-x) };
		let d = 0.34*x + 0.94*y;
		let h = 0.94*x - 0.34*y;
		let v = -0.94*z - 0.34*d;
		let p = [0.94*h + 0.34*v, 0.94*v - 0.34*h, 0.34*z - 0.94*d];
		for i in 0..2 {
			lo[i] = lo[i].min(p[i]);
			hi[i] = hi[i].max(p[i]);
		}
		points.push(p);
	}
	let extent = (hi[0]-lo[0]).max(hi[1]-lo[1]);
	if !extent.is_finite() || extent <= 0.0 { return None; }
	for p in &mut points {
		for i in 0..2 { p[i] = (p[i]-(lo[i]+hi[i])*0.5)*(N-6) as f32/extent + N as f32*0.5; }
	}
	Some(points)
}

fn edge(a: Point, b: Point, x: f32, y: f32) -> f32 {
	(b[0]-a[0])*(y-a[1]) - (b[1]-a[1])*(x-a[0])
}

pub fn render(mesh: &Mesh, textures: &HashMap<u32, Texture>) -> Option<(u32,u32,Vec<u8>)> {
	let points = project(mesh)?;
	let mut rgba = vec![0;N*N*4];
	let mut depth = vec![f32::NEG_INFINITY;N*N];
	let mut visible = false;
	for &(key, [a,b,c]) in &mesh.faces {
		let [i,j,k] = [a as usize,b as usize,c as usize];
		let (a,b,c) = (*points.get(i)?,*points.get(j)?,*points.get(k)?);
		let area = edge(a,b,c[0],c[1]);
		if area.abs() < 0.0001 { continue; }
		let Some(tex) = textures.get(&(key & KEY_MASK)).filter(|t| t.w > 0 && t.h > 0) else { continue };
		let [ta,tb,tc] = [i,j,k].map(|idx| mesh.uvs.get(idx).copied().unwrap_or_default());
		let light = |idx:usize| mesh.normals.get(idx).map_or(1.35, |n| 1.3 + n[2]*0.55 - n[1]*0.23);
		let [la,lb,lc] = [i,j,k].map(light);
		let span = |axis:usize| {
			let lo = a[axis].min(b[axis]).min(c[axis]).floor() as usize;
			let hi = a[axis].max(b[axis]).max(c[axis]).ceil() as usize;
			lo..hi.min(N)
		};
		for y in span(1) {
			for x in span(0) {
				let (px,py) = (x as f32 + 0.5,y as f32 + 0.5);
				let u = edge(b,c,px,py)/area;
				let v = edge(c,a,px,py)/area;
				let w = 1.0-u-v;
				if u.min(v).min(w) < -0.0001 { continue; }
				let p = y*N+x;
				let z = u*a[2]+v*b[2]+w*c[2];
				if z <= depth[p] { continue; }
				let sample = |axis:usize, len:usize| {
					let t = u*ta[axis]+v*tb[axis]+w*tc[axis];
					((t.rem_euclid(1.0)*len as f32) as usize).min(len-1)
				};
				let color = tex.rgba.get(sample(1,tex.h)*tex.w + sample(0,tex.w))?;
				if color[3] < 8 { continue; }
				depth[p] = z;
				let intensity = u*la+v*lb+w*lc;
				for n in 0..3 { rgba[p*4+n] = (color[n] as f32*intensity) as u8; }
				rgba[p*4+3] = 255;
				visible = true;
			}
		}
	}
	visible.then_some((N as u32,N as u32,rgba))
}

#[test]
fn transparent_texels_leave_the_underlying_mesh_visible() {
	let mut mesh = Mesh::new("plate".into());
	mesh.positions = vec![[0.0,0.0,0.0],[1.0,0.0,0.0],[0.0,0.0,1.0]];
	mesh.faces = vec![(3,[0,1,2]),(4,[0,1,2])];
	let tex = |pixel| Texture { w:1, h:1, rgba:vec![pixel] };
	let textures = HashMap::from([(3,tex([100,0,0,0])), (4,tex([0,100,0,255]))]);
	let (_,_,rgba) = render(&mesh,&textures).unwrap();
	assert!(rgba.chunks_exact(4).any(|p| p[0]==0 && p[1]>0 && p[3]==255));
	assert!(rgba.chunks_exact(4).any(|p| p[3]==0));
	mesh.faces.truncate(1);
	assert!(render(&mesh,&textures).is_none());
}


/// A luminous profile of the same mesh. Keep breaks at occluding edges and
/// changes of surface orientation so similar long or compact objects remain distinct.
pub fn silhouette(mesh:&Mesh)->Option<(u32,u32,Vec<u8>)>{
    const N:usize=512;
    let mut pts=project(mesh)?;
    // Oversample the profile, keeping a clear safety margin inside every plate.
    for p in &mut pts {for x in &mut p[..2]{*x=(*x-64.)*3.48+256.;}}
    let mut z=vec![f32::NEG_INFINITY;N*N];
    let mut shade=vec![0.;N*N];
    let mut any=false;
    for &(_,ids) in &mesh.faces{
        let [i,j,k]=ids.map(|v|v as usize);
        let (a,b,c)=(*pts.get(i)?,*pts.get(j)?,*pts.get(k)?);
        let area=edge(a,b,c[0],c[1]);
        if area.abs()<0.0001{continue;}
        let light=|i|mesh.normals.get(i).map_or(0.7,|n:&Point|0.62+0.28*n[2]-0.18*n[1]);
        let span=|d:usize| (a[d].min(b[d]).min(c[d]).floor() as usize)..(a[d].max(b[d]).max(c[d]).ceil() as usize).min(N);
        for y in span(1){for x in span(0){
            let (px,py)=(x as f32+0.5,y as f32+0.5);
            let u=edge(b,c,px,py)/area;
            let v=edge(c,a,px,py)/area;
            let w=1.-u-v;
            if u.min(v).min(w)<0.{continue}
            let h=u*a[2]+v*b[2]+w*c[2];
            let at=y*N+x;
            if h>z[at]{
                any=true;
                z[at]=h;
                shade[at]=u*light(i)+v*light(j)+w*light(k);
            }
        }}
    }
    const W:usize=N/4;
    let mut out=vec![0u8;W*W*4];
    let (lo,hi)=z.iter().copied().filter(|x|x.is_finite()).fold((f32::INFINITY,f32::NEG_INFINITY),|(a,b),c|(a.min(c),b.max(c)));
    for y in 1..W-1 {for x in 1..W-1{
        let mut coverage=0;
        let mut light=0.;
        let mut near=0.;
        for dy in 0..4{for dx in 0..4{
            let j=(y*4+dy)*N+x*4+dx;
            if z[j].is_finite(){
                coverage+=1;
                light+=shade[j];
                near+=(z[j]-lo)/(hi-lo).max(0.00001);
            }
        }}
        let i=4*(y*W+x);
        let bright=light*0.32+near*0.34+(1.-y as f32/W as f32)*0.34*coverage as f32>coverage as f32*0.61;
        let rgb=if bright{[165,250,255]}else{[30,149,191]};
        out[i..i+3].copy_from_slice(&rgb);
        out[i+3]=((coverage*255+8)/16) as u8;
    }}
    // Resolve interior color separately from coverage. Tiny changes of surface
    // normal must not turn into a broken line when the profile is only 32 px.
    let src=out.clone();
    for y in 2..W-2{for x in 2..W-2{
        let at=4*(y*W+x);
        if src[at+3]==0{continue;}
        let (mut value,mut weight)=(0.,0.);
        for j in y-2..=y+2{for i in x-2..=x+2{
            let k=(j*W+i)*4;
            let w=((3-i.abs_diff(x))*(3-j.abs_diff(y))) as f32 * f32::from(src[k+3]);
            weight+=w;
            if src[k]>100{value+=w;}
        }}
        let t=((value/weight-0.34)*3.125).clamp(0.,1.);
        out[at..at+3].copy_from_slice(&[(30.+135.*t)as u8,(149.+101.*t)as u8,(191.+64.*t)as u8]);
    }}
    any.then_some((W as u32,W as u32,out))
}
