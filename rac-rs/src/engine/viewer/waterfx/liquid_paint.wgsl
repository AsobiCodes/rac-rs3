// Wind streaks, small crossing swells and a shorter train that breaks up
// on the long waves. All frequencies are in world units. The footprint
// rolls each train to its mean before the camera can undersample it.
struct LiqFilm {
    tilt:vec2f,
    light:f32,
    rim:f32,
}
fn liq_film(x:vec2f,t:f32,fp:f32)->LiqFilm {
    let wind=vec2f(.884,.467);
    let crosswind=vec2f(-wind.y,wind.x);
    let q=vec2f(dot(x,wind),dot(x,crosswind));
    let a=q.x*1.52+q.y*.38-t*1.58;
    let b=q.y*2.9-q.x*.62+t*2.17+sin(a)*.56;
    let high=1.-smoothstep(.033,.17,fp);
    let mid=1.-smoothstep(.14,.57,fp);
    let coarse=1.-smoothstep(.38,1.16,fp);
    let sa=sin(a)*coarse;
    let sb=sin(b)*mid;
    let sheet=cos(q.y*.64+t*.47+sa*1.21);
    let ripplePhase=q.x*9.41+sb*2.36+sheet*1.24-t*4.44;
    let comb=cos(ripplePhase)*high;
    let crest=smoothstep(.57,1.03,sa+.31*sb);
    let foam=crest*smoothstep(.26,.9,comb)*high;
    let dx=.022*cos(a)*coarse+.012*comb*(.55+.45*crest);
    let dy=.016*cos(b)*mid+.009*comb*sheet;
    return LiqFilm(wind*dx+crosswind*dy, .065*sa+.037*sb+.044*comb,foam);
}

// A basalt seam travels with the broad flow, while orange pools
// recirculate between plates. The shore glow and bubbles run afterwards.
fn liq_basalt(p:vec2f,t:f32,fp:f32)->vec3f {
    let q=(p-LAVA_FLOW*t)*vec2f(.83,.58);
    let a=lnoise_d(q*.59+vec2f(.13*t,.0));
    let b=lnoise_d(q*1.64+vec2f(a.x*1.36,-.16*t));
    let band=abs(a.x*.6+b.x*.4-.516);
    let k=1.-smoothstep(.10,.51,fp);
    let bright=k*(1.-smoothstep(.012,.065+.31*fp,band));
    return vec3f(.046*k*(a.yz+b.yz*.4),bright);
}

// A viscous surface with soft, drifting boundaries round the floating
// films. A different flow scale from the bubbles keeps both readable.
fn liq_slick(p:vec2f,t:f32,fp:f32)->vec3f {
    let q=(p-SLUDGE_FLOW*t*.49)*vec2f(.21,.36);
    let film=lnoise_d(q+vec2f(.49*sin(q.y*.71+t*.17),.25*cos(q.x*1.4-t*.21)));
    let edge=abs(film.x-.61);
    let k=1.-smoothstep(.23,1.,fp);
    return vec3f(film.yz*.067*k,k*(1.-smoothstep(.016,.052+.08*fp,edge)));
}

// Polished molten metal has a slowly folded skin. The plasma instead
// lights moving filaments, with a much fainter reflected room underneath.
fn liq_hot_skin(p:vec3f,view:vec3f,fp:f32,base:vec3f,n:vec3f,metal:bool)->vec3f {
    let time=w.eye.w*select(.97,.24,metal);
    let q=p.xy*select(vec2f(.87,.64),vec2f(.33,.51),metal);
    let fold=lnoise_d(q+vec2f(.43*sin(q.y+time),-.27*time));
    let ripplePhase=sin(q.x*3.23+q.y*.87+4.82*fold.x+time*1.82);
    let fine=1.-smoothstep(.075,.43,fp);
    let seam=1.-smoothstep(.012,.14+.37*fp,abs(ripplePhase));
    let tilt=fold.yz*(.043*fine);
    let normal=normalize(n+vec3f(tilt,0.));
    let ndv=clamp(dot(view,normal),0.,1.);
    let r=reflect(-view,normal);
    let dir=normalize(vec3f(r.xy,max(r.z,.04)));
    let rt=liq_trace(p+vec3f(0.,0.,.024),dir,select(.24,.145,metal));
    let bounce=mix(env(dir,base),rt.rgb,rt.a);
    let fres=select(.058,.17,metal)+select(.17,.33,metal)*pow(1.-ndv,5.);
    let tint=base/max(.045,luma(base));
    let glow=base*(1.+fine*(select(.24,.12,metal)*seam+.065*ripplePhase));
    return glow*(1.-.4*fres)+fres*bounce*mix(vec3f(1.),min(tint,vec3f(1.7)),.42);
}
