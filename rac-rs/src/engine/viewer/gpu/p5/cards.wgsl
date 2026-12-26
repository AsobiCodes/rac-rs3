// Raw display-referred bakes. Do not light them again. Interpolate opacity
// and premultiplied colour inside each tile, never bleed the neighbour.
struct CardCamera { view_proj: mat4x4f }
@group(0) @binding(0) var<uniform> camera:CardCamera;
@group(1) @binding(0) var atlas:texture_2d<f32>;
struct CardOut {
    @builtin(position) pos:vec4f,
    @location(0) uv:vec2f,
    @location(1) @interpolate(flat) a:vec4f,
    @location(2) @interpolate(flat) b:vec4f,
    @location(3) @interpolate(flat) c:vec4f,
    @location(4) @interpolate(flat) tiles:vec3f,
    @location(5) @interpolate(flat) weights:vec3f,
    @location(6) @interpolate(flat) gain:vec3f,
};
@vertex fn card_vs(@builtin(vertex_index) n:u32,
    @location(0) origin:vec4f,@location(1) x:vec4f,@location(2) y:vec4f,
    @location(3) a:vec4f,@location(4) b:vec4f,@location(5) c:vec4f,
    @location(6) tiles:vec4f,@location(7) weights:vec4f,@location(8) gain:vec4f)->CardOut {
    let v=array<vec2f,6>(vec2f(-.5,-.5),vec2f(.5,-.5),vec2f(-.5,.5),vec2f(-.5,.5),vec2f(.5,-.5),vec2f(.5,.5));
    let uv=v[n];
    let p=origin.xyz+uv.x*x.xyz+uv.y*y.xyz;
    return CardOut(world_clip(camera.view_proj,p),uv,a,b,c,tiles.xyz,weights.xyz,gain.xyz);
}
fn card_pixel(base:vec2i,p:vec2i)->vec4f {
    if(any(p<vec2i(0)) || any(p>=vec2i(48))){return vec4f(0.);}
    let rgba=textureLoad(atlas,base+p,0);
    return vec4f(rgba.rgb*rgba.a,rgba.a);
}
fn card_tile(q:vec2f,m:vec4f,tile:f32)->vec4f {
    let columns=i32(textureDimensions(atlas,0).x)/48;
    let base=vec2i(i32(tile)%columns,i32(tile)/columns)*48;
    let uv=vec2f(dot(m.xy,q),-dot(m.zw,q))+.5;
    let p=uv*48.-.5;
    let k=vec2i(floor(p));
    let f=fract(p);
    let lo=mix(card_pixel(base,k),card_pixel(base,k+vec2i(1,0)),f.x);
    let hi=mix(card_pixel(base,k+vec2i(0,1)),card_pixel(base,k+vec2i(1)),f.x);
    return mix(lo,hi,f.y);
}
@fragment fn card_fs(i:CardOut)->@location(0) vec4f {
    let a=card_tile(i.uv,i.a,i.tiles.x)*i.weights.x;
    let b=card_tile(i.uv,i.b,i.tiles.y)*i.weights.y;
    let c=card_tile(i.uv,i.c,i.tiles.z)*i.weights.z;
    let col=a+b+c;
    let k=vec2u(i.pos.xy)&vec2u(3u);
    let pattern=array<u32,16>(0u,8u,2u,10u,12u,4u,14u,6u,3u,11u,1u,9u,15u,7u,13u,5u);
    if(col.a<(f32(pattern[k.x+4u*k.y])+.5)/16.){discard;}
    return vec4f(min(vec3f(1.),i.gain*col.rgb/col.a),1.);
}
