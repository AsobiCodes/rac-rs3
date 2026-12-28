//! Same receiver coordinates and padded edges as the 8x8 dispatch. The
//! lighting entries use only global pixel IDs, with no neighbour communication.
//! Keep the shader and command decisions together for the entire process.
use super::{CommandEncoder, ComputeJob};
use std::sync::OnceLock;

static SMALL:OnceLock<bool>=OnceLock::new();
fn enabled()->bool{
    *SMALL.get_or_init(||crate::programs::geology::tuned("shade_wave",0.)>0.5
        && ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"]
            .iter().all(|k|std::env::var_os(k).is_none()))
}

pub(super) fn adapt(text:&mut String) {
    if !enabled(){return;}
    // The equipment rig is shared by the workgroup. Its eight lanes
    // must also initialize every odd half-height group. Aerial and full
    // size passes retain their original initializer.
    if text.contains("fn l01_prepare(") {
        let start = text.find("fn l01_prepare(").unwrap();
        let end = start+text[start..].find("\n}").unwrap()+2;
        let half = text[start..end].replace("fn l01_prepare(","fn halfRig(").replace("id.y&7u","id.y&3u");
        assert!(half.contains("id.y&3u"));
        text.push('\n');
        text.push_str(&half);
        text.push('\n');
    }
    for entry in ["lighting","lightingMetal","actorLight","actorLightMetal"] {
        let old=format!("@compute @workgroup_size(8,8) fn {entry}(");
        // All built-in lighting recipes have the four independent entries.
        // Never allow a partial change to their group dimensions.
        assert_eq!(text.matches(&old).count(),1,"unexpected lighting entry {entry}");
        let start=text.find(&old).unwrap();
        let end=start+text[start..].find('}').unwrap()+1;
        let updated=text[start..end].replace("(8,8)","(8,4)").replace("l01_prepare(id);","halfRig(id);");
        text.replace_range(start..end,&updated);
    }
}

pub(super) fn dispatch(enc:&mut CommandEncoder,job:&ComputeJob,x:u32,y:u32) {
    super::compute(enc,job,x,if enabled(){2*y}else{y});
}
