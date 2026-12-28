//! Batch the inline moving-shadow queries in groups of four. Each lane
//! issues its surviving queries in ascending sample order. In a partially
//! covered penumbra, lanes with different live sample numbers can therefore
//! enter rayQueryProceed together. No ray or hit data passes between lanes.
use super::geology::tuned;

const START: &str = "fn grMayHit(";
const LAMP: &str = "fn grLamp(";
const LOOP: &str = "for(var j=0u;j<u32(budget(24.,12.,4.));j++){";
const END: &str = "return sum/budget(24.,12.,4.);";
const CHECK: &str = "if(!grOne(cover,delta)){sum+=1.;continue;}";
const MERGE: &str = "out.valid=1u;";

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if !(tuned("lamp_mask", 0.) > 0.5) || text.contains("fn e28row(")
        || ["RAC_WGSL_DIR","RAC_E28_TAP"]
            .iter().any(|key|std::env::var_os(key).is_some())
        || text.matches(START).count()!=1 || text.matches(LAMP).count()!=1
        || text.matches("grMayHit(").count()!=2 || text.matches("grOne(").count()!=2
    {
        return;
    }
    let Some(a) = text.find(START) else { return };
    let Some(b) = text.find(LAMP).filter(|&b| b > a) else { return };
    let Some(end) = text[b..].find("\n}").map(|n|b+n+2) else { return };
    if let Some(new) = rewrite(&text[a..b],&text[b..end]) {
        text.replace_range(a..end,&new);
    }
}

fn rewrite(bounds: &str, lamp: &str) -> Option<String> {
    // Only the ordinary recipe. In particular leave the phased field,
    // shadow queue and occupancy-map variants with their own predicates.
    let reference = include_str!("../../cast_contact.wgsl").replace("\r\n","\n");
    let (_,source) = reference.split_once(START)?;
    let (b,l) = source.split_once(LAMP)?;
    let ordinary = format!("{LAMP}{l}").replace("j<24u","j<u32(budget(24.,12.,4.))")
        .replace("return sum/24.;",END);
    if bounds.replace("\r\n","\n").trim()!=format!("{START}{b}").trim()
        || lamp.replace("\r\n","\n").trim()!=ordinary.trim()
        || !bounds.contains("if(box.valid==2u){return true;}")
        || !bounds.contains("out.lo=min(out.lo,lo);")
        || !bounds.contains("out.hi=max(out.hi,hi);")
        || bounds.matches(MERGE).count()!=1
        || !lamp.contains("let delta=ray+select(extent,vec3f(0.),j==23u);")
    { return None; }
    let (head,body) = ordinary.split_once(LOOP)?;
    let (sample,tail) = body.split_once(CHECK)?;
    let (query,_) = tail.rsplit_once("\n }")?;
    if query.matches("rayQueryInitialize(").count()!=1
        || !query.contains("sum+=select(0.,1.,rayQueryGetCommittedIntersection(&rq).kind==0u);")
    { return None; }

    // The union can only grow. Once it contains the ray origin, the
    // segment overlap test passes and every slab interval contains zero
    // (parallel axes use [0,1]). Use the existing trace-all sentinel.
    let mut out = bounds.replace(MERGE,r#"out.valid=1u;
    if(all(out.lo<=vec3f(0.)) && all(out.hi>=vec3f(0.))){out.valid=2u;return out;}"#);
    out.push_str("fn lampMaskDelta(ray:vec3f,ax:vec3f,ay:vec3f,tube:vec3f,seed:f32,j:u32)->vec3f{");
    out.push_str(sample);
    out.push_str("return delta;\n}\n");
    out.push_str(head);
    out.push_str(PACK);
    out.push_str(query);
    out.push_str(ADVANCE);
    out.push_str(END);
    out.push_str("\n}");
    Some(out)
}

// The three budgets are all multiples of four. Named deltas avoid local
// arrays with runtime indexing. The mask is private to this receiver.
const PACK: &str = r#"let lampCount=u32(budget(24.,12.,4.));
 for(var baseSample=0u;baseSample<lampCount;baseSample+=4u){
  let d0=lampMaskDelta(ray,ax,ay,tube,seed,baseSample);
  let d1=lampMaskDelta(ray,ax,ay,tube,seed,baseSample+1u);
  let d2=lampMaskDelta(ray,ax,ay,tube,seed,baseSample+2u);
  let d3=lampMaskDelta(ray,ax,ay,tube,seed,baseSample+3u);
  var pending=15u;
  if(cover.valid!=2u){
   pending=select(0u,1u,grOne(cover,d0)) | select(0u,2u,grOne(cover,d1))
          |select(0u,4u,grOne(cover,d2)) | select(0u,8u,grOne(cover,d3));
  }
  var cursor=0u;
  while(pending!=0u){
   let bit=firstTrailingBit(pending);
   pending&=pending-1u;
   sum+=f32(bit-cursor);
   cursor=bit+1u;
   let delta=select(select(d0,d1,bit==1u),select(d2,d3,bit==3u),bit>=2u);
"#;

// A rejected sample adds exactly one. Every partial sum is an integer
// in [0,24], so adding a run of successive misses is exact in f32.
const ADVANCE: &str = r#"
  }
  sum+=f32(4u-cursor);
 }
 "#;
