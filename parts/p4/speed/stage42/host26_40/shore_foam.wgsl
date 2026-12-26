// Way along the water from a point to the nearest rock or bank, metres, at most BANK_FAR: eight directions of the picture's depth are
// asked where the ground comes out of the water. Not the depth under the point: that jumps at the outline of a rock under water, and
// foam or colour made from it ends there in a hard polygon. Past the edge of the picture the depth under the point has to do.
const BANK_FAR:f32=3.5;
// 1 = ground stands in front of the water plane there, 0 = water, -1 = outside the picture.
fn bankAt(q:vec3f)->f32{
    let rel=q-cam.eye.xyz;
    let z=dot(rel,cam.f.xyz);
    if(z<.1){return -1.;}
    let at=vec2f(dot(rel,cam.r.xyz)/cam.r.w,-dot(rel,cam.u.xyz)/cam.u.w)/z*.5+.5;
    if(any(at<vec2f(0.)) || any(at>=vec2f(1.))){return -1.;}
    let old=textureLoad(depth,vec2i(at*vec2f(textureDimensions(depth))),0);
    if(old<=0.){return 0.;}
    let bed=cam.params[7].w/max(.0000001,old-cam.params[10].w);
    return select(0.,1.,bed<z && bed>z-2.5);
}
fn bankDistance(p:vec3f,column:f32,wide:f32)->f32{
    var best=BANK_FAR;
    if(wide>.7){return best;}
    let far=array<f32,4>(.22,.65,1.6,BANK_FAR);
    for(var k=0u;k<8u;k++){
        let a=.3927*(2.*f32(k)+.35);
        let go=vec3f(cos(a),sin(a),0.);
        var lo=0.;
        for(var i=0u;i<4u;i++){
            if(lo>=best){break;}
            var hi=far[i];
            let there=bankAt(p+go*hi);
            if(there<0.){best=min(best,max(hi,column*1.5));break;}
            if(there>0.){
                for(var j=0u;j<4u;j++){let mid=.5*(lo+hi);if(bankAt(p+go*mid)>0.){hi=mid;}else{lo=mid;}}
                best=min(best,.5*(lo+hi));
                break;
            }
            lo=hi;
        }
    }
    return best;
}
// Foam where any water meets the ground or a rock, 0..1. bank = way to the shore (`bankDistance`), reach = how far it runs out,
// both in metres. It runs in and out at its own time every few metres; the lace of the pictures is a threshold, so the band
// has a torn edge, holes and threads, a crowded lip while it comes in, single threads where it has run back. Close up: the bubbles of
// the wakes (`hwBubbles`, hero_water.wgsl).
fn shoreFoam(p:vec2f,t:f32,bank:f32,reach:f32,near:f32,wide:f32,dir:vec2f)->f32{
    if(bank>reach*2.4 || wide>2.5 || textureNumLayers(FINE_MAP)<9u){return 0.;}
    let across=vec2f(-dir.y,dir.x)*near;
    let along=dir*wide;
    let slow=textureSampleLevel(FINE_MAP,FINE_WRAP,vec2f(dot(p,vec2f(.6,.8)),dot(p,vec2f(-.8,.6)))*.021+vec2f(t*.003,0.),7,5.1).w;
    let turn=t*.95+26.*slow+.23*p.x;
    let run=.5+.5*sin(turn);
    let q=p+.16*vec2f(sin(turn),cos(turn));
    let a=waterTap(7,q,vec2f(.819,.574),.071,t*vec2f(.004,-.003),across,along).w;
    let e=reach*(.3+.7*run)*(.35+2.6*slow)*(.72+1.1*a);
    let x=bank/max(e,.001);
    let front=(x-.82)*7.7;
    let lip=select(0.,.3*exp(-front*front)*run,x<1.12);
    let left=.34*saturate(1.-bank/(reach*1.5))*(1.-run);
    let dens=saturate(max(.82*pow(saturate(1.-x),.8)+lip,left));
    if(dens<.004){return 0.;}
    let b=waterTap(7,q,vec2f(-.42,.907),.263,t*vec2f(-.011,.008),across,along).w;
    let sharp=1.-smoothstep(.012,.045,wide);
    var c=.25;
    if(sharp>0.){c=waterTap(7,q,vec2f(.17,.985),.83,t*vec2f(.021,.013),across,along).w;}
    let lace=.62*(a+b)+.42*c*sharp+.1;
    let edge=mix(1.02,.3,dens);
    let soft=mix(.18,.5,smoothstep(.08,.5,wide));
    let body=smoothstep(edge-.3*soft,edge+soft,lace)*smoothstep(0.,.06,dens);
    let close=1.-smoothstep(.004,.016,near);
    var cover=body*mix(.74+.34*b,.6+.4*c,close);
    if(close>0. && body>.01){
        let w=vec2f(q.x*.921-q.y*.389,q.x*.389+q.y*.921);
        var one=max(hwBubbles(w,17.,body*.1,near,0u),hwBubbles(w.yx+vec2f(3.7,.4),37.,body*.55,near,7u));
        one=max(one,.85*hwBubbles(q,71.,min(1.,body*1.2),near,13u));
        cover+=.32*one*close*smoothstep(0.,.25,body);
    }
    return saturate(max(cover,.13*dens));
}
