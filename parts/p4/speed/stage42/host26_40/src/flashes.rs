use super::Camera;
mod cluster;
mod pool;
pub(crate) use pool::Pool;
pub const MAX_DYNAMIC_LIGHTS: usize = 64;
const GRID: [usize; 3] = [16,9,24];
pub(crate) const BASE:usize=2128;
const MASK:usize=BASE+12*MAX_DYNAMIC_LIGHTS;
pub(crate) const WORDS:usize=MASK+16*9*24*2;
#[derive(Clone, Copy, Debug, Default)]
pub struct DynamicLight {
    pub position:[f32;3], pub radius:f32, pub rgb:[f32;3], pub intensity:f32,
    pub half_segment:[f32;3], pub soft_radius:f32,
}
impl DynamicLight {
    pub(crate) fn valid(&self)->bool {
        self.position.iter().chain(&self.half_segment).all(|x|x.is_finite())
        && self.rgb.iter().all(|x|x.is_finite() && *x>=0.)
        && [self.radius,self.intensity,self.soft_radius].iter().all(|x|x.is_finite()&&*x>0.)
    }
}
fn dot(a:[f32;3], b:[f32;3])->f32{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn slice(z:f32)->usize { ((z.max(0.125).log2()*2.+6.).floor() as usize).min(GRID[2]-1) }
#[cfg(test)]
fn bin(cam:Camera, lights:&mut Vec<DynamicLight>, frame:&mut[f32]){
    record(cam,lights,frame,false)
}
pub(crate) fn record(cam:Camera, lights:&mut Vec<DynamicLight>, frame:&mut[f32],plain:bool){
    let trim=plain && crate::programs::geology::tuned("flash_cells",0.)>0.5;
    let grid=if trim { cluster::Grid::new(cam) }else{ None };
    let report=trim && crate::programs::geology::tuned("winner_lamp_log",0.)>1.5;
    let mut offered = 0usize;
    frame[2127]=lights.len() as f32;
    if lights.is_empty(){return;}
    // Count only a verified suffix of negative-intensity strips. Other
    // writers read a threshold or truncate to the unchanged integer.
    if crate::programs::geology::tuned("flash_span",0.)>0.5 &&
        lights.last().is_some_and(|s| s.intensity<0.) &&
        std::env::var_os("RAC_E28_TAP").is_none() {
        let n=lights.iter().rposition(|s| !(s.intensity<0.)).map_or(0, |i|i+1);
        frame[2127]+=(n+1) as f32/128.;
    }
    frame[MASK..].fill(0.);
    for (i,s) in lights.drain(..).enumerate(){
        let base=BASE+i*12;
        for (k,(v,w)) in [(s.position,s.radius),(s.rgb,s.intensity),(s.half_segment,s.soft_radius)].into_iter().enumerate(){
            frame[base+4*k..base+4*k+3].copy_from_slice(&v);
            frame[base+4*k+3]=w;
        }
        let offset=std::array::from_fn(|j|s.position[j]-cam.eye[j]);
        let z=dot(cam.forward,offset);
        let half=dot(cam.forward,s.half_segment).abs()+s.radius;
        if z+half<=0. {continue;}
        let near=(z-half).max(0.0001);
        let far=(z+half).max(near);
        let bound=|axis:[f32;3],sign:f32,k:usize|{
            let x=dot(axis,offset)*sign;
            let w=dot(axis,s.half_segment).abs()+s.radius;
            let lo=((x-w)/near).min((x-w)/far);
            let hi=((x+w)/near).max((x+w)/far);
            let tile=|a:f32| (a/cam.tan_half[k]+1.)*0.5*GRID[k]as f32;
            let clip=|v:f32|v.clamp(0.,GRID[k]as f32)as usize;
            clip((tile(lo)-0.02).floor())..clip((tile(hi)+0.02).ceil())
        };
        let xs=bound(cam.right,1.,0);let ys=bound(cam.up,-1.,1);
        let bound=grid.as_ref().and_then(|g|g.sphere(cam,&s,offset).map(|p|(g,p)));
        for layer in slice(near).saturating_sub(1)..=(slice(far)+1).min(23){
            if report {offered+=ys.len()*xs.len();}
            let mask=if let Some((g,p))=&bound {
                let Some(t)=p.footprint(g,layer) else { continue };
                Some(t)
            } else {None};
            for y in ys.clone(){for x in xs.clone(){
                if let Some((dx,dy,r))=&mask && dx[x]+dy[y] > *r {continue;}
                let j=MASK+2*(x+16*(y+9*layer))+i/32;
                frame[j]=f32::from_bits(frame[j].to_bits()|(1u32<<(i%32)));
            }}
        }
    }
    if report {
        let written=frame[MASK..].iter().map(|x|x.to_bits().count_ones()).sum::<u32>();
        eprintln!("winner lamps: CPU cells {written} of {offered}");
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn mask_and_expiry(){
        let c=Camera{eye:[0.;3],forward:[0.,0.,1.],right:[1.,0.,0.],up:[0.,1.,0.],tan_half:[1.,0.5625],jitter:[0.;2],seconds:0.,occlusion:false};
        let s=DynamicLight{position:[0.,0.,3.],rgb:[1.,0.,0.],radius:0.4,intensity:1.,half_segment:[1.,0.,0.],soft_radius:0.1};
        assert!(s.valid());assert!(!DynamicLight::default().valid());
        let mut a=vec![0.;WORDS];let mut l=vec![s;64];bin(c,&mut l,&mut a);
        let j=MASK+2*(8+16*(4+9*slice(3.)));
        assert_eq!(a[j].to_bits(),u32::MAX);assert_eq!(a[j+1].to_bits(),u32::MAX);
        assert!(l.is_empty());bin(c,&mut l,&mut a);assert_eq!(a[2127],0.);
        l.push(DynamicLight{position:[0.,0.,-2.],..s});bin(c,&mut l,&mut a);
        assert!(a[MASK..].iter().all(|x|x.to_bits()==0));
    }
}
