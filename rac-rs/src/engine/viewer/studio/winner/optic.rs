//! One current-view light list per grid point. A backing draw may contain
//! many separate windows. Preserve all overlaps, including clipped polygons.
use crate::viewer::{Scene, Draw, gpuskin::PropsGpu};
use wgpu::*;
use wgpu::util::DeviceExt;
mod metal;
mod segments;
const COPIES:usize=12;
struct Binding {write:BindGroup,read:BindGroup}
struct Targets {
    size:Extent3d,depth:TextureView,colour:TextureView,records:Buffer,
    groups:Vec<Binding>,
}
struct Pipes {
    front:Option<RenderPipeline>,
    source:[RenderPipeline;2],resolve:[[RenderPipeline;3];2],
    writer:BindGroupLayout,reader:BindGroupLayout,
}
pub(in crate::viewer) struct Cache {
    sheets:metal::Sheets,
    building:Option<(usize,std::thread::JoinHandle<Option<Pipes>>)>,
    family:usize,keys:Vec<u32>, slots:Vec<(usize,usize)>, pipes:Option<Pipes>, targets:Option<Targets>, peak:usize,
}
fn view(d:&Device,size:Extent3d,format:TextureFormat)->TextureView {
    d.create_texture(&TextureDescriptor{label:Some("ordered panel"),size,format,
        usage:TextureUsages::RENDER_ATTACHMENT,dimension:TextureDimension::D2,
        mip_level_count:1,sample_count:1,view_formats:&[]}).create_view(&Default::default())
}
fn layout(d:&Device,read_only:bool)->BindGroupLayout {
    let entry=|binding,ty|BindGroupLayoutEntry{binding,count:None,visibility:ShaderStages::FRAGMENT,
        ty:BindingType::Buffer{ty,has_dynamic_offset:false,min_binding_size:None}};
    crate::viewer::registry::group(&d, &BindGroupLayoutDescriptor{label:Some("panel layers"),entries:&[
        entry(read_only as u32,BufferBindingType::Storage{read_only}),entry(2,BufferBindingType::Uniform)]})
}
impl Pipes {
    fn new(d:&Device,maker:&crate::viewer::gpu::moby_fire::PropsMaker,base:&RenderPipeline,family:usize)->Option<Self>{
        let writer=layout(d,false);
        let reader=layout(d,true);
        let make=|extra:&BindGroupLayout|{
            let mut m=maker.clone();
            m.layout=crate::viewer::registry::layout(&d, &PipelineLayoutDescriptor{label:Some("ordered lighting"),
                bind_group_layouts:&[Some(&crate::viewer::registry::input(&base,0)),Some(&crate::viewer::registry::input(&base,1)),
                Some(&crate::viewer::registry::input(&base,2)),Some(extra)],immediate_size:0});
            m
        };
        let mut a=make(&writer);
        a.format=TextureFormat::R8Unorm;
        let b=make(&reader);
        // Specialize the unculled, posed front round only. A clipped or
        // face-culled surface still has its ordinary first round.
        let front=(crate::devtune::f32("winner_panel_edges",0.)>0.5).then(||
            b.panel(d,family,"fs_optic_a",Some(BlendState::ALPHA_BLENDING),CompareFunction::LessEqual,None));
        let (source,resolve)=std::thread::scope(|scope| {
            let source=["fs_optic_source","fs_optic_source_flat"].map(|fs|{
                let a=&a;
                std::thread::Builder::new().spawn_scoped(scope,move || a.panel(d,family,fs,None,CompareFunction::Always,None))
            });
            let resolve=["fs_optic_b","fs_optic_b_flat"].map(|fs|
                [None,Some(Face::Back),Some(Face::Front)].map(|face|{
                    let b=&b;
                    std::thread::Builder::new().spawn_scoped(scope,move || b.panel(d,family,fs,Some(BlendState::ALPHA_BLENDING),CompareFunction::LessEqual,face))
                }));
            let join=|handle:std::io::Result<std::thread::ScopedJoinHandle<'_,RenderPipeline>>|
                handle.ok().and_then(|h|h.join().ok());
            (source.map(join),resolve.map(|r|r.map(join)))
        });
        let [Some(a),Some(b)]=source else{return None;};
        let [[Some(c),Some(e),Some(f)],[Some(g),Some(h),Some(i)]]=resolve else{return None;};
        Some(Self {front,source:[a,b],resolve:[[c,e,f],[g,h,i]],writer,reader})
    }
}
impl Targets {
    fn new(d:&Device,size:Extent3d,depth_format:TextureFormat,p:&Pipes,n:usize)->Option<Self>{
        // Pad the counter plane to a vec4 boundary for the resolve shader.
        let cells=u64::from(size.width)*u64::from(size.height);
        let bytes=cells.div_ceil(4)*16+cells*16*COPIES as u64;
        if bytes>d.limits().max_storage_buffer_binding_size as u64 || bytes>d.limits().max_buffer_size{return None;}
        let records=d.create_buffer(&BufferDescriptor{label:Some("panel layers"),size:bytes,
            usage:BufferUsages::STORAGE|BufferUsages::COPY_DST,mapped_at_creation:false});
        let groups=(0..n).map(|key|{
            let info=d.create_buffer_init(&util::BufferInitDescriptor{label:Some("panel id"),
                contents:bytemuck::cast_slice(&[size.width,size.height,key as u32,u32::from(p.front.is_some())]),usage:BufferUsages::UNIFORM});
            let make=|layout:&BindGroupLayout,binding|d.create_bind_group(&BindGroupDescriptor{
                label:Some("panel data"),layout,entries:&[BindGroupEntry{binding,resource:records.as_entire_binding()},
                    BindGroupEntry{binding:2,resource:info.as_entire_binding()}]});
            Binding{write:make(&p.writer,0),read:make(&p.reader,1)}
        }).collect();
        Some(Self {size,groups,records,depth:view(d,size,depth_format),colour:view(d,size,TextureFormat::R8Unorm)})
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        if let Some((_,h))=self.building.take() { let _=h.join(); }
    }
}
impl Cache {
    pub(super) fn load(level:usize)->Option<Self>{
        if crate::devtune::f32("winner_glass",1.)<=0.5{return None;}
        let root=std::env::var_os("RAC_STUDIO_RESPONSE")?;
        let path=std::path::Path::new(&root).join(format!("{level:02}.glass"));
        let keys=std::fs::read_to_string(path).ok()?.split_whitespace()
            .map(|w|u32::from_str_radix(w,16)).collect::<Result<Vec<_>,_>>().ok()?;
        if keys.is_empty() || keys.len()>64{return None;}
        Some(Self {sheets:Default::default(),building:None,family:usize::MAX,keys,slots:Vec::new(),pipes:None,targets:None,peak:0})
    }
    pub(in crate::viewer) fn begin(&mut self,d:&Device,pg:&PropsGpu,family:usize) {
        if self.keys.is_empty() || self.building.is_some() || self.pipes.is_some() { return; }
        let (device,maker,base)=(d.clone(),pg.maker.clone(),pg.moby_pipelines[0].clone());
        self.building=std::thread::Builder::new().name("r8-glass".into()).spawn(move || {
            let start=std::time::Instant::now();
            let pipes=Pipes::new(&device,&maker,&base,family);
            eprintln!("r8 glass family {family} build {:.1} ms",start.elapsed().as_secs_f64()*1000.);
            pipes
        }).ok().map(|worker|(family,worker));
    }
    pub(in crate::viewer) fn warm(&mut self,d:&Device,pg:&PropsGpu,family:usize) {
        if self.family!=family {self.family=family;self.pipes=None;self.targets=None;}
        if self.pipes.is_none() {
            let begin=std::time::Instant::now();
            if self.keys.is_empty(){return;}
            self.pipes=match self.building.take() {
                Some((key,h)) if key==family => h.join().ok().flatten(),
                other => {
                    if let Some((_,h))=other { let _=h.join(); }
                    Pipes::new(d,&pg.maker,&pg.moby_pipelines[0],family)
                }
            };
            if self.pipes.is_none(){
                eprintln!("winner: glass worker failed, retaining ordinary panel draws");
                self.keys.clear();
                self.slots.clear();
                return;
            }
            let high=self.pipes.as_ref().is_some_and(|p|p.front.is_some());
            eprintln!("winner glass: family {family}, high-alpha panels {high}, {:.1} ms",begin.elapsed().as_secs_f64()*1000.);
        }
    }
    pub(in crate::viewer) fn pane_slot(&self,texture:usize)->bool {
        self.slots.iter().any(|&(slot,_)|slot==texture)
    }
    pub(in crate::viewer) fn prepare(&mut self,d:&Device,enc:&mut CommandEncoder,u:&BindGroup,pg:&PropsGpu,
        s:&Scene,full:Extent3d,family:usize,enabled:bool,metal:&crate::viewer::MetalDraw){
        self.sheets.clear();
        self.slots.clear();
        let Some(sj)=s.props_sj.as_ref() else{return};
        if !enabled || !s.props_shown {return;}
        self.slots.extend(s.tex_slots.iter().filter_map(|(&k,&slot)|
            self.keys.iter().position(|v|*v==k&crate::mobies::KEY_MASK).map(|i|(slot,i))));
        if self.slots.is_empty(){return;}
        let live=s.props_level_draws(true,false,|_|false).0;
        let tail=s.props_tail_draws(true);
        // A loaded pane can be outside this view. Avoid allocation, clears
        // and pipeline changes in that case, and never resolve stale records.
        if !live.iter().chain(tail.iter().flatten())
            .chain(s.clip_batch.draws.iter())
            .any(|a|self.slots.iter().any(|r|r.0==a.texture)) {
            self.slots.clear();
            return;
        }
        let size=Extent3d{width:full.width.div_ceil(4),height:full.height.div_ceil(4),depth_or_array_layers:1};
        self.warm(d,pg,family);
        let Some(pipes)=self.pipes.as_ref() else {self.slots.clear();return;};
        if self.targets.as_ref().is_none_or(|t|t.size!=size){
            self.targets=Targets::new(d,size,pg.maker.depth_format,pipes,self.keys.len()+metal::Sheets::reserve());
        }
        let Some(t)=&self.targets else{self.slots.clear();return};
        enc.clear_buffer(&t.records,0,Some(u64::from(size.width)*u64::from(size.height)*4));
        let mut pass=enc.begin_render_pass(&RenderPassDescriptor{
            label:Some("ordered panel lighting"),timestamp_writes:crate::viewer::passtime::rw("ordered lighting"),
            occlusion_query_set:None,multiview_mask:None,
            color_attachments:&[Some(RenderPassColorAttachment{view:&t.colour,depth_slice:None,
                resolve_target:None,ops:Operations{load:LoadOp::Clear(Color::TRANSPARENT),store:StoreOp::Discard}})],
            depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{view:&t.depth,stencil_ops:None,
                depth_ops:Some(Operations{load:LoadOp::Clear(1.),store:StoreOp::Discard})})});
        // [P85 SIZE] A cell is 4 x 4 pixels of the picture, also where the picture does not end on a whole cell.
        pass.set_viewport(0.,0.,full.width as f32/4.,full.height as f32/4.,0.,1.);
        let mut counts=[0usize;2];
        for (k,batch) in [&s.props,&s.clip_batch].into_iter().enumerate(){
            pass.set_pipeline(&pipes.source[k]);
            pass.set_bind_group(0,u,&[]);
            pass.set_bind_group(2,&pg.bind,&[]);
            pass.set_vertex_buffer(0,batch.vbuf.slice(..));
            if k==0 {pass.set_vertex_buffer(1,sj.slice(..));}
            pass.set_index_buffer(batch.ibuf.slice(..),IndexFormat::Uint32);
            let mut emit=|a:&Draw|{
                let Some(&(_,ix))=self.slots.iter().find(|r|r.0==a.texture) else{return};
                let word=s.slot_words.get(a.texture).copied().unwrap_or(0);
                let flags=crate::viewer::metalfx::SURFACE_FLAGS;
                let gs=crate::viewer::gpu::scene_ctx::GS_LEVELS;
                let inst=a.inst|(word&flags)|if word&gs!=0{word&!(flags|gs)}else{0};
                pass.set_bind_group(1,&s.bind_groups[a.texture],&[]);
                pass.set_bind_group(3,&t.groups[ix].write,&[]);
                pass.draw_indexed(a.start..a.start+a.count,0,inst..inst+1);
                counts[k]+=1;
            };
            if k==0 {for list in [&live,&tail[0],&tail[1],&tail[2]]{list.iter().for_each(&mut emit);}}
            else {batch.draws.iter().for_each(emit);}
        }
        self.sheets.write(&mut pass,metal,self.keys.len(),t,pipes,s,&self.slots);
        if counts.iter().sum::<usize>()>self.peak{
            self.peak=counts.iter().sum();
            eprintln!("winner: layered glass {} posed, {} clipped draws, {} slots",counts[0],counts[1],self.slots.len());
        }
    }
    pub(in crate::viewer) fn draw<'a>(&'a self,p:&mut impl crate::viewer::gpu::pane_water::Sink<'a>,s:&'a Scene,a:&Draw,inst:impl FnOnce()->u32,flat_bind:Option<&'a BindGroup>,round:usize)->bool{
        let Some(&(_,ix))=self.slots.iter().find(|r|r.0==a.texture) else{return false};
        let Some(pipes)=&self.pipes else{return false};
        let chosen=match (round,flat_bind.is_some(),a.cull) {
            (0,false,0)=>pipes.front.as_ref(),
            (1,flat,cull)=>pipes.resolve[flat as usize].get(cull as usize),
            _=>None,
        };
        let Some(pipe)=chosen else{return false};
        let inst=inst();
        p.pipe(pipe);
        if let Some(bind)=flat_bind {p.bind(2,bind);}
        p.bind(1,&s.bind_groups[a.texture]);
        p.bind(3,&self.targets.as_ref().unwrap().groups[ix].read);
        p.run(a.start..a.start+a.count,inst);
        true
    }
}

pub(super) fn boot(d:&Device,maker:&crate::viewer::gpu::moby_fire::PropsMaker,base:&crate::viewer::metalpipe::Pipes<[wgpu::RenderPipeline;2]>) {
    let Some(profile) = super::super::profile() else { return };
    let mut families = [false;4];
    // Load only the material keys here. Glass buffers need the live depth view.
    if let Some(list) = super::startup::listed_optic() { // [P85 FIRST START]
        for f in list { families[f&3] = true; }
    } else {
        for p in profile.presets.values().filter(|p|super::selected(p.level)) {
            if Cache::load(p.level).is_some() { families[(p.family as usize)&3] = true; }
        }
        if std::env::var_os("RAC_SHADER_ROOMS").is_some() {
            for f in (0..4).filter(|&f|families[f]) { eprintln!("shader room: optic {f}"); }
        }
    }
    for (family,needed) in families.into_iter().enumerate() {
        if needed {
            let _=Pipes::new(d,maker,&base[0],family);
        }
    }
}
