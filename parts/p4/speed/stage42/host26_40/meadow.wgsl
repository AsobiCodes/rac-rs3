// The material label describes the sheet. Moss goes only on the dyed part
// of a mixed stone/leaf sheet. Explicit planting masks keep full control.
fn bladeFraction(code:u32,kind:u32,mask:f32,c:vec3f)->f32{
 if (code!=13u || kind!=18u || (mask!=0. && (mask> -96. || mask< -98.))){return 1.;}
 let amount=(c.g-.89*c.b-.11*c.r)/max(.04,c.g+.31*c.r);
 return smoothstep(.042,.323,amount);
}
