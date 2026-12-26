//! A closed body of glass (the engine's coverage/shell.rs marks its page with -9): one deep colour, the picture's own mean; the soft
//! highlight of the game's gloss layer, which lies where the mirrored view looks up; faint rings around the body's short axis; a pale rim;
//! a little of the room in the mirror. Its texture place is no place in a picture but the place across that axis (coverage/round.rs).
const EDITS:[(&str,&str);4]=[
 ("fn surface(slot:u32,uv:vec2f,g:vec4u)->vec4f{\n let pg=pages[slot];"," if(pg.info.w==-9.){return vec4f(samplePage(slot,vec2f(.5),1.).rgb,pg.info.z);}"),
 ("var n=normal(g,d);let uv=unpack2x16unorm(g.x);\n let slot=g.w&4095u;"," let glassy=!actors && pages[slot].info.w==-9.;if(glassy){n=glassNormal(p,slot,d);}let glassN=n;"),
 ("var tex=vec4f(1.,1.,1.,3.);","if(glassy){n=glassN;cavity=1.;}"),
 ("var mirrorGain=select(0.,weight,m.w>.12&&kind!=7u);","if(glassy){color=glassBody(color,tex.rgb,uv*2.-1.,glassN,v);mirrorGain=.01+.12*pow(1.-nv,4.);}"),
];
const FUNCTIONS:&str="
// The stored normal has 8 bits a part: its steps would show in the highlight. The mean over a few pixels has none.
fn glassNormal(p:vec2i,slot:u32,d:vec3f)->vec3f{
 var s=vec3f(0.);
 for(var y=-2;y<=2;y++){for(var x=-2;x<=2;x++){
  let g=textureLoad(gb,p+vec2i(x,y)*2,0);
  if((g.w&4095u)==slot){s+=normalize(unpack4x8snorm(g.y).xyz+vec3f(0.,0.,.0001))*(3.-.5*f32(abs(x)+abs(y)));}
 }}
 let n=normalize(s+vec3f(0.,0.,.0001));return select(n,-n,dot(n,d)>0.);
}
fn glassBody(lit:vec3f,ink:vec3f,at:vec2f,n:vec3f,v:vec3f)->vec3f{
 let level=dot(lit,vec3f(.238,.687,.075));
 let hue=ink/max(.001,max(ink.r,max(ink.g,ink.b)));
 let nv=saturate(dot(n,v));
 // Deep towards the lower edge, paler where the sky stands on it.
 let top=smoothstep(.2,1.,n.z);
 let deep=mix(pow(hue,vec3f(5.,5.,8.)),pow(hue,vec3f(1.9,1.9,3.4))*.62,.35*top);
 var c=deep*(.13+.66*level)+.015*lit;
 let far=length(at);
 let ring=smoothstep(.55,1.,cos(far*41.+1.4*sin(far*9.)))*smoothstep(.05,.2,far)*(1.-smoothstep(.8,.97,far));
 c=mix(c,c*vec3f(1.12,.8,.86),.34*ring);
 // The game lays its gloss picture by the normal as the eye sees it: the light stands at the upper left from every side.
 let seen=vec2f(dot(n,normalize(cam.r.xyz)),dot(n,normalize(cam.u.xyz)))-vec2f(-.32,.66);
 let along=vec2f(.90*seen.x-.44*seen.y,.44*seen.x+.90*seen.y);
 let q=along*vec2f(4.6,select(6.2,3.7,along.y<0.));
 let gloss=.8*exp(-dot(q,q))+.045*exp(-.22*dot(q,q));
 c+=vec3f(.80,1.,.70)*gloss*(1.-.22*ring);
 let edge=pow(1.-nv,3.);
 return c+edge*mix(deep,vec3f(.6,1.,.7),.4)*(.03+.14*level);
}
";
pub(super) fn surface(code:&mut String){
    for (at,add) in EDITS {
        let Some(k)=code.find(at) else {eprintln!("winner: this light program has no place for the body of glass: {at}");continue};
        code.insert_str(k+at.len(),add);
    }
    code.push_str(FUNCTIONS);
}
