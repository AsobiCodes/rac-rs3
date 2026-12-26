fn disc_face(i:VOut,raw:vec3f,power:f32)->FxOut {
    let v = i.uv-vec2f(0.46,0.51);
    let tangent = vec2f(v.x,-v.y);
    let lead = max(0.,dot(tangent,i.fb.xy)/max(0.00001,length(tangent)*length(i.fb.xy)));
    let art = raw*vec3f(1.26,1.09,1.01);
    let hot = smoothstep(0.24,0.84,raw.r);
    let rim = painted_dye(art,i.col.rgb);
    let metal = art*0.52;
    let edge = mix(metal,rim,hot)*(1.+0.65*lead*lead*hot);
    return painted_light(edge*power);
}
