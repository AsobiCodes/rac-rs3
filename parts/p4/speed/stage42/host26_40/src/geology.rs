//! Material selection is per surface, including every authored distance tier.
//! Use the same lighting shader recipe at boot and during scene creation.

fn splice(text: &mut String, from: &str, to: &str) {
	let at = text.find(from).expect("geological surface shader anchor");
	text.replace_range(at..at + from.len(), to);
}

/// A number of RAC_TUNE for a shader text; the last one named counts, as in the engine's `devtune::f32`.
pub(crate) fn tuned(name: &str, default: f32) -> f32 {
	let list = std::env::var("RAC_TUNE").unwrap_or_default();
	list.split(',').filter_map(|kv| kv.split_once('=')).filter(|kv| kv.0.trim() == name).filter_map(|kv| kv.1.trim().parse().ok()).next_back().unwrap_or(default)
}

/// A transition tile must not show its far side at its edge, and a relief tile not its neighbour in the atlas. Both were kept from it by
/// holding the place of the picture a whole point away from the edge, by the long side of the point: seen flat over the ground that was a
/// smeared band 5 to 60 points wide along every joint. Here each single reading is held by half a texel of the size it reads, and a relief tile
/// runs on into its own other side. (For some hours it was read in a finer size close to its edge: from far away the leaves of a lawn stood
/// sharp there in a flat green field, straight lines along every joint, R&C3 maps 16 and 26.) RAC_TUNE edge_band=1: as it was.
fn edges(text: &mut String) {
	splice(text, "  c=.25*(samplePage(slot,uv-3.*d,lod)+samplePage(slot,uv-d,lod)+samplePage(slot,uv+d,lod)+samplePage(slot,uv+3.*d,lod)).rgb;",
		"  c=.25*(samplePage(slot,pageHold(slot,uv-3.*d,lod),lod)+samplePage(slot,pageHold(slot,uv-d,lod),lod)+samplePage(slot,pageHold(slot,uv+d,lod),lod)+samplePage(slot,pageHold(slot,uv+3.*d,lod),lod)).rgb;");
	// One text reads the middle first, the others only where the point is round.
	let one = if text.contains(" var c=samplePage(slot,uv,lod).rgb;") { (" var c=samplePage(slot,uv,lod).rgb;", " var c=samplePage(slot,pageHold(slot,uv,lod),lod).rgb;") }
		else { (" }else{c=samplePage(slot,uv,lod).rgb;}", " }else{c=samplePage(slot,pageHold(slot,uv,lod),lod).rgb;}") };
	splice(text, one.0, one.1);
	splice(text, r#" let rim=min(.375,.52*exp2(ceil(mip))/max(1.,tile.z*512.));
 let st=tile.xy+clamp(fract(uv),vec2f(rim),vec2f(1.-rim))*tile.z;
 return textureSampleLevel(atlas,linear,st,i32(tile.w),mip);"#, r#" let size=max(1.,tile.z*512.);let at=fract(uv);let edge=min(min(at.x,1.-at.x),min(at.y,1.-at.y));
 let m=clamp(mip,0.,min(f32(textureNumLevels(atlas))-1.,log2(size)));
 if(edge*size>=.52*exp2(ceil(m))){return textureSampleLevel(atlas,linear,tile.xy+at*tile.z,i32(tile.w),m);}
 let low=i32(floor(m));
 return mix(tileLevel(tile,at,low),tileLevel(tile,at,i32(ceil(m))),m-floor(m));"#);
	text.push_str(r#"
var<private> pageHeld:vec2<bool>;
// One size of a relief tile, read by hand: past its edge the tile begins again, whatever lies beside it in the atlas.
fn tileLevel(tile:vec4f,at:vec2f,level:i32)->vec4f{
 let n=max(1,i32(tile.z*512.)>>u32(level));let base=vec2i(round(tile.xy*f32(512>>u32(level))));
 let x=at*f32(n)-.5;let b=vec2i(floor(x))+n;let f=fract(x);
 let p=base+b%n;let q=base+(b+1)%n;let layer=i32(tile.w);
 return mix(mix(textureLoad(atlas,p,layer,level),textureLoad(atlas,vec2i(q.x,p.y),layer,level),f.x),
  mix(textureLoad(atlas,vec2i(p.x,q.y),layer,level),textureLoad(atlas,q,layer,level),f.x),f.y);
}
fn pageHold(slot:u32,uv:vec2f,lod:f32)->vec2f{
 if(!any(pageHeld)){return uv;}
 let bank=pages[slot].info.x;var side=select(select(1280.,512.,bank==1.),128.,bank==0.);
 if(fract(pages[slot].info.z)>0.){side=1280.;}
 let rim=min(.25,.52*exp2(ceil(max(0.,lod+log2(side))))/side);
 return select(uv,clamp(uv,vec2f(rim),vec2f(1.-rim)),pageHeld);
}
"#);
}

pub(super) fn surface(text: &mut String) {
	if text.contains("fn e28row(") || !text.contains("fn shade(") { return; }
	// Stalks and pebbles as a volume inside flat sand are half see-through and leave with the angle of the look. Real plants and stones stand
	// there as bodies. RAC_TUNE ground_stalks=1: as it was.
	if tuned("ground_stalks", 0.) < 0.5 {
		splice(text, "let sand=code==12u || (code==0u && grain==3);", "let sand=false;");
	}
	let start = "   rayQueryInitialize(&rq,world,RayDesc(5u,mask,.003,reach,pos+n*.025,l));";
	let end = "   let h=rayQueryGetCommittedIntersection(&rq);";
	let first = text.find(start).expect("sunlight query");
	let tail = text[first..].find(end).expect("sunlight result") + first + end.len();
	text.replace_range(first..tail, r#"   // A reduced support mesh can enclose the visible surface. Only a
   // near exit of a registered support may be crossed. A true entrance,
   // an actor, a ridge or a different surface remains a real blocker.
   let groupRock=room[1043];
   let rockRay=groupRock.z==82079. && !inside && tagged(g.w&4095u,134217728u) &&
       !tagged(g.w&4095u,1073741952u);
   let modeRay=select(5u,1u,rockRay);
   rayQueryInitialize(&rq,world,RayDesc(modeRay,mask,.003,reach,pos+n*.025,l));
   rayQueryProceed(&rq);
   var h=rayQueryGetCommittedIntersection(&rq);
   if(rockRay){
    for(var crossing=0;crossing<2;crossing++){
     // Stored cross products point out. The static TLAS uses the clockwise
     // front convention, so an outward crossing reports front_face.
     if(h.kind==0u || h.instance_custom_data!=0u || !h.front_face || h.t>=groupRock.w ||
        h.primitive_index<u32(groupRock.x) || h.primitive_index>=u32(groupRock.y)){break;}
     rayQueryInitialize(&rq,world,RayDesc(1u,mask,h.t+.0007,reach,pos+n*.025,l));
     rayQueryProceed(&rq);
     h=rayQueryGetCommittedIntersection(&rq);
    }
   }"#);
	splice(text, " if(!actors&&row>0u){",
		" let mobileIce=actors && pages[slot].info.w== -126.4375;\n let icePage=mobileIce || (!actors && pages[slot].info.w== -80.);\n let rockPage=icePage || (!actors && (pages[slot].info.w== -79. || pages[slot].info.w== -78.));var rockSun=1.;\n if(!actors&&row>0u&&!rockPage){");
	splice(text, "let typed=actors && tagged(slot,4096u);", "let typed=actors && tagged(slot,4096u) && !mobileIce;");
	splice(text, "if(!actors&&!bed&&z<18.", "if(!actors&&!bed&&!rockPage&&z<18.");
	// The slatted-surface path also decodes this field. Preserve its
	// expression and restore a neutral bake only on the rooted pages.
	splice(text, " let bake=select(", " let rawBake=select(");
	splice(text, " var base=tex.rgb*",r#" let rootPage=!actors && pages[slot].info.w== -78.;
 let bake=select(select(rawBake,vec3f(rawBake.r),rootPage),vec3f(1.),mobileIce);
 var base=tex.rgb*"#);
	let store = " textureStore(finishOut,p,vec4f(.5+.5*n,m.x));";
	splice(text, store, &format!("{}\n{store}", include_str!("../wall.wgsl")));
	splice(text, "let sunRgb=room[1029].rgb*(key.w*light.x);", "let sunRgb=room[1029].rgb*(key.w*light.x*rockSun);");
	let flashes = text.find("color+=flashes").expect("scene light response");
	let insert = text[..flashes].rfind("if(cam.actor_light.w>0.)").expect("flash group");
	text.insert_str(insert, r#"if(icePage){
  color=glacierLight(n,v,material,iceFilm,m.x,ao,diffuseSky,gel*room[1031].w,sunRgb,highlights,bake);
  color*=1.-light.z*.26;
  if(mobileIce){
   let cap=smoothstep(.25,.87,normal(g,d).z);
   let edge=pow(1.-saturate(dot(v,n)),3.);
   let bounce=mix(vec3f(.038,.133,.16),vec3f(.117,.187,.219),cap);
   color+=bounce*(.41+.38*iceFilm.z+.35*iceFilm.y+.56*edge)*(.55+.45*ao);
  }
 }
 "#);
	let store_color = "textureStore(radiance,p,vec4f(color,select(0.,weight,m.w>.12&&kind!=7u)));";
	splice(text, store_color, r#"var mirrorGain=select(0.,weight,m.w>.12&&kind!=7u);
 if(icePage){mirrorGain=(.027+.48*pow(1.-nv,4.7))*(1.-.73*iceFilm.x)*iceFilm.z;}
 textureStore(radiance,p,vec4f(color,mirrorGain));"#);
	text.push_str("\nfn stoneSteps()->i32{return i32(budget(8.,4.,0.));}\n");
	text.push_str(include_str!("../rock.wgsl"));
	text.push_str("\n");
	text.push_str(include_str!("../crown.wgsl"));
	text.push_str("\n");
	text.push_str(include_str!("../glacier.wgsl"));
	text.push_str("\n");
	text.push_str(include_str!("../finish.wgsl"));
	text.push_str(include_str!("../meadow.wgsl"));
	*text=text.replace("STONE_STEPS","stoneSteps()");
	let held = tuned("edge_band", 0.) > 0.5;
	if !held { edges(text); }
	splice(text, " var tex=vec4f(1.,1.,1.,3.);", r#" let edgeCode=pages[slot].info.w;
 let borderAxis=select(0u,u32(max(0.,-95.-edgeCode)),edgeCode<= -96. && edgeCode>= -98.);

 // Keep the entire footprint inside a transition tile on a non-repeating
 // axis. The other axis still uses the normal anisotropic repeat sampler.
 if(!actors && borderAxis!=0u){
  let bank=pages[slot].info.x;
  let remap=uv+(fract(st-uv+.5)-.5);
  let unit=select(select(1./1280.,1./512.,bank==1.),1./128.,bank==0.);
  let rim=vec2f(min(.088,max(unit*.64,exp2(lod)*1.02)));
  st=select(st,EDGE,(vec2u(borderAxis)&vec2u(1u,2u))!=vec2u(0u));
 }
 var tex=vec4f(1.,1.,1.,3.);"#);
	// Held by `pageHold` where the picture is read, or here by the whole width of a point (a smeared band along every joint).
	splice(text, "st=select(st,EDGE,", if held { "st=select(st,clamp(remap,rim,1.-rim)," } else { "pageHeld=(vec2u(borderAxis)&vec2u(1u,2u))!=vec2u(0u);st=select(st,clamp(remap,vec2f(0.),vec2f(1.))," });
	splice(text, "  let blades=hv_surface(", r#"  let spread=bladeFraction(code,kind,pages[slot].info.w,tex.rgb);
  if(spread>.002){
   let blades=hv_surface("#);
	splice(text, "  material=blades.base;terrainAO*=blades.ao;n=blades.n;m.z=blades.coat;m.x=blades.rough;", r#"   if(spread==1.){
    material=blades.base;terrainAO*=blades.ao;n=blades.n;m.z=blades.coat;m.x=blades.rough;
   }else{
    material=mix(material,blades.base,spread);
    terrainAO*=mix(1.,blades.ao,spread);
    n=normalize(mix(n,blades.n,spread)+vec3f(0.,0.,1.e-6));
    m.z=mix(m.z,blades.coat,spread);
    m.x=mix(m.x,blades.rough,spread);
   }
  }"#);
}
