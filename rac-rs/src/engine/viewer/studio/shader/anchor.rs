//! The aperture source depends on the frame and the light, not the
//! receiver. Reuse its original five explicit-LOD taps at all pixels of
//! the full-screen triangle. No other vertex entry inherits the lookups.
use crate::viewer::post::Post;

const VS: &str = "@vertex fn vs_full(@builtin(vertex_index) i: u32) -> VO {";
const FILM: &str = "fn st_film(v:VO,c0:vec2i,sceneLight:vec3f)->vec3f {";
const GLASS: &str = "fn dc_glass(uv:vec2f,src:vec3f,g:u32)->vec3f{";
const CALL: &str = "dc_glass(v.uv,at_optics(v,c0,current),u32(round(p.cam[0].w)))";
const PROBE: &str = "let source=dc_anchor(q,z,at.w);";
const SHADE: &str = "if (p.cam[0].w>0.5) { l = st_film(v,c0,l); }";

impl Post {
    // Called only for a recognized integrated film. Commit the vertex and
    // fragment entries together, or keep the original interface throughout.
    pub(in crate::viewer) fn project_film(text: &mut String) -> bool {
        let Some(next) = rewrite(text) else {return false;};
        *text = next;
        true
    }
}

fn rewrite(text: &str) -> Option<String> {
    let src = text.replace("\r\n","\n");
    let grade = src.contains("@fragment fn fs_comp_grade(");
    let count = 1 + usize::from(grade);
    if src.contains("FilmAnchorVO") || src.matches(SHADE).count()!=count
        || src.matches("st_film(").count()!=count+1 || src.matches("dc_glass(").count()!=2
        || src.matches("dc_anchor(").count()!=2 {return None;}
    for token in [VS,FILM,GLASS,CALL,PROBE,"fn dc_anchor(q:vec2f,z:f32,range:f32)->vec4f {",
        "if(g==26u || p.extra.x<=.0 || p.extra.y<.5){return src;}",
        "if(source.a<.004){continue;}","let line=dc_lines(d,size,aspect);",
        "total+=film*gain*source.a*line;"] {
        if src.matches(token).count()!=1 {return None;}
    }

    // Keep the triangle and the exact camera projection from this shader,
    // including the per-light z and radius gates, in the vertex program.
    let vs = src.split_once(VS)?.1.split_once("\n}")?.0;
    let geometry = vs.strip_suffix("return o;")?.replace("var o: VO;","var o: FilmAnchorVO;");
    let glass = src.split_once(GLASS)?.1.split_once("\n}")?.0;
    let first = glass.find("let view=p.cam[1].xyz;")?;
    let end = glass.find("let d=(q-uv)*axis;")?;
    let projection = glass.get(first..end)?
        .replace("var total=vec3f(.0);","")
        .replace("let signal=p.fxl[2u*k+1u];","");
    if !geometry.contains("var o: FilmAnchorVO;")
        || !projection.contains("let count=min(8u,u32(p.extra.y));")
        || !projection.contains("for(var k=0u;k<count;k++){")
        || !projection.contains("let q=.5+vec2f(dot(right,fromEye),dot(up,fromEye))*focal/z;")
        || projection.contains("uv") {return None;}

    let mut fields=String::new();
    let mut store=String::new();
    let mut load=String::from("var source:vec4f;\n        switch k {\n");
    for i in 0..8 {
        fields+=&format!(" @location({}) @interpolate(flat) lamp{i}:vec4f,\n",i+1);
        store+=&format!(" case {i}u:{{o.lamp{i}=anchorValue;}}\n");
        load+=&format!(" case {i}u:{{source=anchors.lamp{i};}}\n");
    }
    load+=" default:{}\n        }";
    let vertex = format!(r#"
struct FilmAnchorVO {{
 @builtin(position) pos:vec4f,
 @location(0) uv:vec2f,
{fields}}};
@vertex fn vs_film_anchor(@builtin(vertex_index) i:u32)->FilmAnchorVO {{
{geometry}
 if(!(p.cam[0].w>0.5) || u32(round(p.cam[0].w))==26u || p.extra.x<=.0 || p.extra.y<.5){{return o;}}
 {projection}
  let anchorValue=dc_anchor(q,z,at.w);
  switch k {{
{store}   default:{{}}
  }}
 }}
 return o;
}}
"#);

    let mut out=src.replace(FILM,"fn st_film(v:VO,c0:vec2i,sceneLight:vec3f,anchors:FilmAnchorVO)->vec3f {")
        .replace(CALL,"dc_glass(v.uv,at_optics(v,c0,current),u32(round(p.cam[0].w)),anchors)")
        .replace(GLASS,"fn dc_glass(uv:vec2f,src:vec3f,g:u32,anchors:FilmAnchorVO)->vec3f{")
        .replace(PROBE,&load)
        .replace(SHADE,"if (p.cam[0].w>0.5) { l = st_film(v,c0,l,anchors); }");
    for name in ["fs_comp","fs_comp_grade"].into_iter().take(count) {
        let head=format!("@fragment fn {name}(v: VO) -> @location(0) vec4<f32> {{");
        if out.matches(&head).count()!=1 {return None;}
        out=out.replacen(&head,&format!("@fragment fn {name}(anchors: FilmAnchorVO) -> @location(0) vec4<f32> {{\n let v=VO(anchors.pos,anchors.uv);"),1);
    }
    out.push_str(&vertex);
    Some(out)
}
