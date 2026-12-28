//! Same-frame reuse only. The fade raster uses strict Greater and writes
//! depth on every accepted fragment. Identical D32 depth therefore proves
//! that the corresponding G-buffer sample was untouched. Re-evaluating
//! sunlight first handles even long projected steps and contact shadows.
//! An unchanged typed actor then needs only its same neighbouring surface
//! and 3x3 sun inputs. Other materials follow the original shader.
use super::*;

pub(super) fn enabled() -> bool {
    programs::geology::tuned("fade_reuse",0.) > 0.5
        && programs::geology::tuned("fade_sun",0.) > 0.5
        && programs::geology::tuned("actor_pass",0.) < 0.5
        && programs::geology::tuned("shade_wave",0.) < 0.5
        && ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE","RAC_SPLIT_CONTACT"]
            .iter().all(|k|std::env::var_os(k).is_none())
}

pub(super) fn adapt(text:&mut String) {
    if !enabled() { return; }
    let prepare=if text.contains("fn l01_prepare(") {"l01_prepare(id);"} else {""};
    let entries=r#"
@group(0) @binding(39) var fadePriorDepth:texture_depth_2d;
@group(0) @binding(40) var fadePriorSun:texture_2d<f32>;

fn fadeChanged(id:vec3u)->bool {
 let p=vec2i(id.xy);
 let high=vec2i(textureDimensions(depth))-1;
 if(any(p>high)){return false;}
 let s=textureLoad(gb,p,0).w&4095u;
 if(!tagged(s,128u)){return false;}
 if(!tagged(s,4096u) || pages[s].info.w== -126.4375){return true;}
 if(textureLoad(depth,p,0)!=textureLoad(fadePriorDepth,p,0)){return true;}
 if(any(textureLoad(sun,p,0)!=textureLoad(fadePriorSun,p,0))){return true;}
 for(var i=0;i<9;i++){
  if(i==4){continue;}
  let q=clamp(p+vec2i(i%3-1,i/3-1),vec2i(0),high);
  if(textureLoad(depth,q,0)!=textureLoad(fadePriorDepth,q,0)){return true;}
  if(any(textureLoad(sun,q,0)!=textureLoad(fadePriorSun,q,0))){return true;}
 }
 return false;
}
@compute @workgroup_size(8,8) fn fadeRelight(@builtin(global_invocation_id) id:vec3u){
 PREPARE_RIG
 if(fadeChanged(id)){shade(id,true,false);}
}
@compute @workgroup_size(8,8) fn fadeRelightMetal(@builtin(global_invocation_id) id:vec3u){
 PREPARE_RIG
 if(fadeChanged(id)){shade(id,true,true);}
}
"#;
    text.push_str(&entries.replace("PREPARE_RIG",prepare));
}

#[derive(Clone)]
pub(super) struct Prior {
    depth: TextureView,
    sun: TextureView,
    from_sun: TextureView,
}

impl Prior {
    pub(super) fn new(d:&Device, b:&[(u32,Res<'_>)])->Option<Self>{
        if !enabled() { return None; }
        let src=b.iter().find_map(|(i,r)| match r {
            BindingResource::TextureView(v) if *i==6 => Some(*v),
            _=>None,
        })?;
        let bits=TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING;
        let make=|fmt|texture(d,src.texture().size(),fmt,bits).create_view(&Default::default());
        let depth=make(TextureFormat::Depth32Float);
        let sun=make(TextureFormat::Rgba8Unorm);
        Some(Self { depth,sun,from_sun:src.clone() })
    }

    pub(super) fn job<'a>(&'a self,d:&Device,m:&ShaderModule,metal:bool,mut b:Vec<(u32,Res<'a>)>)->ComputeJob {
        b.push((39,BindingResource::TextureView(&self.depth)));
        b.push((40,BindingResource::TextureView(&self.sun)));
        cp(d,m,if metal {"fadeRelightMetal"}else{"fadeRelight"},b)
    }

    pub(super) fn save(&self,e:&mut CommandEncoder,depth:&TextureView) {
        for (src,dst) in [(depth,&self.depth),(&self.from_sun,&self.sun)] {
            e.copy_texture_to_texture(src.texture().as_image_copy(),dst.texture().as_image_copy(),src.texture().size());
        }
    }
}
