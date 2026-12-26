//! Opt-in field capture for the PAL host / renderer comparison. GPU copies
//! are in the same submission as the screenshot. No diagnostic bind on play.
use std::{cell::RefCell,path::PathBuf,sync::OnceLock};
use wgpu::{Buffer,Device,CommandEncoder,BufferUsages as U};
pub(in crate::viewer) fn enabled()->bool{
    static ON:OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RAC_E28_TAP").is_some() && std::env::var_os("RAC_TEST_WINDOW").is_some())
}
pub(in crate::viewer) fn field()->bool {
    enabled() && crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed)==400
}
pub(super) fn layout()->wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry{binding:55,visibility:wgpu::ShaderStages::FRAGMENT,count:None,
        ty:wgpu::BindingType::Buffer{ty:wgpu::BufferBindingType::Storage{read_only:false},has_dynamic_offset:false,min_binding_size:None}}
}
pub(super) fn new_buffer(d:&Device)->Option<Buffer>{
    enabled().then(||d.create_buffer(&wgpu::BufferDescriptor{label:Some("E28 host terms"),size:96<<20,usage:U::STORAGE|U::COPY_SRC|U::COPY_DST,mapped_at_creation:false}))
}
thread_local! {static READS:RefCell<Vec<(String,Buffer)>>=const{RefCell::new(Vec::new())};}
pub(in crate::viewer) fn replay_field()->Option<u64>{
    static TARGET: OnceLock<Option<u64>> = OnceLock::new();
    *TARGET.get_or_init(|| {
        std::env::var_os("RAC_TEST_WINDOW")?;
        std::env::var_os("RAC_PLAYER_DIR")?;
        std::env::var("RAC_E32_REPLAY").ok()?.parse().ok().filter(|n| *n>0)
    })
}
static COMPLETE:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub(in crate::viewer) fn replay()->bool {
    use std::sync::atomic::Ordering::Relaxed;
    replay_field().is_some_and(|n| !COMPLETE.load(Relaxed) && crate::viewer::framecsv::FIELD.load(Relaxed)==n)
}
static FAILED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
fn fail(why:&str) {
    if !FAILED.swap(true,std::sync::atomic::Ordering::Relaxed) {
        eprintln!("studio: incomplete diagnostic capture ({why})");
    }
}
pub(in crate::viewer) fn begin_draw() {
    if !enabled() && !replay() {return;}
    READS.with_borrow_mut(|reads|{
        if !reads.is_empty(){
            static WARN:std::sync::Once=std::sync::Once::new();
            WARN.call_once(||eprintln!("studio: discarding readbacks from a skipped capture"));
            reads.clear();
        }
    });
}
pub(super) fn save(name:&str,data:&[u8]){
    if FAILED.load(std::sync::atomic::Ordering::Relaxed){return;}
    let Some(root)=std::env::var_os("RAC_PLAYER_DIR") else{return fail("missing player directory");};
    let label=match replay_field().filter(|_|replay()) {
        Some(n)=>format!("replay{n}"),None=>"tap400".into()
    };
    let dir=PathBuf::from(root).join(label);
    if let Err(e)=std::fs::create_dir_all(&dir).and_then(|_|std::fs::write(dir.join(name),data)) {
        fail(&format!("{name}: {e}"));
    }
}
fn reserve(d:&Device,name:&str,size:u64)->Buffer{
    let b=d.create_buffer(&wgpu::BufferDescriptor{label:Some("E28 readback"),size,usage:U::COPY_DST|U::MAP_READ,mapped_at_creation:false});
    READS.with_borrow_mut(|v|v.push((name.into(),b.clone())));
    b
}
fn copy(d:&Device,e:&mut CommandEncoder,name:&str,b:&Buffer,size:u64){
    let n=size.min(b.size());
    if n>0 {let dest=reserve(d,name,n);e.copy_buffer_to_buffer(b,0,&dest,0,n);}
}
pub(in crate::viewer) fn host(d:&Device,e:&mut CommandEncoder,s:&super::Bindings){
    if replay() {
        copy(d,e,"hostLights.bin",&s.lights,s.lights.size());
        return;
    }
    if let Some(b)=&s.probe28{
        copy(d,e,"hostTerms.bin",b,b.size());
        copy(d,e,"hostLights.bin",&s.lights,s.lights.size());
    }
}
#[cfg(feature="scene-winner")]
pub(super) fn renderer(d:&Device,e:&mut CommandEncoder,r:&scene_winner::Renderer,frame:&[u8],response:&[[f32;4];4]){
    let Some(base)=frame.get(..40320) else{return fail("short frame constants");};
    save("frame.bin",base);
    save("frame_extended.bin",frame);
    if replay() { copy(d,e,"instances.bin",&r.instances,r.instances.size()); }
    save("response.bin",bytemuck::cast_slice(response));
    save("ends.bin",bytemuck::cast_slice(&r.live_end));
    copy(d,e,"room.bin",&r.diag_lamps,r.diag_lamps.size());
    copy(d,e,"film.bin",&r.diag_film,r.diag_film.size());
    copy(d,e,"pages.bin",&r.pages,r.pages.size());
    if let Some(b)=&r.diag{copy(d,e,"castTerms.bin",b,b.size());}
    if let Some(b)=&r.skin{copy(d,e,"skin.bin",b,u64::from(r.live_end[0])*64);}
    if let Some(b)=&r.skin_indices{copy(d,e,"indices.bin",b,u64::from(r.live_end[1])*4);}
    if !replay() && let Some(b)=&r.joints{copy(d,e,"joints.bin",b,b.size());}
    let tex=&r.bank1;
    let n=tex.depth_or_array_layers();
    for z in (0..n).step_by(32){
        let count=(n-z).min(32);
        let width=tex.width();let height=tex.height();
        let dst=reserve(d,&format!("bank1_{z:04}.rgba"),u64::from(count*width*height*4));
        e.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:tex,mip_level:0,origin:wgpu::Origin3d{x:0,y:0,z},aspect:wgpu::TextureAspect::All},
            wgpu::TexelCopyBufferInfo{buffer:&dst,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(width*4),rows_per_image:Some(height)}},
            wgpu::Extent3d{width,height,depth_or_array_layers:count});
    }
}
pub(in crate::viewer) fn flush(d:&Device){
    if !enabled() && !replay(){return;}
    let v=READS.with_borrow_mut(std::mem::take);
    if v.is_empty(){return;}
    for (_,b) in &v {b.slice(..).map_async(wgpu::MapMode::Read, |_| {});}
    if crate::viewer::gpu_lost::poll(&d, crate::viewer::gpu_errors::read_wait()).is_err(){return fail("device poll");}
    for (name,b) in v {
        let Ok(data)=b.slice(..).get_mapped_range() else{return fail("buffer map");};
        let size=if name.ends_with("Terms.bin"){
            let Some(word)=data.get(..4) else{return fail("short term count");};
            (16+128*u32::from_le_bytes([word[0],word[1],word[2],word[3]]) as usize).min(data.len())
        }else{data.len()};
        save(&name,&data[..size]);
    }
}

