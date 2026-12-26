//! Live single-surface cells, in the engine's triangle and submission order.
//! Transfer single-plane water and explicitly identified offshore pairs.
//! Other liquids, gain passes and unclassified particles stay with the host.
use crate::prims::WorldQuad;
#[path="ocean_grid.rs"]
mod ocean_grid;
#[derive(Default)]
pub(super) struct Stream {
    pub(super) offshore:bool,
    /// The game draws no open sea now (`offshore_layers` names one and none of it came): the pack's own (offshore.rs) stays out, too.
    pub(super) no_sea:bool,
    owned:Vec<bool>,
    vertices:Vec<[f32;12]>,
    capacity:u32,
    effects:Vec<[f32;12]>,
    transferred:Vec<bool>,
}
impl super::Stage {
    pub(in crate::viewer) fn refresh_page(&mut self,q:&crate::viewer::GatedQueue,key:u32,image:&rac_formats::level::Texture){
        if let Some(a)=&mut self.actors {a.repainted(key,image);}
        if let Some(c)=self.actors.as_ref().and_then(|a|a.crowd.as_ref()){c.refresh(q,&self.renderer,key,image);}
    }
    pub(in crate::viewer) fn texture(&mut self,q:&crate::viewer::GatedQueue,key:usize,image:&rac_formats::level::Texture){
        if let Some(c)=self.actors.as_mut().and_then(|a|a.crowd.as_mut()){c.texture(q,&self.renderer,key,image);}
    }
    pub(in crate::viewer) fn faded(&self,slot:usize)->bool{
        self.active && self.renderer.fade_submitted() &&
            self.actors.as_ref().and_then(|a|a.crowd.as_ref()).is_some_and(|c|c.faded(slot))
    }
    pub(in crate::viewer) fn blended(&self,slot:usize)->bool{
        self.active && self.actors.as_ref().and_then(|a|a.crowd.as_ref()).is_some_and(|c|c.blended(slot))
    }
    pub(in crate::viewer) fn water_cells(&mut self,d:&wgpu::Device,q:&wgpu::Queue,
        level:usize,scene:&crate::viewer::Scene,enabled:bool,quads:&[WorldQuad],opaque_cover:bool,offshore:bool,waves:bool,visible:impl Fn(&WorldQuad)->bool){
        let enabled=enabled && !self.native_quads;
        let classify=crate::looks::get().quad_surface;
        let layered=enabled && quads.iter().any(|a| {
            crate::prims::gain_kind(a.tex)!=0 ||
            classify.and_then(|f| f(level,a)).is_some_and(|kind|kind!=crate::looks::Liquid::Water)
        });
        let swell=(crate::looks::get().open_swell)(level);
        let offshore=offshore && !self.native_quads;
        let s=&mut self.ordered;
        s.offshore=false;
        // In the caves of R&C3 map 9 the game leaves the sea out: ours stood as a pale strip along the rock, over the edge of the green pool.
        // RAC_TUNE cave_sea=0: only where the game has it.
        s.no_sea=crate::devtune::f32("cave_sea",0.)<0.5 && (crate::looks::get().offshore_layers)(level)
            .is_some_and(|[base,_]|!quads.iter().any(|q|crate::prims::plain_tex(q.tex)==base));
        s.owned.clear();
        s.vertices.clear();
        // A proven opaque, horizontal cover is an independent plane.
        // Lower-level gain pairs must not eject it from the ordered pool.
        // Leave the other layers in PAL order, with cover rejection intact.
        // A local pool on a paired-sea map must never become the ocean
        // grid. Only a complete, validated offshore pair owns that plane.
        let paired=(crate::looks::get().offshore_layers)(level).is_some();
        if enabled && !paired && (!layered || opaque_cover) && crate::devtune::f32("winner_pool",0.)>0.5
            && let Some(classify)=crate::looks::get().quad_surface {
            let mut plane:Option<f32>=None;
            s.owned.resize(quads.len(),false);
            for (i,a) in quads.iter().enumerate(){
                if !visible(a) || !matches!(classify(level,a),Some(crate::looks::Liquid::Water)){continue;}
                let z=*plane.get_or_insert(a.pos[0][2]);
                if a.additive || crate::prims::gain_kind(a.tex)!=0 || a.pos.iter().any(|p|
                    !p.iter().all(|v|v.is_finite()) || (p[2]-z).abs()>0.002) || s.vertices.len()+6>196608 {
                    s.owned.clear();
                    s.vertices.clear();
                    break;
                }
                if swell>0. && !s.vertices.is_empty() {
                    // Validate every cell, upload only one plane descriptor.
                    s.owned[i]=true;
                    continue;
                }
                for k in [0,1,2,0,2,3] {
                    let [x,y,z]=a.pos[k];
                    let [u,v]=a.uv[k];
                    let [r,g,b,alpha]=a.colour[k];
                    s.vertices.push([x,y,z,0.,u,v,-1.,0.,r,g,b,alpha]);
                }
                s.owned[i]=true;
            }
        }
        if offshore && swell>0. && let Some(keys)=(crate::looks::get().offshore_layers)(level) {
            s.offshore=ocean_grid::claim(s,quads,keys,&visible);
        }
        if swell>0. && !s.vertices.is_empty() {
            s.vertices.truncate(6);
            s.vertices[0][3]=if waves {swell}else{0.};
        }
        s.effects.clear();
        s.transferred.clear();
        if let Some(c)=self.actors.as_mut().and_then(|a|a.crowd.as_mut()){
            c.effects(scene,&mut s.effects);
            if enabled && !layered && let Some(surface)=classify {
                s.transferred.resize(quads.len(),false);
                for (i,a) in quads.iter().enumerate(){
                    // Native depth and fog are needed for emissive sprites.
                    if a.additive || !visible(a) || surface(level,a).is_some() ||
                        s.effects.len()+6>196608 {continue;}
                    let Some(layer)=c.fx_layer(crate::prims::plain_tex(a.tex)) else{continue};
                    for k in [0,1,2,0,2,3] {
                        let [x,y,z]=a.pos[k];
                        let [u,v]=a.uv[k];
                        let [r,g,b,alpha]=a.colour[k];
                        s.effects.push([x,y,z,a.additive as u8 as f32,u,v,layer as f32,0.,r,g,b,alpha]);
                    }
                    s.transferred[i]=true;
                }
            }
        }
        let total=s.vertices.len()+s.effects.len();
        if total>s.capacity as usize {
            s.capacity=(total as u32).next_power_of_two();
            self.renderer.ordered=Some(scene_winner::Ordered::new(d,s.capacity));
            eprintln!("winner: ordered water cells {}, effect triangles {}",s.vertices.len()/6,s.effects.len()/3);
        }
        if let Some(stream)=&mut self.renderer.ordered {stream.upload(q,&s.vertices,&s.effects);}
    }
    /// The boxes of the plain water this renderer draws itself: (min x, y, z, max x, y, z), one flat plane; the open sea has no end.
    pub(in crate::viewer) fn water_box(&self)->Option<[f32;6]>{
        let s=&self.ordered;
        let z=s.vertices.first()?[2];
        if s.vertices[0][3]>0. || s.offshore {return Some([-1.0e6,-1.0e6,z,1.0e6,1.0e6,z]);}
        let mut b=[f32::MAX,f32::MAX,z,f32::MIN,f32::MIN,z];
        for v in &s.vertices {b[0]=b[0].min(v[0]);b[1]=b[1].min(v[1]);b[3]=b[3].max(v[0]);b[4]=b[4].max(v[1]);}
        Some(b)
    }
    pub(in crate::viewer) fn water_touch(&self,q:&wgpu::Queue,rows:&crate::viewer::waterfx::touch::Rows){
        if let Some(stream)=&self.renderer.ordered {stream.touch(q,bytemuck::bytes_of(rows));}
    }
    pub(in crate::viewer) fn owns_water(&self,index:usize,enabled:bool)->bool{
        self.active && (((enabled || self.ordered.offshore) && self.ordered.owned.get(index).copied().unwrap_or(false))
            || (enabled && self.ordered.transferred.get(index).copied().unwrap_or(false)))
    }
}
