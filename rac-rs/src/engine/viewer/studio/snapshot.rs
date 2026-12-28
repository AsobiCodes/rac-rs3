//! One-shot export for hidden visual comparisons. Output goes exclusively
//! to a new child of the test profile. Nothing is written during normal play.
use super::super::{Gpu,Posed};
use rac_formats::mesh::Mesh;
use std::io::{BufWriter,Write,Result};
use std::fs::File;
use std::path::PathBuf;
use std::collections::BTreeMap;

pub struct Snapshot {
    dir:PathBuf,
    index:BufWriter<File>,
    materials:BTreeMap<u32,u64>,
}
fn words<T:bytemuck::Pod>(out:&mut impl Write,a:&[T])->Result<()> {
    out.write_all(&(a.len() as u32).to_le_bytes())?;
    out.write_all(bytemuck::cast_slice(a))
}
pub struct Instance<'a> {
    pub slot:usize, pub record:u32, pub class:u32, pub source:u64,pub part:Option<u32>,
    pub mesh:&'a Mesh, pub posed:Option<&'a Posed>, pub axes:[[f32;3];3],
    pub origin:[f32;3],pub scale:f32,pub alpha:u8,pub additive:bool,pub tint:Option<u32>,
}
impl Snapshot {
    pub fn begin(field:u64)->Option<Self>{
        if crate::devtune::f32("studio_capture",0.) as u64!=field || field==0 ||
            !std::env::var("RAC_TEST_WINDOW").is_ok_and(|s|s=="hidden"){return None;}
        let dir=PathBuf::from(std::env::var_os("RAC_PLAYER_DIR")?).join(format!("studio_{field:06}"));
        std::fs::create_dir(&dir).ok()?;
        let mut index=BufWriter::new(File::create_new(dir.join("slots.tsv")).ok()?);
        writeln!(index,"slot\trecord\tclass\tpart\tgeometry\talpha\tadditive\ttint\tscale\torigin\taxes\tsource").ok()?;
        Some(Self {dir,index,materials:BTreeMap::new()})
    }
    pub fn palette(&self,slot:usize,palette:&[[f32;12]])->Result<()> {
        let mut f=BufWriter::new(File::create_new(self.dir.join(format!("joints_{slot}.bin")))?);
        words(&mut f,palette)?;
        f.flush()
    }
    fn mesh(&mut self,unit:u32,m:&Mesh)->Result<u64>{
        if let Some(&id)=self.materials.get(&unit){return Ok(id);}
        let mut data=Vec::new();
        data.extend_from_slice(b"GEOMET01");
        words(&mut data,&m.positions)?;
        words(&mut data,&m.normals)?;
        words(&mut data,&m.uvs)?;
        words(&mut data,&m.colours)?;
        let faces=m.faces.iter().map(|&(mat,[a,b,c])|[mat,a,b,c]).collect::<Vec<_>>();
        words(&mut data,&faces)?;
        let hash=data.iter().fold(0xcbf29ce484222325u64,|h,&v|(h^v as u64).wrapping_mul(0x100000001b3));
        if !self.materials.values().any(|&v|v==hash){
            let mut out=File::create_new(self.dir.join(format!("{hash:016x}.mesh")))?;
            out.write_all(&data)?;
        }
        self.materials.insert(unit,hash);
        Ok(hash)
    }
    pub fn instance(&mut self,i:Instance<'_>)->Result<()> {
        let id=self.mesh(i.class,i.mesh)?;
        if let Some((pos,n))=i.posed{
            let mut f=BufWriter::new(File::create_new(self.dir.join(format!("pose_{}.bin",i.slot)))?);
            words(&mut f,pos)?;words(&mut f,n)?;f.flush()?;
        }
        writeln!(self.index,"{}\t{:x}\t{:x}\t{}\t{:016x}\t{}\t{}\t{:?}\t{}\t{:?}\t{:?}\t{:016x}",
            i.slot,i.record,i.class,i.part.unwrap_or(u32::MAX),id,i.alpha,i.additive,i.tint,i.scale,i.origin,i.axes,i.source)
    }
    pub fn finish(mut self,g:&Gpu)->Result<()> {
        self.index.flush()?;
        let mut f=BufWriter::new(File::create_new(self.dir.join("live.bin"))?);
        f.write_all(b"LIVE0001")?;
        f.write_all(&(g.level as u32).to_le_bytes())?;
        if let Some(scene)=&g.scene {
            words(&mut f,&scene.props_inst)?;
            words(&mut f,&scene.slot_words)?;
            let mut slots=scene.tex_slots.iter().map(|(&k,&v)|[k,v as u32]).collect::<Vec<_>>();
            slots.sort_unstable();
            words(&mut f,&slots)?;
        }
        let mut water=BufWriter::new(File::create_new(self.dir.join("water.bin"))?);
        water.write_all(b"WATER001")?;
        for draws in [&g.pool_draws,&g.strip_draws] {
            water.write_all(&(draws.len() as u32).to_le_bytes())?;
            for d in draws {
                words(&mut water,&[d.tex as u32,d.fix as u32,d.add as u32])?;
                words(&mut water,&d.pos)?;words(&mut water,&d.uv)?;words(&mut water,&d.colour)?;
            }
        }
        water.write_all(&(g.water_quads.len() as u32).to_le_bytes())?;
        for q in &g.water_quads {
            words(&mut water,&[q.tex as u32,q.additive as u32])?;
            words(&mut water,&q.pos)?;words(&mut water,&q.uv)?;words(&mut water,&q.colour)?;
        }
        water.flush()?;f.flush()?;
        eprintln!("studio capture: {}",self.dir.display());
        Ok(())
    }
}

