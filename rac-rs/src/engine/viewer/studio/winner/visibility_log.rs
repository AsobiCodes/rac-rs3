//! Read back only small counters, asynchronously on the normal submit.
use wgpu::{BufferDescriptor,BufferUsages,Device,CommandEncoder,MapMode};

pub(super) fn capture(map:usize,d:&Device,enc:&mut CommandEncoder,r:&scene_winner::Renderer){
    let Some(b)=r.coverage.as_ref() else {return;};
    let Some(log)=crate::viewer::gpu::coverage::Ledger::begin(map) else{return;};
    let read=d.create_buffer(&BufferDescriptor{label:Some("GF visibility"),size:24624,
        usage:BufferUsages::COPY_DST|BufferUsages::MAP_READ,mapped_at_creation:false});
    enc.copy_buffer_to_buffer(b,0,&read,0,16);
    enc.copy_buffer_to_buffer(b,16,&read,48,24576);
    enc.copy_buffer_to_buffer(&r.counters,0,&read,16,32);
    let dst=read.clone();
    enc.map_buffer_on_submit(&read,MapMode::Read,..,move|result|{
        if result.is_err(){eprintln!("GF visibility readback failed");return;}
        let Ok(raw)=dst.slice(..).get_mapped_range() else{return};
        let v=bytemuck::cast_slice::<u8,u32>(&raw);
        let counts:Vec<_>=v[12..4108].chunks_exact(2).enumerate()
            .filter(|(_,pair)|pair[0]!=0 || pair[1]!=0)
            .map(|(slot,pair)|(slot,pair[0],pair[1],v[4108+slot])).collect();
        eprintln!("GF_CUT map={map} field={} page_reject_accept_threshold={counts:?}",log.field);
        eprintln!("GF_VIS map={map} field={} cliff_fade_px={} behind_hit_px={} alpha_px={} range={} solid_batches={} cutout_batches={} hiz={} tier0={} tier1={} tier2={}",
            log.field,v[0],v[1],v[2],v[3],v[4],v[5],v[7],v[8],v[9],v[10]);
    });
}
