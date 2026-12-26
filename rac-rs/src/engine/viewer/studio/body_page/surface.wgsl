// [P85 BODY-MAT] Page places of a body with a companion page (body_page.rs): x 44 to 45, y 0 to .5. The texture is twice as high as wide, the
// upper half the colour, the lower half R roughness, G metal, B glow, A relief (twice the file's byte, 64 = the surface). Any other place
// never gets here.
fn bp_on(uv:vec2f)->bool {return uv.x>43.99 && uv.x<45.01 && uv.y>-.01 && uv.y<.51;}
fn bp_surface(i:VOut,raw:vec3f,n:vec3f,actor:f32)->StMat {
    let du=st_du;
    let dv=st_dv;
    let full=vec2f(1.,2.);
    let size=vec2f(textureDimensions(tex));
    let lod=clamp(st_lod(du*full,dv*full)+log2(max(.05,size.x/512.)),.0,6.);
    let at=i.uv+vec2f(.0,.5);
    let p=textureSampleLevel(tex, samp, at,lod);
    let tint=clamp(i.c.rgb,vec3f(.0),vec3f(1.38));
    let dye=mix(vec3f(1.),tint,select(.43,.88,i.l.w< -3.5));
    let base=st_decode(clamp(raw*dye,vec3f(0.),vec3f(1.09)));
    var normal=n;
    let near=1.-smoothstep(.005,.018,max(length(du*full),length(dv*full)));
    if(near>.0){
        let d=1./size;
        let a=textureSampleLevel(tex, samp, at-vec2f(d.x,.0),lod).a;
        let b=textureSampleLevel(tex, samp, at+vec2f(d.x,.0),lod).a;
        let c=textureSampleLevel(tex, samp, at-vec2f(.0,d.y),lod).a;
        let e=textureSampleLevel(tex, samp, at+vec2f(.0,d.y),lod).a;
        // 127.5/31.5 texels of height from 0 to 1, over a distance of two texels.
        let slope=clamp(vec2f(a-b,c-e)*2.024,vec2f(-.9),vec2f(.9))*near;
        if(any(abs(slope)>vec2f(.004))){normal=st_bump(n,du*full,dv*full,slope);}
    }
    var m=st_default(base,normal);
    m.actor=actor;
    m.rough=clamp(p.r,.09,1.);
    m.metallic=p.g;
    m.coat=.9*(1.-m.rough)*(1.-m.rough)*(1.-.5*p.g);
    m.ao=clamp(1.+(p.a*127.5-64.)*.0056,.64,1.);
    // Not multiplied by the game's tint: a lamp keeps its own colour.
    m.emit=st_decode(clamp(raw,vec3f(0.),vec3f(1.)))*4.*p.b*p.b;
    return m;
}
