//! Optional mixed-material residual replay. The Z draw writes one stencil
//! identity per submitted command, independently for each MSAA sample.
//! Return all bits to the standard volume counter before leaving the pass.
use super::{Maker,State};
use wgpu::{CompareFunction as C,RenderPipeline,ShaderModule,StencilOperation as S};

pub(in crate::viewer) struct Shell {
    pub mark:RenderPipeline,
    pub native:RenderPipeline,
    pub shared:RenderPipeline,
    pub clear:RenderPipeline,
    pub mode:u8,
}

pub(super) fn adapt(source:&mut String,replay:bool)->u8 {
    let level=crate::devtune::f32("winner_shell_rate",0.).round() as u8;
    if !replay || !(1..=3).contains(&level) || !crate::viewer::gpu::glass::enabled()
        || !source.contains("fn st_world(") || !source.contains("fn fs_layers_z(") {
        return 0;
    }
    let mask=if source.contains("var<private> st_has_samples:bool"){
        "st_has_samples=mask_in!=0u;"
    }else{""};
    source.push('\n');
    source.push_str(&include_str!("shell.wgsl").replace("// HAS_COVERAGE",mask));
    level
}

impl Shell {
    pub(super) fn new(maker:&Maker,module:&ShaderModule,w:State,mode:u8)->Self{
        let state=State {vs:"vs_p5",fs:"fs_layers_z",bias:0,stencil_pass:S::Replace,stencil_write_mask:0xff,..w};
        let mark=maker.make(module,state,None);
        let colour=State {vs:"vs_p5",fs:"fs",bias:0,depth_write:false,stencil_compare:C::Equal,..w};
        let native=maker.make(module,colour,None);
        let shared=maker.make(module,State{fs:"fs_shell",..colour},None);
        let clear=maker.make(module,State{vs:"vs_shell_clear",fs:"fs_shell_clear",depth_write:false,..state},None);
        eprintln!("worldz: exact shell ownership, lighting mode {mode}");
        Self{mark,native,shared,clear,mode}
    }
}
