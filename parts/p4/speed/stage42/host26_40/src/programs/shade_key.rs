//! Specialize the two world entries. Actor, replay and diagnostic entries
//! retain the original shade function. No level or material ID assumptions.
use super::geology::tuned;
mod sun;

pub(super) fn adapt(_d:&wgpu::Device,text:&mut String) {
    if !(tuned("shade_key",0.)>0.5) || text.contains("fn e28row(")
        || ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"]
            .iter().any(|key|std::env::var_os(key).is_some())
        || text.contains("queuedPixel") || text.contains("if(writing || actors)")
    { return; }
    if let Some(new)=specialize(text) { *text=new; }
}

const HEAD:&str="fn shade(id:vec3u,actors:bool,metalOn:bool){";
const KEY:&str="fn shadeWorldKey(id:vec3u,metalOn:bool){\n let actors=false;";
const TAG:&str="fn tagged(slot:u32,bits:u32)->bool{return (cam.tags[slot>>2u][slot&3u]&bits)!=0u;}";

fn specialize(text:&str)->Option<String> {
    if !text.contains(TAG) || !text.contains("let blades=hv_surface(")
        || !text.contains("let light=sunEdge(p,z,d,g);") || text.contains("shadeWorldKey")
    {return None;}
    let mut code=text.to_owned();
    let mut body=block(text,HEAD)?.to_owned();
    once(&mut body,HEAD,KEY)?;
    strip_actor(&mut body)?;
    // The slot and the packed vertex are constant for the entire invocation.
    // Repeated normal(g,d) otherwise also expands the six-iteration ripple.
    once(&mut body,"let g=textureLoad(gb,p,0);",
        "let g=textureLoad(gb,p,0);let keyFlags=cam.tags[(g.w&4095u)>>2u][g.w&3u];")?;
    once(&mut body,"tagged(g.w&4095u,128u)!=actors","(keyFlags&128u)!=0u")?;
    body=body.replace("tagged(slot,","shadeKeyHas(keyFlags,")
        .replace("cam.tags[slot>>2u][slot&3u]","keyFlags")
        .replace("normal(g,d)","keyNormal");
    once(&mut body,"var n=keyNormal;","let keyNormal=normal(g,d);var n=keyNormal;")?;
    once(&mut body,"if(!actors || !shadeKeyHas(keyFlags,4096u) || (g.w&0x02000000u)==0u){tex=surface(slot,st,g);}",
        "tex=surface(slot,st,g);")?;
    sun::sink_light(&mut body)?;
    // The two special receiver exits are independent of the ordinary
    // lighting recipe. Leave wave membership unchanged for any shared
    // light query variant, and leave all passes with extra stores alone.
    // fadeSun alone owns seenActor. Its independent workgroup flag
    // is never read by either world shading entry. Reject other writers.
    let isolated = tuned("shade_key",0.)>=1.5 && text.contains("fn fadeSun(")
        && text.matches("seenActor").count()==3
        && text.lines().filter(|l|l.contains("atomic")).all(|line| {
            matches!(line.trim(), "var<workgroup> seenActor:atomic<u32>;"
                |"if(tagged(textureLoad(gb,q,0).w&4095u,128u)){atomicStore(&seenActor,1u);}"
                |"if(atomicLoad(&seenActor)!=0u){sunForPixel(id);}")
        });
    if !text.contains("subgroup") && (!text.contains("atomic") || isolated) &&
        !text.contains("var<storage,read_write>") {
        sun::direct_exits(&mut body)?;
    }
    for (name,metal) in [("lighting",false),("lightingMetal",true)] {
        let start=format!("fn {name}(@builtin(global_invocation_id) id:vec3u){{");
        let entry=block(&code,&start)?.to_owned();
        let mut new=entry.clone();
        once(&mut new,&format!("shade(id,false,{metal});"),&format!("shadeWorldKey(id,{metal});"))?;
        once(&mut code,&entry,&new)?;
    }
    code.push_str("\nfn shadeKeyHas(flags:u32,bits:u32)->bool{return (flags&bits)!=0u;}\n");
    code.push_str(&body);
    code.push('\n');
    Some(code)
}

// The world entry always supplies actors=false. Both charted and uncharted
// gear therefore select false, and neither of the actor lighting blocks runs.
fn strip_actor(body:&mut String)->Option<()> {
    let typed="let typed=actors && ";
    if !body.contains("let charted=typed && (g.w&0x02000000u)!=0u;") ||
        !body.contains("let gear=select(actors && (g.z&0x00fffe00u)==0x00ea0000u && (g.z&511u)<421u,charted && swatch<421u,typed);") ||
        !body.contains("let restored=tagged(slot,1073741824u);")
    {return None;}
    let start=body.find(typed)?;
    let end=body[start..].find("if(restored && !actors){")?+start;
    let removed=&body[start..end];
    if !removed.contains("if(gear){") || removed.contains("textureStore(") {return None;}
    body.replace_range(start..end,"let gear=false;let restored=tagged(slot,1073741824u);\n ");
    let coat=block(body,"if(typed){")?.to_owned();
    if !coat.contains("actorCoat(") || !coat.contains("textureStore(radiance,") {return None;}
    once(body,&coat,"")?;
    let tail=block(body,"if(actors){\n  let wrap=")?.to_owned();
    if !tail.contains("subject_lighting(") {return None;}
    once(body,&tail,"")?;
    for name in ["typed","lampStrength","style","charted","swatch"] {
        if word(body,name) {return None;}
    }
    Some(())
}

fn word(code:&str,name:&str)->bool {
    code.lines().any(|s|s.split("//").next().unwrap_or("")
        .split(|c:char|!c.is_ascii_alphanumeric() && c!='_').any(|w|w==name))
}

fn once(code:&mut String,old:&str,new:&str)->Option<()> {
    let mut m=code.match_indices(old);
    let at=m.next()?.0;
    if m.next().is_some() {return None;}
    code.replace_range(at..at+old.len(),new);
    Some(())
}

// Match complete blocks, including additions from the shader recipe.
fn block<'a>(s:&'a str,head:&str)->Option<&'a str> {
    let start=s.find(head)?;
    let mut level=0u32;
    let mut base=start;
    for line in s[start..].split_inclusive('\n') {
        for (i,b) in line.split("//").next()?.bytes().enumerate() {
            if b==b'{' {level+=1;}
            if b==b'}' {
                level=level.checked_sub(1)?;
                if level==0 {return s.get(start..base+i+1);}
            }
        }
        base+=line.len();
    }
    None
}
