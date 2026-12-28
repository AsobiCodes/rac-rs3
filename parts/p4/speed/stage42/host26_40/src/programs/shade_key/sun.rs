//! Preserve the complete selected sun filter, including its tap order.
use super::{block,once,word};

// A surface may change n during terrain, panels, ice and grain evaluation.
// Preserve the original ambient normal, then fetch the sun and four probe
// samples immediately before the first consumer instead of carrying two
// vec4 results through every intervening material branch.
pub(super) fn sink_light(body:&mut String)->Option<()> {
    let sun="let light=sunEdge(p,z,d,g);";
    let probe="let bounce=ambient(pos,n);";
    once(body,sun,"")?;
    once(body,probe,"let keyProbeNormal=n;")?;
    let start=body.find("let keyProbeNormal=n;")?;
    let end=body.find("var lavaFoot=vec2f(0.);")
        .or_else(||body.find("textureStore(finishOut,p,vec4f(.5+.5*n,m.x));"))?;
    let middle=body.get(start..end)?;
    if word(middle,"light") || word(middle,"bounce") {return None;}
    body.insert_str(end,"let light=sunEdge(p,z,d,g);let bounce=ambient(pos,keyProbeNormal);\n ");
    Some(())
}

pub(super) fn direct_exits(body:&mut String)->Option<()> {
    let a=block(body,"if(shadeKeyHas(keyFlags,4u)){")?.to_owned();
    let b=block(body,"if(shadeKeyHas(keyFlags,8u)){")?.to_owned();
    if ![&a,&b].iter().all(|part|part.contains("textureStore(radiance,") && part.contains("return;")) {
        return None;
    }
    let start=body.find("let sky=bounce.rgb*(.55+.45*bounce.w);")?
        +"let sky=bounce.rgb*(.55+.45*bounce.w);".len();
    let middle=body.get(start..body.find(&a)?)?;
    if middle.contains("textureStore(") || middle.contains("return;") ||
        middle.contains("n=normalize(") || middle.contains("tex=vec4f(") {return None;}
    once(body,&a,"")?;
    once(body,&b,"")?;
    body.insert_str(start,&format!("\n {a}\n {b}\n"));
    Some(())
}

