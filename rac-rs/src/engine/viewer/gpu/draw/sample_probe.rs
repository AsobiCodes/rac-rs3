//! One instrumented view. Replays use identical vertex inputs, cull and material, with
//! colour and depth writes disabled. Sample counts include overlapped layers.
use super::*;
use std::sync::{OnceLock,Mutex,atomic::{AtomicBool,Ordering}};
const LIMIT:u32=4096;
struct Probe{set:wgpu::QuerySet,rows:Mutex<Vec<String>>,pipes:Mutex<std::collections::HashMap<(bool,u8,u8),wgpu::RenderPipeline>>}
static PROBE:OnceLock<Probe>=OnceLock::new();
static ACTIVE:AtomicBool=AtomicBool::new(false);
static TARGET:OnceLock<Option<u64>>=OnceLock::new();
pub(super) fn start(g:&Gpu)->Option<&'static wgpu::QuerySet>{
    let target=(*TARGET.get_or_init(||std::env::var("RAC_SAMPLE_FIELD").ok()?.parse().ok()))?;
    let field=crate::viewer::framecsv::FIELD.load(Ordering::Relaxed);
    if field<target || PROBE.get().is_some(){return None;}
    eprintln!("sample field {field}");
    let p=PROBE.get_or_init(||Probe{
        set:g.device.create_query_set(&wgpu::QuerySetDescriptor{label:Some("coverage"),ty:wgpu::QueryType::Occlusion,count:LIMIT}),
        rows:Mutex::default(),pipes:Mutex::default()});
    ACTIVE.store(true,Ordering::Relaxed);
    Some(&p.set)
}
pub(super) fn active()->bool{ACTIVE.load(Ordering::Relaxed)}
pub(super) fn draw(g:&Gpu,pass:&mut wgpu::RenderPass<'_>,s:&Scene,name:&str,d:&Draw,inst:u32,flat:bool,k:u8,tex:&wgpu::BindGroup){
    let Some(p)=PROBE.get() else{return};
    let mut rows=p.rows.lock().unwrap();
    let base=rows.len() as u32*4;
    if base>=LIMIT{return;}
    let key=s.tex_slots.iter().find(|(_,v)|**v==d.texture).map_or(0,|(key,_)|*key);
    let alpha=s.tie_alpha.bound(d.texture);
    rows.push(format!("{name} {k} {} {key:x} {} {} {} {} {}",d.texture,d.start,d.count/3,d.cull,alpha.0,alpha.1));
    let mut pipes=p.pipes.lock().unwrap();
    pass.set_bind_group(2,&g.props_gpu.bind,&[]);
    pass.set_bind_group(1,tex,&[]);
    for (j,id) in [0u8,1,2,k+3].into_iter().enumerate(){
        let pipe=pipes.entry((flat,d.cull,id)).or_insert_with(||{
            let tag=["fs_count_all","fs_count_all","fs_count_zero","fs_count_a","fs_count_b","fs_count_opaque"][id as usize];
            let entry=if flat{format!("{tag}_flat")}else{tag.to_owned()};
            g.props_gpu.maker.make(&g.device,&entry,None,false,if id==0{wgpu::CompareFunction::Always}else{wgpu::CompareFunction::LessEqual},
                [None,Some(wgpu::Face::Back),Some(wgpu::Face::Front)][d.cull as usize])
        });
        pass.set_pipeline(pipe);
        pass.begin_occlusion_query(base+j as u32);
        pass.draw_indexed(d.start..d.start+d.count,0,inst..inst+1);
        pass.end_occlusion_query();
    }
}
pub(super) fn finish(device:&wgpu::Device,enc:&mut wgpu::CommandEncoder){
    if !ACTIVE.swap(false,Ordering::Relaxed){return;}
    let p=PROBE.get().unwrap();
    let rows=std::mem::take(&mut *p.rows.lock().unwrap());
    let count=rows.len() as u32*4;
    if count==0{return;}
    let size=u64::from(count)*8;
    let buf=|usage|device.create_buffer(&wgpu::BufferDescriptor{label:Some("coverage"),size,usage,mapped_at_creation:false});
    let stage=buf(wgpu::BufferUsages::QUERY_RESOLVE|wgpu::BufferUsages::COPY_SRC);
    let read=buf(wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ);
    enc.resolve_query_set(&p.set,0..count,&stage,0);
    enc.copy_buffer_to_buffer(&stage,0,&read,0,size);
    let b=read.clone();
    enc.map_buffer_on_submit(&read,wgpu::MapMode::Read,..,move|r|{
        if r.is_err(){eprintln!("sample readback failed");return;}
        let Ok(data)=b.slice(..).get_mapped_range() else{return};
        for (row,n) in rows.iter().zip(bytemuck::cast_slice::<u8,u64>(&data).chunks_exact(4)){
            eprintln!("samples {row} {} {} {} {}",n[0],n[1],n[2],n[3]);
        }
        eprintln!("sample end {}",rows.len());
    });
}

static ORDERED:AtomicBool=AtomicBool::new(false);
pub(super) fn ordered(value:bool){if active(){ORDERED.store(value,Ordering::Relaxed);}}
pub(super) fn measuring()->bool{active() && ORDERED.load(Ordering::Relaxed)}