/// The pack supplies the identity from before the optional visual replacement.
pub struct Live<'a> {
    pub class_id:u32,
    pub class:&'a std::sync::Arc<rac_formats::mobies::MobyClass>,
    pub textures:&'a crate::viewer::gpu::plan64::Images,
    pub alpha:u8,pub additive:bool,
    /// [P88 HELMET] The body is the detailed one, not the PS2 mesh.
    pub detailed:bool,
    pub raw_tint:Option<u32>,pub slot:usize,pub record:u32,pub part:u32,pub id:u64,pub costume_crc:u32,
    /// Unequal lengths of the axes, left to the old draw.
    pub stretched:bool,
    /// The same, drawn here: the length of each axis (a body without joints).
    pub warp:Option<[f32;3]>,pub tint:Option<u32>,
    pub axes:[[f32;3];3],pub origin:[f32;3],pub scale:f32,pub pose:Option<&'a [[f32;12]]>,
}
impl Gpu {
    /// Offer only immutable geometry. The live draw still owns all descriptors.
    pub fn offer_cast_geometry(&mut self, unit: u32, id: u64,
        class: &std::sync::Arc<rac_formats::mobies::MobyClass>) -> bool {
        #[cfg(feature = "scene-winner")]
        if let Some(stage) = self.metalenv.studio.winner.as_mut() {
            return stage.offer_cast_geometry(unit, id, class);
        }
        let _ = (unit, id, class);
        false
    }
    pub fn winner_animated_frame(&mut self,_key:u32) {
        #[cfg(feature="scene-winner")]
        if let Some(s)=&mut self.metalenv.studio.winner {s.animated_frame(_key);}
    }
    pub fn winner_effect_texture(&mut self,_key:usize,_image:&rac_formats::level::Texture){
        #[cfg(feature="scene-winner")]
        if let Some(s)=&mut self.metalenv.studio.winner {s.texture(&self.queue,_key,_image);}
    }
    pub fn begin_winner_cast(&mut self)->bool {
        #[cfg(feature="scene-winner")]
        return self.metalenv.studio.winner.as_mut().is_some_and(|s|s.clear_cast());
        #[cfg(not(feature="scene-winner"))]
        false
    }
    pub fn winner_pose(&mut self,_actor:Live<'_>) {
        #[cfg(feature="scene-winner")]
        if let Some(s)=&mut self.metalenv.studio.winner {
            let mut scroll=self.class_uv.get(&_actor.class_id).copied();
            if let Some((_,dv))=self.prop_v.filter(|&(slot,_)|slot==_actor.slot){
                scroll.get_or_insert([0.;2])[1]+=dv;
            }
            s.pose(_actor,&self.queue,scroll);
        }
    }
}
pub fn compare_camera(mut cam:super::super::Camera,field:u64)->super::super::Camera{
    // Diagnostic field selection must work without the optional camera sweep.
    if super::tap28::replay_field().is_some() || crate::gsfull::gs::trace32(field)
        || super::super::framecsv::on() {
        super::super::framecsv::FIELD.store(field, std::sync::atomic::Ordering::Relaxed);
    }
    let sweep=crate::devtune::f32("studio_sweep",0.);
    if sweep>=2. && std::env::var("RAC_TEST_WINDOW").is_ok_and(|v|v=="hidden") {
        if sweep>=3. {
            // Hidden camera study only. No change to the simulated boom or firing direction.
            if let Ok(spec)=std::env::var("RAC_E28_LENS") {
                let lens=spec.split(',').filter_map(|x|x.parse::<f32>().ok()).collect::<Vec<_>>();
                if let [scale,down,right,side,up,advance]=lens.as_slice() {
                    let (sn,cs)=cam.yaw.sin_cos();
                    cam.pos[0]+=sn*side+cs*advance;
                    cam.pos[1]+=cs*(-side)+sn*advance;
                    cam.pos[2]+=up;
                    cam.pitch-=down;
                    cam.yaw-=right;
                    cam.tan_half*=scale.clamp(0.13,1.0);
                    if field==104 {eprintln!("tap lens pos {:?} pitch {} yaw {} tan {}",cam.pos,cam.pitch,cam.yaw,cam.tan_half);}
                }
            }
            super::super::framecsv::camera(field,cam.yaw,0.);
            super::super::framecsv::location(field,cam.pos);
            return cam;
        }
        // Keep the live game camera as the centre, looking across both sides of the start.
        // No camera input reaches the player, no motion during the reference or steady window.
        let t=(field.saturating_sub(680).min(600) as f32/600.)*std::f32::consts::TAU;
        let delta=0.40*t.sin()-0.20*(2.*t).sin();
        let side=0.32*(2.*t).sin();
        cam.pos[0]+=cam.yaw.sin()*side;
        cam.pos[1]-=cam.yaw.cos()*side;
        cam.yaw+=delta;
        super::super::framecsv::camera(field,cam.yaw,delta);
        return cam;
    }
    if (301..=380).contains(&field) && crate::devtune::f32("studio_sweep",0.)>0.5 &&
        std::env::var("RAC_TEST_WINDOW").is_ok_and(|v|v=="hidden"){
        let t=(field-300) as f32/80.;
        let offset=0.16*(1.-(t*std::f32::consts::TAU).cos());
        cam.pos[0]+=cam.yaw.sin()*offset;
        cam.pos[1]-=cam.yaw.cos()*offset;
    }
    cam
}
