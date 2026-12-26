//! Indexed distance calibration. Signed streams are paired at staging. Missing
//! view tables use the authored index-only bands, never a placeholder billboard.
use super::{LayerSet, Part, Matrix, Path, SceneCtx, norm};
use crate::viewer::presenter::GatedQueue;
use wgpu::util::DeviceExt;
pub(super) type V = [f32;3];
#[derive(Clone)]
pub(super) struct Band {
    pub(super) flags: u32, pub(super) center: V, pub(super) start: [f32;2], gain: [[V;8];3],
    pub(super) tile:[u8;16], pub(super) diameter:f32, pub(super) card:f32,
}
pub(super) fn read(path: &Path, n: usize) -> Option<Vec<Band>> {
    if crate::slim::size(path).ok()? != (124 + n*348) as u64 { return None; }
    let b = crate::slim::read(path).ok()?;
    if b.len() != 124 + n*348 { return None; }
    if &b[..8] != b"P5BAND01" || u32::from_le_bytes(b[12..16].try_into().ok()?) as usize != n { return None; }
    b[124..].chunks_exact(348).map(|r| {
        let f = |i: usize| f32::from_le_bytes(r[i..i+4].try_into().unwrap());
        let flags = u32::from_le_bytes(r[0..4].try_into().ok()?);
        let start = [f(32),f(36)];
        if flags & !15 != 0 || !start.iter().all(|v| v.is_finite() && *v>0.) || start[1] < start[0] { return None; }
        let center = std::array::from_fn(|j| f(16+j*4));
        let gain: [[V;8];3] = std::array::from_fn(|t| std::array::from_fn(|i| std::array::from_fn(|j| f(60+t*96+i*12+j*4))));
        if !center.iter().all(|v| v.is_finite()) || !gain.iter().flatten().flatten().all(|v| v.is_finite() && (0.0..=4.0).contains(v)) { return None; }
        let (diameter,card)=(f(28),f(40));
        if flags&4!=0 && (!diameter.is_finite() || diameter<=0. || !card.is_finite() || card<start[0]) {return None;}
        Some(Band {flags,center,start,gain,diameter,card,tile:r[44..60].try_into().ok()?})
    }).collect()
}
pub(super) fn dot(a: V, b: V) -> f32 { a[0]*b[0]+a[1]*b[1]+a[2]*b[2] }
pub(super) fn cross(a: V,b: V) -> V { std::array::from_fn(|i| a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3]) }
pub(super) fn unit(v: V) -> V { let len=norm(v).max(1e-12); v.map(|x|x/len) }
struct Transform { inverse: [V;3], offset: V, scale: f32 }
impl Transform {
    fn new(t: &Matrix) -> Self {
        let [a,b,c]: [V;3] = std::array::from_fn(|i| std::array::from_fn(|j|t[4*j+i]));
        let det=dot(a,cross(b,c));
        let inverse=[cross(b,c),cross(c,a),cross(a,b)].map(|v|v.map(|e|e/det));
        // Largest eigenvalue of M^T M for an arbitrary rotation, scale or shear.
        let (x,y,z)=(dot(a,a),dot(b,b),dot(c,c));
        let (u,v,w)=(dot(a,b),dot(a,c),dot(b,c));
        let q=(x+y+z)/3.;
        let (i,j,k)=(x-q,y-q,z-q);
        let p=((i*i+j*j+k*k+2.*(u*u+v*v+w*w))/6.).sqrt();
        let r=(i*j*k+2.*u*v*w-i*w*w-j*v*v-k*u*u)/(2.*p*p*p).max(1e-30);
        let scale=(q+2.*p*(r.clamp(-1.,1.).acos()/3.).cos()).sqrt();
        Self {inverse,offset:[t[3],t[7],t[11]],scale:if det.abs()<1e-12 {f32::INFINITY} else {scale}}
    }
    fn direction(&self,eye:V,b:&Band)->V {
        let delta=std::array::from_fn(|j| eye[j]-self.offset[j]);
        unit(std::array::from_fn(|j| dot(delta,self.inverse[j])-b.center[j]))
    }
    fn correction(&self,dir:V,b:&Band,kind:usize) -> [f32;4] {
        let axes=[[0.39,-1.,0.38],[-0.44,0.37,1.],[1.,0.37,-0.43],[-1.,-0.38,0.41],
            [-0.4,1.,-0.38],[0.36,0.41,-1.],[1.,-0.45,0.95],[-1.,0.91,0.38]];
        let mut sum=[0.;4];
        let mut denom=0.;
        for (axis,gain) in axes.into_iter().zip(b.gain[kind]) {
            let t=1.00001-dot(dir,unit(axis)).clamp(-1.,1.);
            let weight=1./(t*t);
            for j in 0..3 { sum[j]+=weight*gain[j]; }
            denom+=weight;
        }
        for x in &mut sum[..3] { *x/=denom; }
        sum[3]=((b.flags>>kind)&1) as f32;
        sum
    }
}
const IDENTITY: [f32;4]=[1.,1.,1.,0.];
pub(super) struct Calibration {
    pub(super) gpu: wgpu::Buffer,
    transforms: Vec<Transform>, gain:Vec<[f32;4]>, tier: Vec<u8>,
    last: Option<([[f32;4];4], V, u32, u8)>,
}
impl Calibration {
    pub(super) fn new(ctx:&SceneCtx, matrices:&[Matrix], parts:&[Part])->Self {
        let mut gain=vec![IDENTITY;matrices.len()];
        let gpu=ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label:Some("instance calibration"), contents:bytemuck::cast_slice(&gain),
            usage:wgpu::BufferUsages::VERTEX|wgpu::BufferUsages::COPY_DST,
        });
        let transforms=if parts.iter().any(|p|p.adaptive.is_some()) { matrices.iter().map(Transform::new).collect() }
            else {gain=Vec::new();Vec::new()};
        Self {gpu,transforms,tier:vec![0;gain.len()],gain,last:None}
    }
    pub(super) fn level(&self,i:usize)->u8 {self.tier[i]}
}
impl LayerSet {
    pub(in crate::viewer) fn calibrate(&mut self, queue:&GatedQueue,m:[[f32;4];4],eye:V,width:u32,cards:bool) {
        let f=unit(std::array::from_fn(|i|m[i][3]));
        let right:V=std::array::from_fn(|i|m[i][0]);
        let focal=norm(cross(right,f))*0.5*width as f32/1922.56;
        #[cfg(feature="scene-winner")]
        super::step_rule::set_zoom(1./focal);
        for l in &mut self.layers {
            let data=&mut l.calibration;
            if data.transforms.is_empty() || data.last==Some((m,eye,width,crate::viewer::vegfx::want())) { continue; }
            data.last=Some((m,eye,width,crate::viewer::vegfx::want()));
            let mut dirty=false;
            l.cards.list.clear();
            l.cards.data.clear();
            let ps=super::visible::planes(m);
            let density=crate::viewer::vegfx::want();
            let turn=crate::devtune::f32("form_turn",1.)>0.5;
            for r in &l.runs {
                let part=&l.parts[r.mesh];
                let Some(b)=&part.adaptive else {continue};
                if r.tier.is_some_and(|(_,far,_,_)|
                    super::norm(std::array::from_fn(|j|r.center[j]-eye[j]))-r.radius>far) {continue;}
                for k in r.start as usize..r.end as usize {
                    let (p,extent)=l.boxes[k];
                    // By the true distance to its box (visibility.wgsl `cull`), so that a turn of the camera changes no form.
                    let z=if turn {super::norm(std::array::from_fn(|i|((p[i]-eye[i]).abs()-extent[i]).max(0.)))}
                        else {dot(std::array::from_fn(|i|p[i]-eye[i]),f)-dot(extent,f.map(f32::abs))};
                    let t=&data.transforms[k];
                    let d=z/(focal*t.scale);
                    let tier=if d>=b.start[1] && !part.far.is_empty(){2}
                        else if d>=b.start[0] && !part.light.is_empty(){1} else {0};
                    let dir=if tier==0 {[0.;3]} else {t.direction(eye,b)};
                    if cards && d>=b.card && tier!=0 && (r.low..=r.high).contains(&density) && !super::visible::outside(&ps,l.boxes[k])
                        && super::norm(std::array::from_fn(|j|r.center[j]-eye[j]))<=r.distance+r.radius {
                        if let Some(item)=l.cards.atlases[r.mesh].as_ref().and_then(|a|a.instance(l.transforms[k],b,dir,t.correction(dir,b,2))) {
                            l.cards.push(r.mesh,item);
                            data.tier[k]=255;
                            continue;
                        }
                    }
                    let gain=if tier==0 {IDENTITY} else {t.correction(dir,b,tier as usize-1)};
                    let tier=if tier==1 && b.flags&8!=0 && part.sectors.len()==98 {
                        3+super::sectors::nearest(dir)
                    } else {tier};
                    dirty |= data.gain[k]!=gain;
                    data.tier[k]=tier;
                    data.gain[k]=gain;
                }
            }
            if !l.cards.data.is_empty() {
                queue.write_buffer(l.cards.gpu.as_ref().unwrap(),0,bytemuck::cast_slice(&l.cards.data));
            }
            if dirty {queue.write_buffer(&data.gpu,0,bytemuck::cast_slice(&data.gain));}
            *self.cache.get_mut().unwrap_or_else(|e|e.into_inner())=Default::default();
        }
    }
}
