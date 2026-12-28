//! Keep the same depth taps and accumulation order without a private
//! dynamically indexed array in the two lighting stages.
pub(super) fn adapt(text:&mut String) {
    if super::programs::geology::tuned("sun_samples",0.)<=0.5 {return;}
    if let Some(start)=text.find("fn sunEdge(")
        && let Some(n)=text[start..].find("\n}")
    {
        let surface=&text[start..start+n+2];
        if surface.trim()==include_str!("../sun_edge.wgsl").split_once("fn sunEdge(")
            .map(|(_,s)|format!("fn sunEdge({}",s.trim_end())).unwrap_or_default()
        {
            text.replace_range(start..start+n+2,&edge());
        }
    }
    const NEEDLE:&str=" for(var i=0u;i<8u;i++){\n  let step=array<vec2i,8>(";
    let Some(a)=text.find(NEEDLE) else{return;};
    let Some(n)=text[a..].find("\n }") else{return;};
    let body=&text[a..a+n+3];
    let Some((coords,taps))=body[NEEDLE.len()..].split_once(")[i];") else{return;};
    let points:Vec<_>=coords.split("vec2i(").skip(1).map(|p|p.trim_end_matches(',')).collect();
    if points.len()!=8 || !points.iter().all(|p|p.ends_with(')')) {return;}
    let mut expanded=String::new();
    for xy in points {
        expanded+=&format!(" {{let step=vec2i({xy};{taps}\n");
    }
    text.replace_range(a..a+n+3,&expanded);
}

fn edge()->String {
    let mut out=String::from(r#"fn sunEdge(p:vec2i,z:f32,d:vec3f,g:vec4u)->vec4f{
 let own=textureLoad(sun,p,0);
 if(cam.space[4].w<.5){return own;}
 var spread=0.;
"#);
    let mut filter=String::new();
    for i in [0,1,2,3,5,6,7,8] {
        let (x,y)=(i%3-1,i/3-1);
        out+=&format!(" let q{i}=clamp(p+vec2i({x},{y}),vec2i(0),vec2i(wh)-1);\n");
        out+=&format!(" let N{i}=textureLoad(sun,q{i},0).x; spread=max(spread,abs(N{i}-own.x));\n");
        filter+=&format!(r#"
 if(!(abs(dot(face,dir(q{i}))*dist(q{i})-plane)>reach ||
      dot(face,unpack4x8snorm(textureLoad(gb,q{i},0).y).xyz)<.7)){{sum+=N{i};count+=1.;}}"#);
    }
    out+=r#" if(spread<.02){return own;}
 let face=normalize(unpack4x8snorm(g.y).xyz+vec3f(0.,0.,.0001));
 let plane=dot(face,d)*z;let reach=.012+.0015*z;
 var sum=own.x;var count=1.;"#;
    out+=&filter;
    out+="\n return vec4f(sum/count,own.yzw);\n}";
    out
}
