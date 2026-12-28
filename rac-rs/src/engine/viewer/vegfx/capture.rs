//! One shot of the same planted data and draw ranges that go to the GPU.
use super::*;
use std::io::{Result, Write};
use std::path::PathBuf;

pub(super) struct Capture {
    dir: PathBuf,
    target: u64,
    field: u64,
    planned: bool,
    done: bool,
}

impl Gpu {
    pub fn planting_field(&mut self, field: u64, textures: &impl crate::viewer::gpu::plan64::TextureSet) {
        if let Some(c) = self.veg.capture.as_mut() {
            c.field = field;
            if field == c.target && !c.done {
                for key in [0x200003u32, 0x20000b] {
                    if let Some(t) = textures.get(&key) {
                        let name = format!("{key:08x}_{}x{}.rgba", t.w, t.h);
                        if let Err(e) = std::fs::write(c.dir.join(name), bytemuck::cast_slice(&t.rgba)) {
                            eprintln!("lush texture {key:x}: {e}");
                        }
                    }
                }
            }
        }
    }
}

impl Capture {
    pub(super) fn new() -> Option<Self> {
        let target = crate::devtune::f32("studio_lush", 0.) as u64;
        if target == 0 || std::env::var("RAC_TEST_WINDOW").ok()?.as_str() != "hidden" {return None;}
        let dir = PathBuf::from(std::env::var_os("RAC_PLAYER_DIR")?).join("lush");
        std::fs::create_dir(&dir).ok()?;
        Some(Self {dir,target,field:0,planned:false,done:false})
    }

    pub(super) fn plan(&mut self, v:&[VegVertex], i:&[u32], a:&[VegInst], models:&[ModelCpu], src:Option<&VegSrc>) -> Result<()> {
        if self.done {return Ok(());}
        self.planned = false;
        for (file, bytes) in [("vertices",bytemuck::cast_slice::<_,u8>(v)),
            ("indices",bytemuck::cast_slice(i)),("instances",bytemuck::cast_slice(a))] {
            std::fs::write(self.dir.join(format!("{file}.bin")), bytes)?;
        }
        if let Some(source)=src {
            let keys:std::collections::BTreeSet<_>=models.iter().flat_map(|m|m.subs.iter().filter_map(|s|s.0)).collect();
            for key in keys {
                if let Some(t)=source.textures.get(&key) {
                    let file=format!("plant_{key:08x}_{}x{}.rgba",t.w,t.h);
                    std::fs::write(self.dir.join(file),bytemuck::cast_slice(&t.rgba))?;
                }
            }
        }
        self.planned = true;
        Ok(())
    }

    pub(super) fn frame(&mut self, plan:&Plan, scene:&Scene, draws:&[(u32,u32,u32)],
        vp:&[[f32;4];4], eye:[f32;3], u:&VegU) -> Result<()> {
        if self.done || !self.planned || self.field < self.target {return Ok(());}
        self.done = true;
        if let Some(kit)=&plan.kit {
            std::fs::write(self.dir.join("instances.bin"),bytemuck::cast_slice(&kit.packed))?;
        }
        let mut cam = std::fs::File::create_new(self.dir.join("camera.bin"))?;
        cam.write_all(bytemuck::bytes_of(vp))?;
        cam.write_all(bytemuck::bytes_of(&eye))?;
        std::fs::write(self.dir.join("veg.bin"), bytemuck::bytes_of(u))?;
        let mut f = std::io::BufWriter::new(std::fs::File::create_new(self.dir.join("draws.tsv"))?);
        writeln!(f,"model\tkind\tfirst\tinstances\tindex\tindices\ttexture")?;
        for &(m,first,n) in draws {
            let model = &plan.models[m as usize];
            for &(bind,index,count) in &model.subs {
                let key = bind.and_then(|i| scene.tex_slots.iter().find(|&(_,v)|*v==i).map(|(k,_)|*k));
                let tex = key.map_or_else(||"white".to_owned(),|k|format!("{k:08x}"));
                writeln!(f,"{m}\t{}\t{first}\t{n}\t{index}\t{count}\t{tex}",model.kind)?;
            }
        }
        f.flush()?;
        let info = format!("field {} wind time {} cell draws {} density {}",self.field,u.t[0],draws.len(),plan.on);
        eprintln!("lush capture: {info}");
        std::fs::write(self.dir.join("ready.txt"), info)
    }
}
