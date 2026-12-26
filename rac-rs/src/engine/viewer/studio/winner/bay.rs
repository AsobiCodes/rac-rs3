//! Live optical windows. A continuous gallery shades every pane together.
//! Keep the streaming path for older, independent window surveys.
use super::{backend,passtime,projection};
use backend::{aperture::PortalBasis,portal::{Portal,Window}};
use std::{path::PathBuf,sync::mpsc::{Receiver,TryRecvError}};
use wgpu::{Device,Queue,CommandEncoder};
#[derive(Clone)]
struct Survey {
    basis:PortalBasis, glass:Vec<[f32;3]>, dir:PathBuf, sums:Vec<u32>,
}
struct Resident { index:usize, water:Portal, pane:Window, turn:turning::Turning }
pub(super) struct Bay {
    seal:seal::Seal, surveys:Vec<Survey>, live:Vec<Resident>, pending:Option<Receiver<Option<Resident>>>,
    requested:usize, failed:Vec<usize>, last:Option<usize>,
}
fn checked(dir:&std::path::Path,name:&str,sum:u32)->Option<Vec<u8>> {
    let path=dir.join(format!("{name}.bin"));
    if !(1..=64<<20).contains(&crate::slim::size(&path).ok()?){return None;}
    let v=crate::slim::read(path).ok()?;
    (crc32fast::hash(&v)==sum).then_some(v)
}
impl Survey {
    /// [P84 INSTALL] The folder of a line is relative to the .bay file (`reef\Dock`); a full path is taken as it is.
    fn parse(root:&std::path::Path,line:&str)->Option<Self>{
        let mut cols=line.split('\t');
        let dir=root.join(cols.next()?.replace('\\',"/"));
        let x=cols.next()?.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>,_>>().ok()?;
        if x.len()!=17 || !x.iter().all(|v|v.is_finite()){return None;}
        let basis=PortalBasis{origin:x[..3].try_into().ok()?,local_axes:std::array::from_fn(|i|
            [x[3+3*i],x[4+3*i],x[5+3*i]]),units_per_metre:x[12],panes:x[13..].try_into().ok()?};
        let sums=cols.map(|v|u32::from_str_radix(v,16)).collect::<Result<Vec<_>,_>>().ok()?;
        if sums.len()!=13{return None;}
        let v=checked(&dir,"aperture_world",sums[12])?;
        if v.len()%36!=0 || v.len()>1<<20{return None;}
        let glass=bytemuck::try_cast_slice(&v).ok()?.to_vec();
        Some(Self{dir,basis,glass,sums})
    }
    fn create(&self,d:&Device,q:&Queue,index:usize)->Option<Resident>{
        let mut data=backend::Data::new();
        for (name,&crc) in backend::portal::INPUTS.into_iter().zip(&self.sums) {
            if name!="station" {data.insert(name.into(),checked(&self.dir,name,crc)?);}
        }
        let counts=bytemuck::try_cast_slice::<u8,u32>(&data["counts"]).ok();
        if !counts.is_some_and(|c|c.len()>=9 && c[8]>=1 && c[8]<=c[3] && c[3]<=c[4]
            && u64::from(c[4])*20<=data["draw"].len() as u64) {
            static WARN:std::sync::Once=std::sync::Once::new();
            WARN.call_once(||eprintln!("winner: invalid bay draw ranges, skipping window water"));
            return None;
        }
        let n=data["Garden_color"].len();
        let side=((n/4) as f64).sqrt() as usize;
        if !(1..=4096).contains(&side) || n!=side*side*4 || data["Garden_relief"].len()!=n {return None;}
        let water=Portal::new(d,q,&data,false);
        let pane=Window::new(d,&water,self.glass.len() as u32);
        let turn=turning::Turning::new(&data["clumps"]);
        Some(Resident{index,water,pane,turn})
    }
}
impl Bay {
    pub(super) fn load(d:&Device,q:&Queue,level:usize)->Option<Self>{
        if crate::devtune::f32("winner_ocean",1.)<0.5{return None;}
        let path=PathBuf::from(std::env::var_os("RAC_STUDIO_RESPONSE")?).join(format!("{level:02}.bay"));
        let src=std::fs::read_to_string(&path).ok()?;
        let root=path.parent()?;
        let surveys:Vec<_>=crate::refused::check(&path,src.lines().take(32).map(|l|Survey::parse(root,l)).collect::<Option<_>>(),"a line of it, or a file it names, is missing or wrong: no water behind the windows")?;
        let first=surveys.first()?.create(d,q,0)?;
        let mut live=vec![first];
        // Complete circular rooms are separate optical spaces. Bind their
        // resources before the room opens. No swap when crossing a pillar.
        if surveys.len()<=3 && surveys.iter().all(|s|s.basis.panes[0]<0.) {
            for (i,s) in surveys.iter().enumerate().skip(1) {live.push(s.create(d,q,i)?);}
            eprintln!("winner: continuous gallery, {} chambers and {} glass faces",live.len(),
                surveys.iter().map(|s|s.glass.len()/3).sum::<usize>());
        }
        eprintln!("winner: {} surveyed windows, arrival water ready",surveys.len());
        let seal=seal::Seal::new(d,surveys.iter().map(|s|s.glass.len()).max()?);
        Some(Self{seal,surveys,live,pending:None,requested:0,failed:vec![],last:None})
    }
    fn receive(&mut self){
        if let Some(rx)=&self.pending {
            match rx.try_recv(){
                Ok(Some(item))=>self.live.push(item),
                Err(TryRecvError::Empty)=>return,
                _=>self.failed.push(self.requested),
            }
            self.pending=None;
        }
    }
    fn request(&mut self,d:&Device,q:&Queue,index:usize){
        if self.pending.is_some() || self.failed.contains(&index) || self.live.iter().any(|r|r.index==index){return;}
        let (tx,rx)=std::sync::mpsc::sync_channel(1);
        let (d,q,s)=(d.clone(),q.clone(),self.surveys[index].clone());
        self.requested=index;
        self.pending=Some(rx);
        let _=std::thread::Builder::new().name("window-water".into()).spawn(move||{
            let _=tx.send(s.create(&d,&q,index));
        });
    }
    pub(super) fn draw(&mut self,d:&Device,q:&Queue,e:&mut CommandEncoder,r:&backend::Renderer,cam:&backend::Camera,far:f32,scene:&crate::viewer::Scene){
        self.receive();
        let mut visible=Vec::new();
        let near=projection::RETAIL_NEAR;
        for (i,s) in self.surveys.iter().enumerate(){
            let p=s.basis.to_local(cam.eye);
            let d2=p.iter().map(|x|x*x).sum::<f32>();
            let [radius,slope,floor,ceiling]=s.basis.panes;
            if radius<0. {
                // Outside the hull the station windows must never project
                // water back onto the surrounding buildings or ground.
                let rim=-radius+p[2]*slope+0.69;
                if p[2]<floor-0.18 || p[2]>ceiling+1.6 || p[0]*p[0]+p[1]*p[1]>rim*rim {continue;}
            }
            if d2>18.*18. {continue;}
            if let Some(view)=s.basis.project(cam,near,far,&s.glass).filter(|v|!v.clip.is_empty()) {
                visible.push((i,d2,view));
            }
        }
        visible.sort_by(|a,b|a.1.total_cmp(&b.1));
        if let Some(&(i,_,_))=visible.first(){self.request(d,q,i);}
        let Some((k,view))=visible.into_iter().find_map(|(i,_,view)|
            self.live.iter().position(|v|v.index==i).map(|k|(k,view))) else {
            self.last=None; return;
        };
        let mut item=self.live.remove(k);
        let i=item.index;
        let s=&self.surveys[i];
        let stamp=passtime::open(e,"window ocean");
        item.pane.upload(q,&view.clip);
        item.turn.follow(q,&item.water.items,&s.basis,scene);
        air::fill(q,&item.water,&s.basis);
        let mut lens=view.lens;
        // A floor pane is wet at its rim only.
        lens[6][2]=if crate::devtune::f32("floor_pane",1.)>0.5 {1.}else{0.};
        item.water.record(q,e,&lens,None);
        item.pane.record(e,&r.linear,&r.depth);
        self.seal.record(q,e,&r.depth,&view.clip);
        passtime::close(e,stamp);
        if self.last!=Some(i){
            eprintln!("winner: live window {} from {:?}",s.dir.display(),cam.eye);
            self.last=Some(i);
        }
        self.live.push(item);
        if self.live.len()>3 {self.live.remove(0);}
    }
}

mod air;
mod seal;
pub(super) mod turning;

pub(super) fn boot(device:&wgpu::Device) {
    let _=seal::Seal::new(device,3);
}
