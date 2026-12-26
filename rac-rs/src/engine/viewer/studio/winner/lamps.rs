//! Copy the live shield, weapon kit and tracked projectile lights into
//! this camera's tile grid. No stale records on a disabled or empty frame.
use super::{Stage,backend::{DynamicLight,MAX_DYNAMIC_LIGHTS}};
use crate::viewer::{shieldfx,shotlight,wfx::lamp::KitLight};
mod strip_view;
impl Stage {
    pub(in crate::viewer) fn l01_lights(&mut self, lights: &super::super::illumination::Lighting, active:bool) {
        if self.renderer.l01_enabled() {
            self.renderer.l01_set_prefix(&lights.l01_prefix(active));
        }
    }
    pub(in crate::viewer) fn set_wfx_cores(&mut self, cores:&[crate::viewer::wfx::reflection::ReflectionCore]) {
        self.renderer.set_wfx_cores(bytemuck::cast_slice(cores));
    }
    pub(in crate::viewer) fn retail_veil(&mut self,colour:[f32;4],fog:[f32;4],volume:Option<f32>){
        let rgb=[0,1,2].map(|i|(colour[i]*255.).round() as u8);
        self.renderer.set_retail_fog_volume(Some((rgb,fog[0],fog[1],fog[3])),volume);
        static LOG:std::sync::Once=std::sync::Once::new();
        LOG.call_once(||eprintln!("winner veil {rgb:?} {fog:?} volume {volume:?}"));
    }
    /// Draw distance High thins the scene's own air (fardraw.rs `air`).
    pub(in crate::viewer) fn air_share(&mut self, queue:&wgpu::Queue, share:f32) { self.renderer.set_air_share(queue,share); }
    /// The camera can leave the atmosphere without changing the resident
    /// scene. Preserve the authored local lighting outside the distant
    /// camera range, including the first field back after an exterior shot.
    /// In a film the game's fog decides at every distance: the scene's air is made for the distances of play.
    pub(in crate::viewer) fn distant_veil(&mut self, live: Option<([u8; 3], [f32; 4])>, film: bool) {
        if crate::viewer::volfog::frame::fog_log() {
            static LAST: std::sync::Mutex<Option<([u8; 3], [f32; 4], bool)>> = std::sync::Mutex::new(None);
            let now = live.map(|(c, f)| (c, f, film));
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if *last != now { eprintln!("winner: the game's own fog {live:?} film {film}"); *last = now; }
        }
        let view = live.and_then(|(rgb, [near, far, _, minimum])| {
            (film || near >= 150. && far >= 256. && minimum >= 240.).then_some((rgb, near, far, minimum))
        });
        self.film = film;
        if film { self.renderer.set_film_fog(view); } else { self.renderer.set_retail_fog(view); }
    }
    /// The game's own light for bodies outside every room, in films only (host film_light.rs).
    pub(in crate::viewer) fn film_light(&mut self, rows: Option<[[f32; 4]; 5]>) { self.renderer.set_film_light(rows, self.response.0[0]); }
    pub(in crate::viewer) fn feed_lamps(&mut self,active:bool,visible:bool,kit:&[KitLight],fires:&[crate::viewer::flitlist::Light],retail:&crate::viewer::partfx::FxLights,cam:&crate::viewer::Camera,cues:impl Iterator<Item=DynamicLight>) {
        let eye=cam.pos;
        // Empty views need neither a 64-row clear nor a staging allocation.
        // Always replace the renderer list, even after an interrupted record.
        let rows=&mut self.lamp_rows;
        rows.clear();
        let mut flash_end=0;
        if active {
            let gain=crate::devtune::f32("winner_flash_gain",1.);
            // flitlist already stores luminous intensity. Use its source
            // radius for softening rather than treating intensity as radiance.
            // Reserve room for the player's weapon lights even when a
            // particle-heavy view fills the dynamic table.
            let keep=kit.len().min(MAX_DYNAMIC_LIGHTS);
            for f in fires.iter().take(MAX_DYNAMIC_LIGHTS-keep) {
                rows.push(DynamicLight{position:f.pos,radius:f.reach,rgb:f.rgb,
                    half_segment:f.seg,soft_radius:f.rs.max(0.1),intensity:gain});
            }
            let mut add=|position:[f32;3],rgb:[f32;3],radius:f32,half_segment:[f32;3]|{
                if rows.len()==MAX_DYNAMIC_LIGHTS || !radius.is_finite() || radius<=0. {return;}
                let soft_radius=(radius*0.25).max(0.1);
                // Match the source intensity at the centre of a softened
                // point, independent of how far its artist-set reach spans.
                rows.push(DynamicLight{position,radius,rgb,half_segment,soft_radius,
                    intensity:gain*soft_radius*soft_radius});
            };
            // partfx::lights stores (radiance RGB, 0). The fourth component
            // is reserved for weapon lights. Applying it here extinguishes
            // every particle. Only a genuinely warm, nonzero row qualifies.
            for k in kit.iter().copied().chain(shieldfx::kit_lights()) {add(k.pos,k.rgb,k.reach,k.seg);}
            let mut warm=0usize;
            let all_colours=crate::devtune::f32("r10_colours",0.)>0.5;
            for (ix,&[p,[r,g,b,_]]) in retail.l.iter().take(retail.n).enumerate(){
                if retail.shot & (1<<ix)!=0 || !(if all_colours {r.max(g).max(b)>0.} else {r>0. && r>=g && g>=b && r>b}) {continue;}
                let pos=[p[0],p[1],p[2]];
                if fires.iter().any(|f|(0..3).map(|k|(f.pos[k]-pos[k]).powi(2)).sum::<f32>()<0.25){continue;}
                add(pos,[r,g,b],p[3],retail.seg[ix]);
                warm+=1;
            }
            shotlight::visit_ranked(|p,c,r|add(p,c,r,[0.;3]));
            // The old receiver also sees Studio layer cues. Merge a duplicate
            // particle by position, keeping the stronger source, never summing it.
            let mut merged=0;
            let separate=crate::devtune::f32("r10_cue_shape",0.)>0.5;
            for cue in cues {
                if let Some(other)=rows.iter_mut().find(|r|
                    (!separate || {
                        let same_axis=[-1.,1.].into_iter().any(|sign|
                            (0..3).map(|i|(cue.half_segment[i]-sign*r.half_segment[i]).powi(2)).sum::<f32>()<0.0025);
                        let dot=|a:[f32;3],b:[f32;3]|a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
                        let aligned=dot(cue.rgb,r.rgb)>0.98*(dot(cue.rgb,cue.rgb)*dot(r.rgb,r.rgb)).sqrt();
                        same_axis && aligned && cue.half_segment.iter().all(|v|v.is_finite())
                    }) &&
                    (0..3).map(|i|(cue.position[i]-r.position[i]).powi(2)).sum::<f32>()<0.0625) {
                    if cue.intensity>other.intensity { *other=cue; }
                } else if rows.len()<MAX_DYNAMIC_LIGHTS {
                    rows.push(cue);
                    merged+=1;
                }
            }
            let start=rows.len();
            flash_end=start;
            self.strips.append(cam,rows,self.area_strips);
            if crate::devtune::f32("winner_lamp_log",0.)>0.5 && self.lamp_log!=Some(rows.len()){
                eprintln!("quad_lights fires {} retail {} warm {warm} studio {merged} before_strips {} strips {}",fires.len(),retail.n,start,rows.len()-start);
            }
        } else if visible && self.direct_strips {
            // The Low budget omits bounce and flash lights. Directly lit
            // reflector faces still need their authored tube sources.
            self.strips.append(cam,rows,true);
        }
        // Preserve the flash prefix. Only authored tube lights get the area tag.
        let accepted=if self.area_strips {
            let (flashes,strips)=rows.split_at(flash_end);
            let accepted=self.renderer.set_dynamic_lights(flashes);
            let added=self.renderer.append_strip_lights(strips);
            if crate::devtune::f32("winner_lamp_log",0.)>0. && self.lamp_log!=Some(accepted+added) {
                eprintln!("winner area: flashes {accepted} strips {added}/{}",strips.len());
            }
            accepted+added
        }else{
            let (moving,fill)=rows.split_at(flash_end);
            let accepted=self.renderer.set_dynamic_lights(moving);
            accepted+self.renderer.append_fill_lights(fill)
        };
        if crate::devtune::f32("winner_lamp_log",0.)>1.5 {
            eprintln!("winner lamp list: requested={} accepted={} eye={eye:?}",rows.len(),accepted);
            for (i,l) in rows.iter().enumerate(){
                eprintln!("winner lamp row: {i} p={:?} rgb={:?} radius={} half={:?} soft={} intensity={}",
                    l.position,l.rgb,l.radius,l.half_segment,l.soft_radius,l.intensity);
            }
        }
        if crate::devtune::f32("winner_lamp_log",0.)>0. && self.lamp_log!=Some(accepted) {
            eprintln!("winner lamps: accepted {accepted}, submitted {}, kit {}, fires {}, gain {}",rows.len(),kit.len(),fires.len(),crate::devtune::f32("winner_flash_gain",1.));
            self.lamp_log=Some(accepted);
        }
    }
}

