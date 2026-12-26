// Outcrops and the rock they grow from share a long-wavelength mineral
// tint. Glacial shelves and vent seams retain the strongest local variation.
fn stonePigment(source:vec3f,world:vec3f,n:vec3f)->vec3f{
    let sample=textureLoad(atlas,vec2i(0),i32(textureNumLayers(atlas))-3,9);
    let pigment=sample.rgb*sample.rgb*(.79+.21*sample.rgb);
    let ratio=clamp(dot(source,vec3f(.26,.65,.09))/max(.001,dot(pigment,vec3f(.26,.65,.09))),.21,2.1);
    let soft=mix(pigment,source,.19)*(.84+.19*sqrt(ratio));
    let up=smoothstep(.35,.94,n.z);
    let grain=stoneMap(world.xy*.0141+world.z*vec2f(-.009,.013),3,3.).z;
    let dust=mix(vec3f(.943,.975,1.04),vec3f(1.21,1.17,1.08),up);
    return mix(source,soft,sample.a)*dust*(.94+.16*grain);
}
