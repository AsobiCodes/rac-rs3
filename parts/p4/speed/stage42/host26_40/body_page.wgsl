// [P85 BODY-MAT] Style 50: a detailed body's page place with a companion page (body_page.rs). info.w = -(8192 + layer of the companion).
// R roughness, G metal, B glow, A relief; the bank view decodes sRGB, castCodes gives the file's numbers back. Alpha is linear.
fn bodyPage(raw:vec3f,tint:vec3f,uv:vec2f,lod:f32,packed:f32)->ActorCoat{
 let t=textureSampleLevel(med,linear,uv,i32(-packed)-8192,max(0.,lod+9.-f32(8u-textureNumLevels(med))));
 let p=castCodes(t.rgb);
 let codes=castCodes(raw);
 let ink=clamp(codes*mix(vec3f(1.),min(tint,vec3f(1.38)),.43),vec3f(0.),vec3f(1.09));
 let rough=clamp(p.r,.09,1.);
 let coat=.9*(1.-rough)*(1.-rough)*(1.-.5*p.g);
 var a=ActorCoat(ink*ink*(.79+.21*ink),vec4f(rough,p.g,coat,max(p.g,coat)),vec3f(0.),1.,0.);
 a.ao=clamp(1.+(t.a*127.5-64.)*.0056,.64,1.);
 let lamp=saturate(codes);
 a.glow=lamp*lamp*(.79+.21*lamp)*4.*p.b*p.b;
 return a;
}
