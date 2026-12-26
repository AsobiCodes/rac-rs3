//! RAC_DRAW_PATHS=N: which path drew what. At the N-th picture of the fast scene pass its pixels go into the run's player folder:
//! `paths_material.bin`, `paths_depth.bin`, `paths_light.bin` (width and height, then the texels) and `paths.txt` (which slots
//! belong to which source). A pixel that looks different in the finished picture was drawn over by the host. Hidden runs only.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32,Ordering::Relaxed};
use wgpu::{BufferDescriptor,BufferUsages as U,CommandEncoder,Device,MapMode,TextureAspect,TextureView};

fn wanted()->Option<u32> {
    static N:std::sync::OnceLock<Option<u32>>=std::sync::OnceLock::new();
    *N.get_or_init(||{
        std::env::var_os("RAC_TEST_WINDOW")?;
        std::env::var("RAC_DRAW_PATHS").ok()?.parse().ok().filter(|n|*n>0)
    })
}

fn copy(d:&Device,e:&mut CommandEncoder,v:&TextureView,aspect:TextureAspect,out:PathBuf) {
    let t=v.texture();
    let Some(bpp)=t.format().block_copy_size(Some(aspect)) else{return};
    let row=t.width()*bpp;
    let stride=row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let b=d.create_buffer(&BufferDescriptor{label:Some("draw paths"),size:u64::from(stride)*u64::from(t.height()),
        usage:U::COPY_DST|U::MAP_READ,mapped_at_creation:false});
    e.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo{texture:t,mip_level:0,origin:wgpu::Origin3d::ZERO,aspect},
        wgpu::TexelCopyBufferInfo{buffer:&b,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:None}},
        wgpu::Extent3d{width:t.width(),height:t.height(),depth_or_array_layers:1});
    let (size,read)=([t.width(),t.height()],b.clone());
    e.map_buffer_on_submit(&b,MapMode::Read,..,move|done|{
        if done.is_err() {eprintln!("draw paths: read back failed");return;}
        let Ok(raw)=read.slice(..).get_mapped_range() else{return};
        let mut data=bytemuck::cast_slice::<u32,u8>(&size).to_vec();
        for line in raw.chunks_exact(stride as usize) {data.extend_from_slice(&line[..row as usize]);}
        match std::fs::write(&out,data) {
            Ok(())=>eprintln!("draw paths: {}",out.display()),
            Err(e)=>eprintln!("draw paths: {}: {e}",out.display()),
        }
    });
}

pub(super) fn capture(d:&Device,e:&mut CommandEncoder,r:&scene_winner::Renderer,p:&crate::viewer::gpu::coverage::Packet) {
    static SEEN:AtomicU32=AtomicU32::new(0);
    let Some(n)=wanted() else{return};
    if SEEN.fetch_add(1,Relaxed)+1!=n {return;}
    let Some(dir)=std::env::var_os("RAC_PLAYER_DIR").map(PathBuf::from) else{return};
    copy(d,e,&r.attributes,TextureAspect::All,dir.join("paths_material.bin"));
    copy(d,e,&r.depth,TextureAspect::DepthOnly,dir.join("paths_depth.bin"));
    copy(d,e,&r.linear,TextureAspect::All,dir.join("paths_light.bin"));
    // The slots: the level's own pages first, then the materials of each layer in the order of the packet.
    let mut text=format!("the level's own materials: slots 0 to {}\n",p.page_count.saturating_sub(1));
    let mut base=p.page_count;
    for name in &p.order {
        let n=p.materials.keys().filter(|(a,_)|a==name).count();
        text+=&format!("{name}: slots {base} to {}\n",(base+n).saturating_sub(1));
        base+=n;
    }
    text+="actors and other live things: slots above\nmaterial word: slot in the low 12 bits; depth 0 = not drawn by the fast pass\n";
    let _=std::fs::write(dir.join("paths.txt"),text);
}
