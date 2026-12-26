// Convex host openings, clipped in homogeneous space against the main reverse D32F.
@group(0) @binding(0) var portal:texture_2d<f32>;
@vertex fn opening(@location(0) clip:vec4f)->@builtin(position) vec4f{return clip;}
@fragment fn pane(@builtin(position) pixel:vec4f)->@location(0) vec4f{
 let x=textureLoad(portal,vec2i(pixel.xy),0).rgb;
 return vec4f(x*x,1.);
}