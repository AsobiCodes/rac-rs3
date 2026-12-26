//! Keep the original residual list and same index ranges in both passes.
//! Any ineligible command is drawn normally, with the same winning samples.
//! A view with too many commands uses the ordinary prepass throughout.
use super::super::{Batch5,Command};
use super::Packet;
use crate::viewer::{shadowvol::STENCIL_CLEAR,worldz::Shell};
use wgpu::RenderPass;

type List<'a>=(usize,&'a Batch5,Vec<Command>);

fn eligible(packet:&Packet,layer:usize,batch:&Batch5,cmd:&Command,mode:u8)->bool{
    let Some(routes)=packet.routes.get(layer)else{return false;};
    if cmd.instances.is_empty() || !cmd.instances.clone().all(|i|
        routes.get(i as usize).copied()==Some("mixed-shell")){return false;}
    let Some(&(flags,_,_,_))=batch.inventory.materials.get(cmd.material)else{return false;};
    match mode {
        1=>flags&8==0,
        2=>true,
        3=>flags&8!=0,
        _=>false,
    }
}

fn identity(k:u32)->u32 {
    // Zero and the clear value never name a material.
    k+1+u32::from(k+1>=STENCIL_CLEAR)
}

pub(super) fn draw(pass:&mut RenderPass<'_>,pipes:&Shell,packet:&Packet,lists:&[List<'_>],log:bool)->bool{
    let count:usize=lists.iter().map(|(_,_,list)|list.len()).sum();
    if count==0 || count>254{return false;}
    let mut shared=Vec::with_capacity(count);
    for (layer,b,list) in lists{
        shared.extend(list.iter().map(|cmd|eligible(packet,*layer,b,cmd,pipes.mode)));
    }
    if !shared.contains(&true){return false;}
    if log {
        let n=shared.iter().filter(|v|**v).count();
        eprintln!("GF_SHELL mode={} shared={n} total={count}",pipes.mode);
    }
    for marking in [true,false]{
        let mut i=0;
        if marking {pass.set_pipeline(&pipes.mark);}
        for (_,b,list) in lists{
            for cmd in list{
                if !marking{
                    pass.set_pipeline(if shared[i]{&pipes.shared}else{&pipes.native});
                }
                pass.set_stencil_reference(identity(i as u32));
                b.issue(pass,std::slice::from_ref(cmd),None,false);
                i+=1;
            }
        }
    }
    pass.set_stencil_reference(STENCIL_CLEAR);
    pass.set_pipeline(&pipes.clear);
    pass.draw(0..3,0..1);
    true
}