pub(in crate::viewer) fn finish_replay(d:&Device) {
    flush(d);
    save("complete.txt", b"All scheduled copies mapped. Check metadata for formats and available timestamps.\n");
    COMPLETE.store(true,std::sync::atomic::Ordering::Relaxed);
}

// Row padding is explicit so a reader can consume any host resolution.
pub(in crate::viewer) fn surface(d:&Device,e:&mut CommandEncoder,name:&str,v:&wgpu::TextureView){
    let t=v.texture();
    let aspect=if t.format()==wgpu::TextureFormat::Depth32Float {wgpu::TextureAspect::DepthOnly}else{wgpu::TextureAspect::All};
    let Some(bpp)=t.format().block_copy_size(Some(aspect)) else {eprintln!("replay: unsupported {name}");return};
    if t.sample_count()!=1 || !t.usage().contains(wgpu::TextureUsages::COPY_SRC) {
        eprintln!("replay: cannot copy {name} {:?} samples {}",t.format(),t.sample_count());return;
    }
    let stride=(t.width()*bpp).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let dst=reserve(d,&format!("{name}.bin"),u64::from(stride)*u64::from(t.height()));
    e.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:t,mip_level:0,origin:wgpu::Origin3d::ZERO,aspect},
        wgpu::TexelCopyBufferInfo{buffer:&dst,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:None}},
        wgpu::Extent3d{width:t.width(),height:t.height(),depth_or_array_layers:1});
    save(&format!("{name}.txt"),format!("{} {} {:?} row_bytes {}\n",t.width(),t.height(),t.format(),stride).as_bytes());
}

