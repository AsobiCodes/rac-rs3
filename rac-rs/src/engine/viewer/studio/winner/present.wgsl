// The two passes use opposite depth directions with identical
// finite near and far values. Keep the existing sky at uncovered pixels.
@group(0) @binding(0) var colour:texture_2d<f32>;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<uniform> transfer:array<vec4f,8>;
struct Corner { @builtin(position) p:vec4f, @location(0) @interpolate(flat) shift:vec2f }
// The regular passes rebuild clip z from w (viewer.rs world_clip): z = a w + k. Some hundred metres from the origin the rounding of the
// matrix moves k by up to 4e-5 of .03125, another amount for every camera pose: their whole world lies up to 2 cm nearer or farther (at
// 20 m) than the depth calculated here, so panes and water close to an opaque surface came and went with single pictures. The same
// k and a are formed here, by the same terms, and the merged depth takes the difference to the exact ones.
@vertex fn vertex(@builtin(vertex_index) n:u32)->Corner {
    let zr=transfer[5];
    let wr=transfer[6];
    let a=dot(zr.xyz,wr.xyz)/dot(wr.xyz,wr.xyz);
    let k=zr.w-a*wr.w;
    var shift=vec2f(a-transfer[7].x,k-transfer[7].y);
    if(!(abs(shift.x)<1.e-5 && abs(shift.y)<1.e-3)){shift=vec2f(0.);}
    return Corner(vec4f(f32(n&1u)*4.-1.,f32(n&2u)*2.-1.,0.,1.),shift);
}
// transfer[7] = exact a and k of this pass, then near / (far - near): reverse depth + that = -k / w.
fn regular(inverse:f32,shift:vec2f)->f32 {
    let exact=inverse-shift.x+shift.y*(inverse+transfer[7].z)/transfer[7].y;
    // What is left is the last bit of the vertex transform, another one for every pose: a pane that lies ON an opaque face (door lenses)
    // won or lost as a whole from one picture to the next. The opaque surface gives way by half a millimetre per metre of distance.
    return 1.-exact*(1.-5.e-4);
}
struct Out { @location(0) rgb:vec4f, @builtin(frag_depth) z:f32 }
// The ordinary scene buffer stores gamma-encoded values after the
// highlight shoulder. The single display grade runs later, after blends.
fn scene_target(light:vec3f)->vec3f{
    let x=max(light,vec3f(0.));
    let compressed=min(x,vec3f(.316))+.684*(1.-exp(-max(x-.316,vec3f(0.))/.684));
    let peak=max(.001,max(x.x,max(x.y,x.z)));
    let desat=compressed*(.88+.12*x/peak);
    return pow(mix(compressed,desat,smoothstep(.35,2.4,peak)),vec3f(1./2.2));
}
fn response(c:vec3f,z:f32)->vec3f{
    let gain=transfer[1];
    let shadow=transfer[2];
    let lamp=transfer[3];
    let fog=transfer[4];
    let luma=vec3f(.2126,.7152,.0722);
    let light=max(.00001,dot(c,luma));
    let t=smoothstep(.15,.80,light);
    let base=c*gain.rgb*pow(light/.18,gain.w-1.)+shadow.rgb*(1.-smoothstep(.0,.24,light));
    let colour=mix(vec3f(dot(base,luma)),base,mix(shadow.w,lamp.w,t))*mix(vec3f(1.),lamp.rgb,t);
    let distance=.03125/max(.000001,z);
    return mix(colour,fog.rgb,1.-exp(-fog.w*max(0.,distance-3.)));
}
fn pixel(p:vec4f)->vec2i { return vec2i(p.xy*transfer[0].yw); }
// In two draws prime hides the shells and resolve restores colour after
// clouds. In one draw resolve also keeps covered depth below the sky.
@fragment fn prime(v:Corner)->Out{
    let z=textureLoad(depth,pixel(v.p),0);
    if(!(z>0. && z<=1.)){discard;}
    return Out(vec4f(0.),clamp(regular(z,v.shift),0.,1.));
}
@fragment fn resolve(v:Corner)->Out{
    let xy=pixel(v.p);
    let inverse=textureLoad(depth,xy,0);
    if(inverse<=0.){discard;}
    let z=1.-inverse;
    if(z<0. || z>1.){discard;}
    let sampleColour=textureLoad(colour,xy,0);
    var c=sampleColour.rgb;
    if(transfer[0].x>0.){
        // dv_stands already includes Studio exposure and the full optical path.
        // Ordinary receivers still need their own map response. Apply one shoulder.
        let receiver=sampleColour.a;
        if(receiver>0.){
            let mapped=response(c,inverse);
            c=select(mix(c,mapped,receiver),mapped,receiver>=1.);
        }
        c=scene_target(c);
    }
    if(transfer[0].z>0.){c=select(c/12.92,pow((c+.055)/1.055,vec3f(2.4)),c>vec3f(.04045));}
    return Out(vec4f(c,1.),clamp(regular(inverse,v.shift),0.,transfer[7].w));
}
