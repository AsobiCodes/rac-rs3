//! Lamp ordering already visits each local source once and rejects the
//! ones that cannot contribute. Reuse those decisions for the accumulation
//! loop in the very same invocation. No cross-pixel or temporal reuse.
use super::geology::tuned;

const START: &str = " for(var j=0u;j<q.y;j++){";
const GATE: &str = "if(power<.001||ndl+wrap<=0.){continue;}";
const VARS: &str = "var top=array<f32,6>(0.,0.,0.,0.,0.,0.);";
const SCORE: &str = "  if(rating<=top[most]){continue;}";
const RANK: &str = "if(ordered && q.y>u32(most)){bar=lampBar(q,pos,n,v,mirrorDir,nv,f0,rough,most);}";

pub(super) fn adapt(text: &mut String) {
    if tuned("lamp_span",0.) <= 0.5 || text.contains("fn e28row(") { return; }
    let Some(a) = text.find("fn lampBar(") else { return };
    let Some(b) = text.find("fn lamps(").filter(|&b| b > a) else { return };
    let Some(c) = text[b..].find("\n}").map(|n| n+b) else { return };
    if let Some(result) = rewrite(&text[a..b],&text[b..c]) {
        text.replace_range(a..c,&result);
    }
}

fn rewrite(rank: &str, body: &str) -> Option<String> {
    let gate = |s: &str| s.find(START).and_then(|a| {
        let n = s[a..].find(GATE)?;
        Some((a,n+GATE.len()))
    });
    let (a,len) = gate(rank)?;
    let (b,size) = gate(body)?;
    // Reject a specialization where the two copies no longer agree.
    if rank[a..a+len] != body[b..b+size] || !rank.contains(VARS)
        || !rank.contains("most:i32)->f32{") || !body.contains(RANK)
        || !rank.contains("return top[most];") || !body.contains("let most=i32(budget(5.,3.,1.));")
        || !body.contains("let near=rating>.025 && distance(pos,eye())<88.;") { return None; }
    let end = rank.find(SCORE)?;
    if end <= a+len { return None; }
    let mut out = rank[..a].replace("most:i32)->f32{","most:i32)->vec2u{")
        .replace(VARS,"var liveBits=0u;var ranked0=0.;var ranked1=0.;var ranked2=0.;var ranked3=0.;var ranked4=0.;var ranked5=0.;");
    out.push_str(&rank[a..a+len]);
    out.push_str("\n  if(j<32u){liveBits|=1u<<j;}\n");
    out.push_str(&rank[a+len..end]);
    // The rank after the last ray is 1, 3 or 5. Insert in the original
    // order, including ties. No array indexing or tier-specific pipeline.
    out.push_str("  var rankCarry=rating;\n");
    for i in 0..6 {
        out.push_str(&format!("  if(rankCarry>ranked{i}){{let priorRank=ranked{i};ranked{i}=rankCarry;rankCarry=priorRank;}}\n"));
    }
    out.push_str(r#" }
 let cut=select(select(ranked1,ranked3,most==3),ranked5,most==5);
 return vec2u(bitcast<u32>(cut),liveBits);
}
"#);
    out.push_str(&body[..b].replace(RANK,r#"var remaining=0xffffffffu;
 if(ordered && q.y>u32(most) && distance(pos,eye())<88.){
  let rated=lampBar(q,pos,n,v,mirrorDir,nv,f0,rough,most);
  bar=bitcast<f32>(rated.x);remaining=rated.y;
 }"#));
    // Iterate the set bits from low to high. Beyond the first 32 slots,
    // execute every candidate in order, as on the ordinary path.
    out.push_str(r#" var cursor=0u;
 loop {
  var j=cursor;
  if(j<32u){
   if(remaining==0u){j=32u;}
   else{j=firstTrailingBit(remaining);remaining&=remaining-1u;}
  }
  if(j>=q.y){break;}
  cursor=j+1u;
"#);
    // The full-resolution light path and the optional moving-shadow
    // field wrap their static-ray test differently. In both, openLamps
    // discards the hit unconditionally. Keep the receiver's other rays.
    let tail = &body[b+START.len()..];
    let begin = "if(!writing){\n   var rq:ray_query;";
    let finish = "if(writing && seed>=0. && !legacy){";
    if let Some((head, raw)) = tail.split_once(begin)
        && let Some((block, _)) = raw.split_once(finish)
        && block.matches("&rq").count() == 3 && block.contains("RayDesc(5u,1u,")
        && block.contains("if(!openLamps && rayQueryGetCommittedIntersection(&rq).kind!=0u){")
    {
        out.push_str(head);
        out.push_str("if(!writing && !openLamps){\n   var rq:ray_query;");
        out.push_str(raw);
    } else {
        out.push_str(tail);
    }
    Some(out)
}