#[cfg(feature="scene-winner")]
pub(super) fn record32(d:&Device,q:&wgpu::Queue,e:&mut CommandEncoder,r:&mut scene_winner::Renderer,c:scene_winner::Camera,
    marks:Option<(&wgpu::QuerySet,u32)>) {
    let want=wgpu::Features::TIMESTAMP_QUERY|wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let set=d.features().contains(want).then(||d.create_query_set(&wgpu::QuerySetDescriptor{
        label:Some("replay split 13-15"),ty:wgpu::QueryType::Timestamp,count:6}));
    let capture=|enc:&mut CommandEncoder,name:&str,v:&wgpu::TextureView| {
        // Stamp either side of each DRAW, excluding readback copies.
        let pair=match name {"attributes"=>Some((None,Some(0))),"garden_colour"=>Some((Some(1),Some(2))),
            "water_colour"=>Some((Some(3),Some(4))),"post_colour"=>Some((Some(5),None)),_=>None};
        if let (Some(s),Some((Some(i),_)))=(&set,pair){enc.write_timestamp(s,i);}
        surface(d,enc,name,v);
        if let (Some(s),Some((_,Some(i))))=(&set,pair){enc.write_timestamp(s,i);}
    };
    let (index,valid,taa,linear_aa)=r.replay_history_state();
    save("history.txt",format!("write_index {index} previous_camera {valid} taa {taa} linear_aa {linear_aa}\n").as_bytes());
    // The shared renderer clears joints at the end of record. Snapshot its actual input.
    if let Some(b)=&r.joints { copy(d,e,"joints.bin",b,b.size()); }
    r.record_capture(q,e,c,marks,Some(&capture));
    if let Some(s)=set {
        let tmp=d.create_buffer(&wgpu::BufferDescriptor{label:None,size:48,usage:U::QUERY_RESOLVE|U::COPY_SRC,mapped_at_creation:false});
        e.resolve_query_set(&s,0..6,&tmp,0);
        copy(d,e,"split13_15.u64",&tmp,48);
        save("split13_15.txt",format!("garden water effects | pairs of u64 | ns per tick {}\n",q.get_timestamp_period()).as_bytes());
    } else {save("split13_15.txt",b"Encoder timestamps unavailable\n");}
}

// The host attachment can be packed depth/stencil and multisampled. Read
// every sample through a depth-only view before post, without resolving it.
pub(in crate::viewer) fn forward_depth(d: &Device, e: &mut CommandEncoder, view: &wgpu::TextureView) {
    let tex = view.texture();
    let (w,h,n) = (tex.width(),tex.height(),tex.sample_count());
    let bytes = u64::from(w)*u64::from(h)*u64::from(n)*4;
    if bytes > u64::from(d.limits().max_storage_buffer_binding_size) {
        eprintln!("replay: forward_depth exceeds storage binding limit");
        return;
    }
    let depth = tex.create_view(&wgpu::TextureViewDescriptor {
        aspect: wgpu::TextureAspect::DepthOnly, ..Default::default()
    });
    let pipe=snapshot_pipe(d,n,w,h);
    let buf = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("forward depth f32"), size: bytes, usage: U::STORAGE | U::COPY_SRC, mapped_at_creation: false,
    });
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None, layout: &pipe.get_bind_group_layout(0), entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&depth) },
            wgpu::BindGroupEntry { binding: 1, resource: buf.as_entire_binding() },
        ],
    });
    {
        let mut pass = e.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipe);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
    }
    copy(d, e, "forward_depth.bin", &buf, bytes);
    save("forward_depth.txt",format!("{w} {h} f32 row_bytes {} samples {n} pixel_interleaved source {:?}\n", w*n*4,tex.format()).as_bytes());
}

fn snapshot_pipe(d:&Device,n:u32,w:u32,h:u32)->wgpu::ComputePipeline {
    let (ty, index) = if n == 1 { ("texture_depth_2d","0") }
        else { ("texture_depth_multisampled_2d","i32(i)") };
    let code = format!(r#"
        @group(0) @binding(0) var z: {ty};
        @group(0) @binding(1) var<storage, read_write> dst: array<f32>;
        @compute @workgroup_size(8,8)
        fn snapshot(@builtin(global_invocation_id) p: vec3<u32>) {{
            if (p.x >= {w}u || p.y >= {h}u) {{ return; }}
            for (var i = 0u; i < {n}u; i++) {{
                dst[(p.y * {w}u + p.x) * {n}u + i] = textureLoad(z, vec2<i32>(p.xy), {index});
            }}
        }}"#);
    let code=if crate::viewer::registry::enabled() {
        code.replace(&format!("p.x >= {w}u || p.y >= {h}u"),"any(p.xy >= textureDimensions(z))")
            .replace(&format!("p.y * {w}u"),"p.y * textureDimensions(z).x")
    } else {code};
    let module = crate::viewer::registry::shader(&d, wgpu::ShaderModuleDescriptor {
        label: Some("forward depth readback"), source: wgpu::ShaderSource::Wgsl(code.into()),
    });
    let pipe = crate::viewer::registry::compute(&d, &wgpu::ComputePipelineDescriptor {
        label: Some("forward depth samples"), layout: None, module: &module,
        entry_point: Some("snapshot"), compilation_options: Default::default(), cache: None,
    });
    pipe
}

pub(in crate::viewer) fn boot(d:&Device) {
    if enabled() {for n in [1,crate::viewer::targets::msaa()] {let _=snapshot_pipe(d,n,1,1);}}
}
