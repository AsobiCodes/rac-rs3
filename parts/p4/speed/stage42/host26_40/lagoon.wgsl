// Negative radius denotes a shared exterior around an entire room. This
// intersects the envelope for scattering only. The physical glass triangles
// and the main scene depth decide final visibility.
fn lagoonEntry(d:vec3f)->vec2f {
    let a=lensView[5];let o=lensView[1].xyz;
    let r=max(.25,-a.x+a.y*o.z);
    let s=a.y*d.z;
    let u=dot(d.xy,d.xy)-s*s;
    let b=dot(o.xy,d.xy)-r*s;
    let c=dot(o.xy,o.xy)-r*r;
    let disc=b*b-u*c;
    var wall=40.;
    if(disc>=0. && abs(u)>.00001){
        let t=(-b+sqrt(disc))/u;
        if(t>0.){wall=t;}
    }
    var floorZ=40.;
    if(a.y>.01 && d.z<-.001){floorZ=max(0.,(a.z-o.z)/d.z);}
    return vec2f(clamp(min(floorZ,wall),0.,40.),select(0.,1.,floorZ<wall));
}
fn lagoonGlass(pos:vec3f,d:vec3f)->vec3f {
    let floorPane=lagoonEntry(d).y>.5;
    let n=normalize(vec3f(normalize(pos.xy+vec2f(.00001)),-lensView[5].y));
    return select(n,vec3f(0.,0.,1.),floorPane);
}
fn lagoonChart(p:vec3f)->vec2f {
    // Radial chart with continuous world-locked wet streaks at the joins.
    return vec2f(p.x+.69*p.y,p.z+.22*p.y-.27*p.x);
}
