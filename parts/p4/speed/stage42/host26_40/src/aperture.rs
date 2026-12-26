//! Camera and actual host glass are sampled in the same frame as the opaque depth.
//! No recorded poses, screen masks, map names or file IO.
use super::Camera;
pub type V=[f32;3];
#[derive(Clone,Copy)]
pub struct PortalBasis {
    pub origin:V, pub local_axes:[V;3], pub units_per_metre:f32,
    pub panes:[f32;4],
}
pub struct Projection {
    pub lens:[[f32;4];7],
    pub clip:Vec<[f32;4]>,
}
fn dot(a:V,b:V)->f32{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn sub(a:V,b:V)->V{std::array::from_fn(|j|a[j]-b[j])}
impl PortalBasis {
    pub fn to_local(self,p:V)->V{self.local_axes.map(|v|dot(v,sub(p,self.origin))/self.units_per_metre)}
    pub fn to_world(self,p:V)->V{
        std::array::from_fn(|j|self.origin[j]+self.units_per_metre*dot(p,self.local_axes.map(|a|a[j])))
    }
    /// Input must already be triangulated in current world coordinates. Accepts concave windows,
    /// separate panes and holes. The hardware clips triangles crossing the near plane.
    pub fn project(self,cam:&Camera,near:f32,far:f32,glass:&[V])->Option<Projection>{
        if !self.origin.iter().chain(self.panes.iter()).chain(cam.eye.iter())
            .chain(cam.right.iter()).chain(cam.up.iter()).chain(cam.forward.iter())
            .chain(cam.jitter.iter()).chain([far,cam.seconds,self.units_per_metre].iter())
            .all(|v|v.is_finite()){return None;}
        let scale=self.units_per_metre;
        let [tx,ty]=cam.tan_half;
        let (hx,hy)=(super::extent::w() as f32*0.5,super::extent::h() as f32*0.5);
        if !(near>0. && far>near && tx>0. && ty>0. && scale>0. && (hx*ty/(tx*hy)-1.).abs()<0.01)
            || glass.len()%3!=0 || glass.iter().flatten().any(|v|!v.is_finite()){return None;}
        for (i,&v) in self.local_axes.iter().enumerate(){
            for (j,&w) in self.local_axes.iter().enumerate(){
                if !( (dot(v,w)-if i==j{1.}else{0.}).abs()<0.001 ){return None;}
            }
        }
        let mut lens=[[0.;4];7];
        lens[6]=[hx*2.,hy*2.,0.,0.];
        // The independent reef depth is in metres. Only the glass shares host depth.
        lens[0]=[cam.seconds,1.,hx/tx,0.075];
        lens[1][3]=cam.jitter[0];
        lens[2][3]=cam.jitter[1];
        lens[1][..3].copy_from_slice(&self.to_local(cam.eye));
        for (i,v) in [cam.right,cam.up,cam.forward].into_iter().enumerate(){
            lens[i+2][..3].copy_from_slice(&self.local_axes.map(|w|dot(w,v)));
        }
        lens[5]=self.panes;
        let mut clip=Vec::with_capacity(glass.len());
        for tri in glass.chunks_exact(3){
            let mut verts=[[0.;4];3];
            for (p,q) in tri.iter().zip(&mut verts){
                let v=sub(*p,cam.eye);let z=dot(cam.forward,v);
                // Put the inner face of a surveyed glass shell just ahead
                // of its original colour/metal layers. Keep the true screen
                // outline. Bias in world units, never towards the near plane.
                let skin=if self.panes[0]<0. && z>near*2. {0.016f32.min(z*0.004)}else{0.};
                let offset=if skin>0. {near*far/(far-near)*skin/(z-skin)}else{0.};
                *q=[dot(cam.right,v)/tx+cam.jitter[0]*z/hx,dot(cam.up,v)/ty-cam.jitter[1]*z/hy,
                    near*(far-z)/(far-near)+offset,z];
            }
            if verts.iter().all(|v|v[3]<near)||verts.iter().all(|v|v[3]>far){continue;}
            if [0,1].iter().any(|&i|verts.iter().all(|v|v[i]>v[3])||verts.iter().all(|v|v[i]< -v[3])){continue;}
            clip.extend(verts);
        }
        Some(Projection{lens,clip})
    }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn moving_plane_and_finite_clip(){
  let b=PortalBasis{origin:[7.,3.,5.],local_axes:[[0.,1.,0.],[-1.,0.,0.],[0.,0.,1.]],units_per_metre:3.,panes:[0.;4]};
  let cam=Camera{eye:[4.,3.,5.],forward:[-1.,0.,0.],right:[0.,1.,0.],up:[0.,0.,1.],tan_half:[1.,0.5625],jitter:[0.5,-0.5],seconds:1.,occlusion:false};
  assert_eq!(b.to_world(b.to_local(cam.eye)),cam.eye);
  let glass=[[3.,3.,5.],[4.5,4.,5.],[3.,3.,5.5]];
  let a=b.project(&cam,0.2,100.,&glass).unwrap();
  assert_eq!(a.lens[1],[0.,1.,0.,0.5]);
  assert_eq!(a.lens[2][3],-0.5);
  assert_eq!(a.lens[0][3],0.075);
  assert_eq!(a.clip.len(),3);
  assert!((a.clip[0][2]-0.2*99./99.8).abs()<1e-6);
  assert!(a.clip[1][3]<0.);
  assert!(b.project(&cam,0.2,100.,&glass[..2]).is_none());
 }
}
