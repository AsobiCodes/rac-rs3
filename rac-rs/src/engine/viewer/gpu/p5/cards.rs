//! Optional far geometry for calibrated plant and moss meshes. Keep the
//! original bounds and draw the indexed shell if the matched bake is absent.
use super::{Matrix, SceneCtx, Texture};
use super::bands::{Band,V,dot,cross,unit};
use wgpu::{RenderPipeline, Device};
mod pipeline;
pub(in crate::viewer) use pipeline::Pipes;
pub(super) type Instance = [[f32;4];9];

pub(super) struct Atlas {
    pub bind: wgpu::BindGroup,
    directions: Vec<V>,
}
fn basis(d:V)->(V,V) {
    let x=if d[0]==0. && d[1]==0. {[1.,0.,0.]} else {unit([-d[1],d[0],0.])};
    (x,cross(d,x))
}
impl Atlas {
    pub(super) fn load(ctx:&SceneCtx,b:&Band) -> Option<Self> {
        if b.flags&4==0 || crate::devtune::f32("scene_cards",0.)<0.5 {return None;}
        let folder=std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_CARD_ATLAS")?);
        let id:String=b.tile.iter().map(|x|format!("{x:02x}")).collect();
        let data=super::tiers::read(&folder.join(format!("{id}.rgba8")))?;
        let w=u32::from_le_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let h=u32::from_le_bytes(data.get(4..8)?.try_into().ok()?) as usize;
        let r=match (w,h) {(336,192)=>1i32,(960,960)=>4i32,_=>return None};
        if data.len()!=8+w*h*4 {return None;}
        let t=Texture {w:w as _,h:h as _,rgba:bytemuck::cast_slice(&data[8..]).to_vec()};
        let bind=ctx.upload(Some(&t),&ctx.sampler);
        let mut directions=Vec::new();
        for x in -r..=r {for y in -r..=r {for z in -r..=r {
            if x.abs().max(y.abs()).max(z.abs())==r {directions.push(unit([x as f32,y as f32,z as f32]));}
        }}}
        Some(Self {bind,directions})
    }
    pub(super) fn instance(&self,t:Matrix,b:&Band,d:V,gain:[f32;4])->Option<Instance> {
        let mut top=[(-2.,0usize);3];
        for (i,&v) in self.directions.iter().enumerate() {
            let score=dot(v,d);
            if let Some(k)=top.iter().position(|&(s,_)|score>s) {
                top.copy_within(k..2,k+1);
                top[k]=(score,i);
            }
        }
        let (x,y)=basis(d);
        let mut a=[[0.;4];9];
        for j in 0..3 {
            let row=[t[j*4],t[j*4+1],t[j*4+2]];
            a[0][j]=dot(row,b.center)+t[j*4+3];
            a[1][j]=dot(row,x)*b.diameter;
            a[2][j]=dot(row,y)*b.diameter;
        }
        let mut sum=0.;
        for (k,(score,i)) in top.into_iter().enumerate() {
            let (u,v)=basis(self.directions[i]);
            let (m,n,p,q)=(dot(x,u),dot(x,v),dot(y,u),dot(y,v));
            let det=m*q-n*p;
            if det.abs()<1e-5 {return None;}
            a[3+k]=[q/det,-n/det,-p/det,m/det];
            a[6][k]=i as f32;
            a[7][k]=(1.00001-score.clamp(-1.,1.)).powf(-1.6);
            sum+=a[7][k];
        }
        for w in &mut a[7][..3] {*w/=sum;}
        a[8]=gain;
        Some(a)
    }
}
pub(super) struct Draws {
    pub atlases: Vec<Option<Atlas>>,
    pub gpu: Option<wgpu::Buffer>,
    pub list: Vec<(usize,std::ops::Range<u32>)>,
    pub data: Vec<Instance>,
}
impl Draws {
    pub fn new(ctx:&SceneCtx,parts:&[super::Part],n:usize)->Self {
        let atlases:Vec<_>=parts.iter().map(|p|p.adaptive.as_deref().and_then(|b|Atlas::load(ctx,b))).collect();
        let gpu=atlases.iter().any(Option::is_some).then(||ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label:Some("distant plant instances"),size:(n.max(1)*std::mem::size_of::<Instance>()) as u64,
            mapped_at_creation:false,usage:wgpu::BufferUsages::VERTEX|wgpu::BufferUsages::COPY_DST,
        }));
        Self { atlases,gpu,list:Vec::new(),data:Vec::new() }
    }
    pub fn push(&mut self,mesh:usize,item:Instance) {
        let index=self.data.len() as u32;
        self.data.push(item);
        if let Some((_,range))=self.list.last_mut().filter(|(k,_)|*k==mesh){range.end+=1;}
        else {self.list.push((mesh,index..index+1));}
    }
    pub fn draw(&self,pass:&mut wgpu::RenderPass<'_>,pipe:&RenderPipeline) {
        let Some(buf)=&self.gpu else {return};
        if self.list.is_empty(){return;}
        pass.set_pipeline(pipe);
        pass.set_vertex_buffer(0,buf.slice(..));
        for (mesh,range) in &self.list {
            pass.set_bind_group(1,&self.atlases[*mesh].as_ref().unwrap().bind,&[]);
            pass.draw(0..6,range.clone());
        }
    }
}
