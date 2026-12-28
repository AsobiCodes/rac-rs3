//! Same atlas, same advected samples and ordered front-to-back extinction.
//! The pair variant makes the two distortion addresses independent before
//! the dependent flow reads. Skip only a zero contribution, never a step
//! based on its colour or a second, looser transmittance threshold.

mod quad;
pub(super) use quad::entries;

fn exact(s: &str, name: &str, wanted: u64) -> bool {
    let Some(a) = s.find(name) else { return false; };
    let Some(b) = s[a..].find("\n}") else { return false; };
    s[a..a+b+2].bytes().fold(0xcbf29ce484222325u64,
        |v,c| (v ^ u64::from(c)).wrapping_mul(0x100000001b3)) == wanted
}

pub(super) fn adapt(text: String) -> String {
    let mode = crate::devtune::f32("ember_skip",0.);
    let share = crate::devtune::f32("fx_quad", 0.) > 0.5 && crate::viewer::flitquad::on();
    if (!share && mode <= 0.5) || std::env::var_os("RAC_WGSL_DIR").is_some() { return text; }
    let mut s = text.replace("\r\n","\n");
    for (name, hash) in [
        ("fn pm_page(",0x6bd6e3b69b078be7u64), ("fn pm_slice(",0x29e485d83ff811b9),
        ("fn pm_flow(",0x6f5796c55d375cfc), ("fn pm_furnace(",0x87c840d0684d6c89),
        ("fn pm_firewalk(",0xa96d3ab10f463da0), ("fn pm_coal(",0x49c23ba54a7a4e48),
    ] {
        if !exact(&s,name,hash) { return text; }
    }
    if share {
        if let Some(adapted) = quad::rays(&s) { return adapted; }
        if mode <= 0.5 { return text; }
    }
    let a = s.find("fn pm_firewalk(").unwrap();
    let b = a + s[a..].find("\n}").unwrap() + 2;
    let walk = &s[a..b];
    let Some((head,_))=walk.split_once("    for(var h=0u;h<steps;h++){") else { return text; };
    let new = if mode >= 1.5 {
        // Both candidate positions use the exact f32(h) arithmetic. Stop
        // before consuming the second sample if the first exhausted the ray.
        format!("{head}{PAIRED}")
    } else {
        walk.replace("let heat=clamp(gas.y", "if (a == 0.) { continue; }\n        let heat=clamp(gas.y")
    };
    s.replace_range(a..b,&new);
    let a = s.find("fn pm_coal(").unwrap();
    let b = a + s[a..].find("\n}").unwrap() + 2;
    let body = s[a..b].replace(
        "let cloud=pm_flow(vec3f(p.xy,p.z*.876),tick,level);\n        let edge=1.-smoothstep(.69,.98,dot(p,p));",
        "let edge=1.-smoothstep(.69,.98,dot(p,p));\n        if (edge == 0.) { continue; }\n        let cloud=pm_flow(vec3f(p.xy,p.z*.876),tick,level);")
        .replace("let heat=clamp(cloud.y", "if (tau == 0.) { continue; }\n        let heat=clamp(cloud.y");
    s.replace_range(a..b,&body);
    eprintln!("studio: exact ember samples, paired={}", mode >= 1.5);
    s
}

const PAIRED: &str = r#"    for (var h=0u;h<steps;h+=2u){
        let second=h+1u<steps;
        let p=start+axis*(stepLen*(f32(h)+.5)-s);
        let q=start+axis*(stepLen*(f32(min(h+1u,steps-1u))+.5)-s);
        let advect=vec3f(.377,.278,-.573)*age;
        let distortA=pm_turn(p*2.39,vec2f(.8,.6))+advect;
        let distortB=pm_turn(q*2.39,vec2f(.8,.6))+advect;
        let wrapA=1.-abs(fract(distortA*.25+.25)*4.-2.);
        let wrapB=1.-abs(fract(distortB*.25+.25)*4.-2.);
        let fineA=pm_slice(.845*wrapA,16,level);
        var fineB=vec4f(.0);
        if(second){fineB=pm_slice(.845*wrapB,16,level);}
        let base=vec3f(.478,.392,.37);
        let gasA=pm_flow(p+.074*(vec3f(fineA.a,fineA.z,fineA.r)-base),tick,level);
        var gasB=vec4f(.0);
        if(second){gasB=pm_flow(q+.074*(vec3f(fineB.a,fineB.z,fineB.r)-base),tick,level);}
        for (var j=0u;j<2u;j++){
            if(j==1u && !second){break;}
            let point=select(p,q,j==1u);
            let fine=select(fineA,fineB,j==1u);
            let gas=select(gasA,gasB,j==1u);
            let edge=1.-smoothstep(.77,1.001,dot(point,point));
            let motes=gas.w-.49+.41*(fine.w-.476);
            let smoke=gas.x*edge*clamp(.895+1.38*motes,.13,1.8);
            let tau=smoke*stepLen*6.67;
            let a=1.-exp2(-tau);
            if(a==0.){continue;}
            let heat=clamp(gas.y*(1.021+.211*age)+.513*motes+.18*(fine.y-.198),.0,1.19);
            let thermal=pm_furnace(heat,gas.w,gas.z);
            fire+=trans*a*thermal;
            trans*=1.-a;
            if(trans<.018){return fire;}
        }
    }
    return fire;
}"#;