// The static shader stores at most 31 sources per subcell. In a crowded
// light grid provide a short-range emitter for the housing itself. Do not
// inject a second room-wide copy of the tube's diffuse illumination.
#[derive(Default)]
pub(super) struct Strips(Vec<DynamicLight>);
/// Lights of the table the disc does not know give no light (lamp_truth.rs).
pub(super) fn known(level:usize,bytes:&mut [u8]) {
    use crate::viewer::lamp_truth;
    for (row,share) in lamp_truth::unknown(level,&listed(bytes)) {
        let at=(row+1)*16+12;
        let power=f32::from_le_bytes(bytes[at..at+4].try_into().unwrap())*share;
        bytes[at..at+4].copy_from_slice(&power.to_le_bytes());
    }
}
/// Lamps of rooms the disc lights in another colour (room_hue.rs).
pub(in crate::viewer::studio) fn hue(level:usize,bytes:&mut [u8]) {
    if !crate::viewer::room_hue::any(level) {return;}
    for l in listed(bytes) {
        let c=crate::viewer::room_hue::lamp(level,l.at,l.rgb);
        for k in 0..3 {let at=(l.row+1)*16+4*k;bytes[at..at+4].copy_from_slice(&c[k].to_le_bytes());}
    }
}
/// Every light the cells of the table name.
fn listed(bytes:&[u8])->Vec<crate::viewer::lamp_truth::Light> {
    let Ok(rows)=bytemuck::try_cast_slice::<u8,[f32;4]>(bytes) else{return Vec::new()};
    let Some(&[x,y,z,base])=rows.get(1025) else{return Vec::new()};
    let (n,base)=((x*y*z) as usize,base as usize);
    if n>4_000_000 || base>rows.len() || n>rows.len()-base{return Vec::new();}
    let mut ids=std::collections::BTreeSet::new();
    for cell in &rows[base..base+n] {
        let key=cell[0] as usize;
        if key>=rows.len(){continue;}
        for j in 0..(cell[1].max(0.) as usize).min(48) {
            if let Some(v)=rows.get(key+j/4){ids.insert(v[j%4] as usize);}
        }
    }
    ids.into_iter().filter(|&i|i<base && base-i>=4 && rows[i+1][3]>0.).map(|row|{
        let ([x,y,z,_],[r,g,b,power],[u,v,w,width])=(rows[row],rows[row+1],rows[row+2]);
        crate::viewer::lamp_truth::Light{row,at:[x,y,z],rgb:[r,g,b],power,half:[u,v,w],width}}).collect()
}
impl Strips {
    pub(super) fn read(bytes:&[u8])->Self {
        let Ok(rows)=bytemuck::try_cast_slice::<u8,[f32;4]>(bytes) else{return Self::default()};
        let Some(&[x,y,z,base])=rows.get(1025) else{return Self::default()};
        let n=(x*y*z) as usize;
        let base=base as usize;
        if n>4_000_000 || base>rows.len() || n>rows.len()-base{return Self::default();}
        let mut sources=std::collections::BTreeSet::new();
        for cell in &rows[base..base+n] {
            if cell[1]<=31. {continue;}
            let key=cell[0] as usize;
            if key>=rows.len(){continue;}
            for j in 0..(cell[1] as usize).min(48) {
                if let Some(ids)=rows.get(key+j/4){sources.insert(ids[j%4] as usize);}
            }
        }
        let mut lights=Vec::new();
        for id in sources {
            if id>=base || base-id<4 {continue;}
            let [x,y,z,reach]=rows[id];
            let [r,g,b,power]=rows[id+1];
            let [u,v,w,width]=rows[id+2];
            if width<=0. || power<=0. || u*u+v*v+w*w<width*width {continue;}
            let soft=(2.*width*width+0.32*(u*u+v*v+w*w)+0.35).sqrt();
            lights.push(DynamicLight{position:[x,y,z],half_segment:[u,v,w],soft_radius:soft,
                radius:reach.min(soft*3.),rgb:[r,g,b],intensity:power});
        }
        Self(lights)
    }
    fn append(&self,cam:&crate::viewer::Camera,out:&mut Vec<DynamicLight>,area:bool){
        let gain=if area {1.}else{crate::devtune::f32("winner_strip_gain",1.)};
        if self.0.is_empty() || gain<=0. {return;}
        let chosen=strip_view::choose(cam,&self.0,MAX_DYNAMIC_LIGHTS-out.len());
        if crate::devtune::f32("winner_lamp_log",0.)>0.5 {
            eprintln!("winner tubes: {} of {}, dimmed {}",chosen.len(),self.0.len(),chosen.iter().filter(|l|l.0<1.).count());
        }
        out.extend(chosen.into_iter().map(|(share,l)|DynamicLight{intensity:l.intensity*gain*share,..l}));
    }
}
