//! A bit hides exactly one whole 64-point skinning group. A missing mask
//! always processes every group. Static attachments use their own zero mask.
use super::*;

fn enabled() -> bool {
    crate::programs::geology::tuned("live_skin",0.) > 0.5
        && crate::programs::geology::tuned("skin_tiles",0.) > 0.5
        && std::env::var_os("RAC_E28_TAP").is_none()
        && std::env::var_os("RAC_WGSL_DIR").is_none()
}

pub(super) fn buffer(d:&Device, vertices:u32)->Option<Buffer> {
    enabled().then(|| alloc(d,4*u64::from(vertices.div_ceil(2048).max(1)),
        BufferUsages::STORAGE | BufferUsages::COPY_DST))
}

pub(super) fn shader(source:&mut String) {
    if !enabled(){return;}
    let head="@compute @workgroup_size(64) fn skin(";
    let start="let i=id.x;if(i>=arrayLength(&vertices)){return;}";
    assert_eq!(source.matches(head).count(),1);
    assert_eq!(source.matches(start).count(),1);
    *source=source.replacen(head,&format!("@group(0) @binding(5) var<storage, read> skinInactive:array<u32>;\n{head}"),1);
    *source=source.replacen(start,&format!("{start}\n if(cam.params[11].x<.5 && (skinInactive[i>>11u]&(1u<<((i>>6u)&31u)))!=0u){{return;}}"),1);
}

impl Renderer {
    pub fn hidden_skin(&self)->bool { self.shared_live && self.skin_mask.is_some() && self.params[68]<0.5 }

    /// The calling stage only skips unallocated vertices and retained
    /// poses which cannot contribute to this draw. The mask is single-use.
    pub fn set_hidden_skin(&mut self, q:&Queue, mask:&[u32]) {
        if !self.hidden_skin() || mask.len() != self.live_end[0].div_ceil(2048) as usize {return;}
        let Some(b)=&self.skin_mask else{return;};
        let bytes=bytemuck::cast_slice(mask);
        if bytes.is_empty() || bytes.len() as u64>b.size() {return;}
        q.write_buffer(b,0,bytes);
        self.mask_supplied=true;
    }
}
