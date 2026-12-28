//! A lamp can add colour without affecting which other lamps get shadows.
//! Use a cheap upper bound to identify those cases before evaluating the
//! specular lobe twice. No sharing between pixels, frames or materials.
use super::geology::tuned;

const LOOP: &str = " for(var j=0u;j<q.y;j++){";
const GATE: &str = "if(power<.001||ndl+wrap<=0.){continue;}";
const RATING: &str =
    "let rating=power*(factor+min(2.5,lobe*max(fresnel.x,max(fresnel.y,fresnel.z))));";
const RANK: &str =
    "if(ordered && q.y>u32(most)){bar=lampBar(q,pos,n,v,mirrorDir,nv,f0,rough,most);}";

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if tuned("visible_light", 0.) <= 0.5
        || text.contains("fn e28row(")
        || !text.contains("return vec2u(table>>5u,table&31u);")
        || ["RAC_WGSL_DIR", "RAC_E28_TAP", "RAC_LAMP_QUEUE", "RAC_LIGHT_CACHE"]
            .iter().any(|k| std::env::var_os(k).is_some())
    {
        return;
    }
    let Some(a) = text.find("fn lampBar(") else { return };
    let Some(b) = text.find("fn lamps(").filter(|&b| b > a) else { return };
    let Some(c) = text[b..].find("\n}").map(|len| b + len) else { return };
    if let Some(new) = rewrite(&text[a..b], &text[b..c]) {
        text.replace_range(a..c, &new);
    }
}

fn once(code: &mut String, before: &str, after: &str) -> Option<()> {
    let mut hits = code.match_indices(before);
    let i = hits.next()?.0;
    if hits.next().is_some() { return None; }
    code.replace_range(i..i + before.len(), after);
    Some(())
}

// For a near lamp rating > .025, any bar < .019 has the same effect as
// zero: the test passes and smoothstep(bar,1.25*bar,rating) is exactly 1.
// For every other lamp faint stays 1 and there is no query. Bound rating
// by power*(1+2.5), with slack (.0054*3.5 = .0189). Keep the original
// ranking whenever enough candidates remain to make the bar significant.
fn rewrite(rank: &str, body: &str) -> Option<String> {
    let (header, raw) = rank.split_once(LOOP)?;
    let (score, old) = raw.split_once(RATING)?;
    let gate = score.split_once(GATE)?.0;
    let (head, after) = body.split_once(LOOP)?;
    let (signature, insertion) = include_str!("../../lamp_budget_bar.wgsl").split_once("RATE\n")?;
    if header.trim() != signature.trim() || old.trim() != insertion.trim()
        || !head.contains("let most=i32(budget(5.,3.,1.));")
        || !head.contains("let q=lampList(pos);")
        || !score.contains("let factor=saturate((ndl+wrap)/(1.+wrap));")
        || !score.contains("let k=subcells[q.x+j];")
        || after.split_once(RATING)?.0 != score
        || !after.contains("if(rays<most && near && rating>bar){")
        || !after.contains("known=smoothstep(bar,bar*1.25,rating);")
        || !after.contains("if(rating>bar && faint<1.)")
        || !after.contains("let blind=power*e.rgb*((1.-known)*(1.-faint));")
    {
        return None;
    }
    let mut out = String::from(
        "fn lampCandidates(q:vec2u,pos:vec3f,n:vec3f,limit:u32)->vec2u{\n var live=0u;var possible=0u;\n"
    );
    out.push_str(LOOP);
    // As soon as even the whole unseen suffix fits, stop the prepass.
    // All its lights still run through the original gates in lamps().
    out.push_str(r#"
  if(q.y-j+countOneBits(possible)<=limit){
   let tailBits=(1u<<q.y)-(1u<<j);
   return vec2u(live|tailBits,0u);
  }"#);
    out.push_str(gate);
    out.push_str(GATE);
    out.push_str(r#"
  live|=1u<<j;
  if(!(power<.0054)){possible|=1u<<j;}
 }
 return vec2u(live,possible);
}
"#);
    let prefix = header.split_once("most:i32)->f32{")?.0;
    out.push_str(prefix);
    out.push_str(r#"most:i32,candidates:u32)->f32{
 var slots=candidates;
 var first=vec4f(0.);
 var last=vec2f(0.);
 while(slots!=0u){
  let j=firstTrailingBit(slots);slots&=slots-1u;"#);
    out.push_str(score);
    out.push_str(RATING);
    // In a descending list, each slot keeps its value or receives the
    // smaller of the incoming rating and its predecessor. Use both OLD
    // vectors before updating first. Equal values give the same cut.
    out.push_str(r#"
  if(rating>last.y){
   last=max(last,min(vec2f(rating),vec2f(first.w,last.x)));
   first=max(first,vec4f(rating,min(vec3f(rating),first.xyz)));
  }
 }
 return select(select(first.y,first.w,most==3),last.y,most==5);
}
"#);
    let mut main = body.to_owned();
    once(&mut main, RANK, PLAN)?;
    once(&mut main, LOOP, r#" while(lampBits!=0u){
  let j=firstTrailingBit(lampBits);lampBits&=lampBits-1u;"#)?;
    once(&mut main, "let near=rating>.025 && distance(pos,eye())<88.;",
         "let near=rating>.025 && inRange;")?;
    // With no sharing, known stays 1, blind is zero and neither asked
    // nor seen affects the answer. Preserve the attenuation at the ray.
    once(&mut main, "if(ordered && near){faint=", "if(bar>0. && near){faint=")?;
    once(&mut main, "if(asked>0.){let share=", "if(bar==0.){return result;}\n if(asked>0.){let share=")?;
    out.push_str(&main);
    Some(out)
}

const PLAN: &str = r#"if(q.y==0u){return result;}
 let inRange=distance(pos,eye())<88.;
 var lampBits=(1u<<q.y)-1u;
 if(ordered && inRange && q.y>u32(most)){
  let masks=lampCandidates(q,pos,n,u32(most));
  lampBits=masks.x;
  if(countOneBits(masks.y)>u32(most)){
   bar=lampBar(q,pos,n,v,mirrorDir,nv,f0,rough,most,masks.y);
   if(bar<.019){bar=0.;}
  }
 }"#;
