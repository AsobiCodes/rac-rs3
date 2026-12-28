//! AMD's Windows driver puts its whole traversal program into the shader at every place that asks for a ray, once for each copy of the
//! function around it, and the shading of what the ray meets with it: 70 MB of main memory a place at least, 200 MB in a large shader. The
//! level's shader had 56 such places, the driver went past 10 GB for one pipeline. Here the same rays are asked for from fewer places: a
//! first ray and the ones after it in one loop, one light function for scenery and figures, one place for the sea's mirror and a surface's,
//! and large functions without rays that stood there twice stand there once. Same rays, same order, same sums, same picture. AMD only:
//! another driver has no such cost, and its shaders and stored files stay as they are. AMD's newer compiler (LLPC) also builds these texts
//! faster than the old ones. shader_room.rs keeps the large ones from being built all at once.
use std::borrow::Cow;

/// One function of the look's text (its opening words) and the changes in it; "" = the whole text. All of them fit, each equally often, or none is made.
type Cure = (&'static str, &'static [(&'static str, &'static str)]);
const CURES: &[Cure] = &[
	("fn st_shadow(", &[
		("    let lit=st_clear(p,ray,bias,3u);\n    if(coat_centre){return lit;}\n", ""),
		("if(!soft && !hero){return lit;}", "let single=coat_centre || (!soft && !hero);"),
		("var sum=lit;", "var sum=.0;"),
		("var total=1u;", "var total=0u;"),
		("for(var j=0u;j<budget;j++) {", "for(var s=0u;s<=budget;s++) {\n        let j=max(s,1u)-1u;"),
		("sum+=st_clear(p,ray+extent,bias,3u);\n        total++;", "sum+=st_clear(p,ray+select(extent,vec3f(.0),s==0u),bias,3u);\n        total++;\n        if(s==0u && single){return sum;}"),
		("if(j+1u==n &&", "if(s==n &&"),
	]),
	("fn at_sun(", &[
		("    let center=dc_sunspot(origin,light,gn,row,actor,near);\n    if(quality<=1u || near>64.){return center;}\n", ""),
		("var sum=center;", "var sum=.0;"),
		("for(var j=0u;j<count;j++){", "for(var s=0u;s<=count;s++){\n        let j=max(s,1u)-1u;"),
		("sum+=dc_sunspot(origin,dir,gn,row,actor,near);", "sum+=dc_sunspot(origin,select(dir,light,s==0u),gn,row,actor,near);\n        if(s==0u && (quality<=1u || near>64.)){return sum;}"),
		("if(j+1u==initial &&", "if(s==initial &&"),
	]),
	("fn dc_sunspot(", &[
		("    var q:ray_query;\n    rayQueryInitialize(&q,st_scene,RayDesc(5u,3u,.001,709.999,o,l));",
		 "    var base=o; var dir=l; var far=709.999;\n    for(var k=0u;k<2u;k++){\n    var q:ray_query;\n    rayQueryInitialize(&q,st_scene,RayDesc(5u,3u,.001,far,base,dir));"),
		("if(actor>.01 ||", "if(k==1u || actor>.01 ||"),
		("    return st_clear(o+l*(r.t+.002),l*710.,.001,3u);",
		 "    if(!st_has_samples){return 1.;}\n    let ab=l*710.; let d=max(length(ab),.002);\n    base=o+l*(r.t+.002); dir=ab/d; far=max(.002,d-.001);\n    }\n    return 1.;"),
	]),
	("fn sc_transmit(", &[
		("    let visible=st_clear(p,ray,bias,3u);\n    if(!soften){return visible;}\n", ""),
		("    var total=visible+st_clear(p,ray+step,bias,3u)+st_clear(p,ray-step,bias,3u);\n    if(total<=.0 || total>=3.){return total/3.;}\n", ""),
		("    total+=st_clear(p,ray+v,bias,3u)+st_clear(p,ray-v,bias,3u);",
		 "    var total=.0;\n    for(var k=0u;k<5u;k++){\n        var way=ray;\n        if(k==1u){way=ray+step;}\n        if(k==2u){way=ray-step;}\n        if(k==3u){way=ray+v;}\n        if(k==4u){way=ray-v;}\n        total+=st_clear(p,way,bias,3u);\n        if(k==0u && !soften){return total;}\n        if(k==2u && (total<=.0 || total>=3.)){return total/3.;}\n    }"),
	]),
	("fn st_hull(", &[
		("    let alpha=st_shadow(irradiated,irradiated+key*700.,vec4f(.0,.0,.0,.18),-key,false,.0);\n    let beta=st_shadow(irradiated,irradiated+edge*700.,vec4f(.0,.0,.0,.18),-edge,false,.0);",
		 "    var alpha=.0; var beta=.0;\n    for(var k=0u;k<2u;k++){\n        let way=select(key,edge,k==1u);\n        let seen=st_shadow(irradiated,irradiated+way*700.,vec4f(.0,.0,.0,.18),-way,false,.0);\n        if(k==0u){alpha=seen;}else{beta=seen;}\n    }"),
	]),
	// the far view: the shadow of what the eye's ray meets, asked for once before the three kinds of ground are told apart
	("", &[
		("    if(sf_turned(b,hit.primitive_index)){\n        return sf_profile(",
		 "    let turned=sf_turned(b,hit.primitive_index);\n    let ground=!turned && (b.w&1024u)==0u;\n    let key=st_data[1028];\n    let raw=sf_corner(b.x)*(1.-hit.barycentrics.x-hit.barycentrics.y)+sf_corner(b.y)*hit.barycentrics.x+sf_corner(b.z)*hit.barycentrics.y;\n    let face=st_geom(select(st_octahedron(b.w),raw,turned),-dir);\n    crown_sun=.0;\n    if((turned || at_family()==1u) && (ground || key.w>.013) && dot(face,key.xyz)>select(.0,.02,turned)){\n        crown_sun=st_clear(position+face*select(select(.015,.013,turned),.037,ground),key.xyz*select(690.,617.,ground),select(.008,.01,ground),1u);\n    }\n    if(turned){\n        return sf_profile("),
		("penumbra=st_clear(p+g*.037,direction*617.,.01,1u);", "penumbra=crown_sun;"),
		("penumbra=st_clear(p+g*.015,key.xyz*690.,.008,1u);", "penumbra=crown_sun;"),
		("sun=st_clear(p+n*.013,key.xyz*690.,.008,1u);", "sun=crown_sun;"),
		("fn gd_mountain(", "var<private> crown_sun:f32;\nfn gd_mountain("),
	]),
	// one air for the three kinds of far ground: they give their light back, the air is laid over it at one place (the ship's own light has none)
	("", &[
		("fn gd_crest(",
		 "var<private> crown_air:bool=false;\nfn gd_crest("),
		("    let lit=m.base*(sun+fill)*contact+glint+m.emit;\n    return st_highlights(at_atmosphere(p,v,d,pixel,lit*st_data[1030u].w));",
		 "    let lit=m.base*(sun+fill)*contact+glint+m.emit;\n    crown_air=true;\n    return lit*st_data[1030u].w;"),
		("+ct_roof(n,v,uv,key.xyz,penumbra,col,key.w);\n    }\n    return st_highlights(at_atmosphere(p,v,d,pixel,lit*st_data[1030u].w));",
		 "+ct_roof(n,v,uv,key.xyz,penumbra,col,key.w);\n    }\n    crown_air=true;\n    return lit*st_data[1030u].w;"),
		("+at_open(reflect(-v,n))*rim*(.064+.235*surface.z);\n    return st_highlights(at_atmosphere(p,v,d,pixel,lit*st_data[1030u].w));",
		 "+at_open(reflect(-v,n))*rim*(.064+.235*surface.z);\n    crown_air=true;\n    return lit*st_data[1030u].w;"),
		("    if(turned){\n        return sf_profile(b,hit.barycentrics,position,hit.t,farPlane,dir,pixel);\n    }\n    if(at_family()!=1u){return vec4f(.0);}\n",
		 "    var far=vec4f(.0);\n    if(turned){\n        far=sf_profile(b,hit.barycentrics,position,hit.t,farPlane,dir,pixel);\n    }else{\n    if(at_family()!=1u){return vec4f(.0);}\n"),
		("smoothstep(.71*reach,reach,hit.t));\n    return vec4f(color,gain);\n",
		 "smoothstep(.71*reach,reach,hit.t));\n    far=vec4f(color,gain);\n    }\n    if(crown_air){far=vec4f(st_highlights(at_atmosphere(position,-dir,hit.t,pixel,far.rgb)),far.w);}\n    return far;\n"),
	]),
	// The sea's mirror ray and the one of a surface: a pixel has one or the other, so both go through the loop of `st_reflection`. `sh_ocean`
	// first says where its ray goes, everything of the surface is passed over, then it is asked again with what the ray met. The sky and
	// the sea's own pass (`sea_own`) trace in `sh_ocean` as before. Beside it: one suit and one end of the light for ship and planet.
	("", &[
		("fn sh_ocean(",
		 "var<private> sea_own:bool=false;\nvar<private> sea_none:bool=false;\nvar<private> sea_turn:bool=false;\nvar<private> sea_asks:bool=false;\nvar<private> sea_from:vec3f;\nvar<private> sea_way:vec3f;\nvar<private> sea_met:vec4f;\nfn sh_ocean("),
		("let hit=st_ray(point+vec3f(.0,.0,.064),refl,.179,.0,1u,&ember);",
		 "sea_from=point+vec3f(.0,.0,.064); sea_way=refl; sea_asks=true;\n        var hit=sea_met;\n        if(sea_own){hit=st_ray(sea_from,refl,.179,.0,1u,&ember);}"),
		("let ocean=sh_ocean(v,1.e7);",
		 "sea_own=true;\n        let ocean=sh_ocean(v,1.e7);"),
		("    if(!st_active() || at_family()!=1u || !sh_offshore()){discard;}",
		 "    sea_own=true;\n    if(!st_active() || at_family()!=1u || !sh_offshore()){discard;}"),
		("    if(coat_mirror_class!=0u && (at_family()==0u || at_quality()>0u) && !aux && rough<.57 && dot(gn,d)>.0 && distance(pos,u.eye.xyz)<65.) {",
		 "    if(sea_turn || (coat_mirror_class!=0u && (at_family()==0u || at_quality()>0u) && !aux && rough<.57 && dot(gn,d)>.0 && distance(pos,u.eye.xyz)<65.)) {"),
		("let count=select(existing,min(existing,2u),coat_mirror_class==1u);",
		 "let count=select(select(existing,min(existing,2u),coat_mirror_class==1u),1u,sea_turn);"),
		("let hit=st_ray(start,l,rough,m.actor,j,&flash);",
		 "let hit=st_ray(select(start,sea_from,sea_turn),select(l,sea_way,sea_turn),select(rough,.179,sea_turn),select(m.actor,.0,sea_turn),select(j,1u,sea_turn),&flash);\n            if(sea_turn){sea_met=hit; return vec3f(.0);}"),
		("    if(family==1u && !placed && sh_offshore()){\n        let span=i.w-u.eye.xyz;\n        let ocean=sh_ocean(st_axis(span),length(span));\n        if(ocean.w>.001){\n            let floorLight=st_decode(c.rgb*max(vec3f(.0),i.c.rgb));\n            let wet=sh_output(mix(floorLight,ocean.rgb,ocean.w));\n            return mix(wet,crown.rgb,crown.w);\n        }\n    }\n",
		 "    let span=i.w-u.eye.xyz;\n    if(family==1u && !placed && sh_offshore()){\n        sea_turn=sh_ocean(st_axis(span),length(span)).w>.001;\n        if(sea_turn && sea_none){return vec3f(.0);}\n    }\n    var keep_v:vec3f;\n    var keep_g:vec3f;\n    var keep_m:StMat;\n    var keep_bounce:vec4f;\n    var keep_light:StLight;\n    var keep_pigmentMetal:f32;\n    var keep_reflection:f32;\n    var keep_weight:f32;\n    var keep_exposure:f32;\n    var keep_slope:f32;\n    var keep_ao:f32;\n    var keep_contact:f32;\n    var keep_separation:f32;\n    var keep_budgeted:bool;\n    if(!sea_turn){\n"),
		("    if(ship){m=at_dock(i,c,n,g,v,actor);}\n    else{m=at_props(i,c,n,g,v,actor);}",
		 "    if(actor && select(i.style>0u,!dock_deck(i,g),ship)){m=st_suit(i,c.rgb,n);}\n    else if(ship){m=at_dock(i,c,n,g,v,actor);}\n    else{m=at_props(i,c,n,g,v,actor);}"),
		("    var spec=vec3f(.0);\n    if(reflection>.002){\n        if(budgeted &&",
		 "    keep_v=v;\n    keep_g=g;\n    keep_m=m;\n    keep_bounce=bounce;\n    keep_light=light;\n    keep_pigmentMetal=pigmentMetal;\n    keep_reflection=reflection;\n    keep_weight=weight;\n    keep_exposure=exposure;\n    keep_slope=slope;\n    keep_ao=ao;\n    keep_contact=contact;\n    keep_separation=separation;\n    keep_budgeted=budgeted;\n    }\n    let v=keep_v;\n    let g=keep_g;\n    var m=keep_m;\n    let bounce=keep_bounce;\n    var light=keep_light;\n    let pigmentMetal=keep_pigmentMetal;\n    let reflection=keep_reflection;\n    let weight=keep_weight;\n    let exposure=keep_exposure;\n    let slope=keep_slope;\n    let ao=keep_ao;\n    let contact=keep_contact;\n    let separation=keep_separation;\n    let budgeted=keep_budgeted;\n    let aux=u.keep_tail.x>0.;\n    var spec=vec3f(.0);\n    if(select(reflection>.002,sea_asks,sea_turn)){\n        if(!sea_turn && budgeted &&"),
		("        spec=st_reflection(i.w,g,v,m,aux)*reflection;\n    }\n",
		 "        spec=st_reflection(i.w,g,v,m,aux)*reflection;\n    }\n    if(sea_turn){\n        let ocean=sh_ocean(st_axis(span),length(span));\n        let floorLight=st_decode(c.rgb*max(vec3f(.0),i.c.rgb));\n        let wet=sh_output(mix(floorLight,ocean.rgb,ocean.w));\n        return mix(wet,crown.rgb,crown.w);\n    }\n"),
		("    if(ship){return mix(st_shading(i,g,v,m,bounce,light,spec,contact,pigmentMetal,reflection),crown.rgb,crown.w);}\n    return mix(at_shade(i,g,v,m,bounce,light,spec,contact,pigmentMetal,reflection),crown.rgb,crown.w);",
		 "    var shaded:vec3f;\n    if(ship){shaded=st_shading(i,g,v,m,bounce,light,spec,contact,pigmentMetal,reflection);}\n    else{shaded=at_shade(i,g,v,m,bounce,light,spec,contact,pigmentMetal,reflection);}\n    if(look_ends){shaded=sc_finish(shaded,sqrt(max(m.base,vec3f(.0))),i.w,m.n);}\n    return mix(shaded,crown.rgb,crown.w);"),
		("        if(i.style==0u && i.w.x>=146.2 && i.w.x<=167.9 && i.w.y>151. && i.w.y<192.\n            && i.w.z<111.97 && i.w.z>110.25 && g.z>.48) {",
		 "        if(dock_deck(i,g)) {"),
		("fn at_dock(",
		 "fn dock_deck(i:VOut,g:vec3f)->bool {\n    return i.style==0u && i.w.x>=146.2 && i.w.x<=167.9 && i.w.y>151. && i.w.y<192.\n        && i.w.z<111.97 && i.w.z>110.25 && g.z>.48;\n}\nfn at_dock("),
		("            return deck;\n        }\n        return st_suit(i,c.rgb,n);\n",
		 "            return deck;\n        }\n"),
		("    if(actor && i.style>0u){return st_suit(i,c.rgb,n);}\n",
		 ""),
		("outp=st_mist(pos,v,dist,i.pos.xy,outp);}\n    let result=st_highlights(outp);\n    return sc_finish(result,sqrt(max(m.base,vec3f(.0))),pos,n);",
		 "outp=st_mist(pos,v,dist,i.pos.xy,outp);}\n    look_ends=true;\n    return st_highlights(outp);"),
		("outp=at_atmosphere(pos,v,camera,i.pos.xy,outp);}\n    let result=st_highlights(outp);\n    return sc_finish(result,sqrt(max(m.base,vec3f(.0))),pos,n);",
		 "outp=at_atmosphere(pos,v,camera,i.pos.xy,outp);}\n    look_ends=true;\n    return st_highlights(outp);"),
		("fn sc_finish(",
		 "var<private> look_ends:bool=false;\nfn sc_finish("),
	]),
	("", &[
		("    _=st_opaque_body(i);",
		 "    sea_none=true;\n    _=st_opaque_body(i);"),
		("var<private> sea_none:bool=false;",
		 "var<private> sea_none:bool=false;"),
	]),
	// `fs` and its copy of the early depth (opaque.rs): the scenery's branch and the figures' one ask for the light at one place, and the
	// older look of a map without light data for its lamps and its metal
	("", &[
		("if (st_active()) { if(u.sun.w== -8192. && i.style==0u && !moby_tail(i)){return vec4f(0.);} var rgb5=st_world(i,c,gn); if(i.metal==0x80000000u && any(abs(i.amb-vec3f(1.))>vec3f(0.00001))){rgb5=min(vec3f(1.),rgb5*i.amb);} return vec4f(rgb5,1.0); }\n\t\tlet d = distance(i.w, u.eye.xyz);\n\t\tvar f = clamp(u.fog.z + (d - u.fog.x) * (u.fog.w - u.fog.z) / max(u.fog.y - u.fog.x, 0.001), min(u.fog.z, u.fog.w), 255.0) / 255.0;\n\t\tif (i.fogf >= 0.0) { f = i.fogf / 255.0; }\n\t\tlet shade = sun_baked(min(i.c.rgb, vec3<f32>(255.0 / 128.0)), i.w, gn) * dfx_f;\n\t\tif (u.keep_tail.y <= 0.0 || (i.metal & 1u) == 0u) { return vec4<f32>(mix(u.fog_colour.rgb, ice_look(i, flit_add(c.rgb * shade, c.rgb, i.w, i.n)), f), 1.0); }\n\t\treturn vec4<f32>(mix(u.fog_colour.rgb, ice_look(i, metal_look(i, flit_add(c.rgb * shade, c.rgb, i.w, i.n))), f), 1.0);\n\t}\n\tif (st_active()) { return vec4f(st_actor(i,c,gn),select(1.0,0.0,i.c.a>=0.0)); }",
		 "if (st_active() && u.sun.w== -8192. && i.style==0u && !moby_tail(i)){return vec4f(0.);}\n\t}\n\tlet world = i.c.a < -1.5;\n\tif (st_active()) { var rgb5=at_resolve(i,c,gn,!world); if(world && i.metal==0x80000000u && any(abs(i.amb-vec3f(1.))>vec3f(0.00001))){rgb5=min(vec3f(1.),rgb5*i.amb);} return vec4f(rgb5,select(1.0,0.0,i.c.a>=0.0)); }"),
		("\tvar rgb = flit_add_obj(c.rgb * i.c.rgb * (sun_lit(i) * dfx_f), c.rgb * i.c.rgb, i.w, i.n);\n\tif (u.keep_tail.y > 0.0 && (i.metal & 1u) != 0u) { rgb = metal_look(i, rgb); }",
		 "\tvar paint = c.rgb;\n\tvar rgb = c.rgb;\n\tif (world) { rgb = c.rgb * (sun_baked(min(i.c.rgb, vec3<f32>(255.0 / 128.0)), i.w, gn) * dfx_f); } else { paint = c.rgb * i.c.rgb; rgb = paint * (sun_lit(i) * dfx_f); }\n\trgb = flit_mix(rgb, paint, i.w, i.n, select(u.flit[FLIT_SHAPE].z, 0.0, world));\n\tif (u.keep_tail.y > 0.0 && (i.metal & 1u) != 0u) { rgb = metal_look(i, rgb); }\n\tif (world) { rgb = ice_look(i, rgb); }"),
		("\tlet f = clamp(u.fog.z + (d - u.fog.x) * (u.fog.w - u.fog.z) / max(u.fog.y - u.fog.x, 0.001), min(u.fog.z, u.fog.w), 255.0) / 255.0;\n\t// [PC] Global",
		 "\tvar f = clamp(u.fog.z + (d - u.fog.x) * (u.fog.w - u.fog.z) / max(u.fog.y - u.fog.x, 0.001), min(u.fog.z, u.fog.w), 255.0) / 255.0;\n\tif (world && i.fogf >= 0.0) { f = i.fogf / 255.0; }\n\t// [PC] Global"),
	]),
	// the same lamps and metal at one place each in the blended parts
	("fn tfrag_rgb(", &[
		("\tif (u.keep_tail.y <= 0.0 || (i.metal & 1u) == 0u) { return mix(u.fog_colour.rgb, flit_add(c.rgb * shade, c.rgb, i.w, select(i.n, i.sn, dot(i.sn, i.sn) > 0.25)), f); }\n\treturn mix(u.fog_colour.rgb, metal_look(i, flit_add(c.rgb * shade, c.rgb, i.w, select(i.n, i.sn, dot(i.sn, i.sn) > 0.25))), f);",
		 "\tvar rgb = flit_add(c.rgb * shade, c.rgb, i.w, select(i.n, i.sn, dot(i.sn, i.sn) > 0.25));\n\tif (u.keep_tail.y > 0.0 && (i.metal & 1u) != 0u) { rgb = metal_look(i, rgb); }\n\treturn mix(u.fog_colour.rgb, rgb, f);"),
	]),
	("fn tie_rgb(", &[
		("\tif (u.keep_tail.y <= 0.0 || (i.metal & 1u) == 0u) { return mix(u.fog_colour.rgb, ice_look(i, flit_add(c.rgb * shade, c.rgb, i.w, i.n)), f); }\n\treturn mix(u.fog_colour.rgb, ice_look(i, metal_look(i, flit_add(c.rgb * shade, c.rgb, i.w, i.n))), f);",
		 "\tvar rgb = flit_add(c.rgb * shade, c.rgb, i.w, i.n);\n\tif (u.keep_tail.y > 0.0 && (i.metal & 1u) != 0u) { rgb = metal_look(i, rgb); }\n\treturn mix(u.fog_colour.rgb, ice_look(i, rgb), f);"),
	]),
	("fn shrub_rgb(", &[
		("\tif (u.keep_tail.y <= 0.0 || (i.metal & 1u) == 0u) { return mix(u.fog_colour.rgb, ice_look(i, flit_add(c.rgb * shade, c.rgb, i.w, i.n)), f); }\n\treturn mix(u.fog_colour.rgb, ice_look(i, metal_look(i, flit_add(c.rgb * shade, c.rgb, i.w, i.n))), f);",
		 "\tvar rgb = flit_add(c.rgb * shade, c.rgb, i.w, i.n);\n\tif (u.keep_tail.y > 0.0 && (i.metal & 1u) != 0u) { rgb = metal_look(i, rgb); }\n\treturn mix(u.fog_colour.rgb, ice_look(i, rgb), f);"),
	]),
	("fn moby_shade(", &[
		("\tif (lit_by_fire) { rgb = flit_add_obj(rgb, c.rgb * i.c.rgb, i.w, i.n); }\n",
		 "\tvar paint = c.rgb * i.c.rgb;\n"),
		("\t\tif (lit_by_fire) { rgb = flit_add_obj(rgb, c.rgb, i.w, i.n); }\n\t}\n",
		 "\t\tpaint = c.rgb;\n\t}\n\tif (lit_by_fire) { rgb = flit_add_obj(rgb, paint, i.w, i.n); }\n"),
	]),
	// the glass: a tail (alpha below 0) never takes the figures' light, so that light stands there once and not twice
	("", &[
		("fn moby_shade(",
		 "fn moby_tail_rgb(i: VOut, c: vec4<f32>) -> vec3<f32> {\n\tlet gn = cross(dpdx(i.w), dpdy(i.w)); dfx_prep(i, u.detail.z);\n\treturn moby_old(i, c, true, gn);\n}\nfn moby_shade("),
		("            return st_actor(i,c,surface_gn);\n        }\n",
		 "            return st_actor(i,c,surface_gn);\n        }\n\treturn moby_old(i, c, lit_by_fire, gn);\n}\nfn moby_old(i: VOut, c: vec4<f32>, lit_by_fire: bool, gn: vec3<f32>) -> vec3<f32> {\n"),
		("if(i.c.a<0.){rgb=moby_rgb(j,c);}",
		 "if(i.c.a<0.){rgb=moby_tail_rgb(j,c);}"),
		("if(i.c.a<0.){return vec4f(moby_rgb(i,c),ra);}",
		 "if(i.c.a<0.){return vec4f(moby_tail_rgb(i,c),ra);}"),
	]),
];

/// The text with fewer places that ask for a ray.
pub(super) fn text(src: &str) -> Cow<'_, str> {
	if !src.contains("rayQueryInitialize(") { return Cow::Borrowed(src); }
	// The bindless depth-only variants bypass flitquad::coverage. Their
	// original st_clear always traces the second segment. The merged loop
	// must follow that same path even without a hardware sample mask.
	let mut out = Cow::Borrowed(src);
	if src.contains("fn dc_sunspot(") && !src.contains("st_has_samples") {
		out.to_mut().push_str("\nconst st_has_samples:bool=true;\n");
	}
	for (head, edits) in CURES {
		let Some(from) = out.find(head) else { continue };
		let end = if head.is_empty() { out.len() } else { out[from..].find("\n}").map_or(out.len(), |n| from + n) };
		let body = &out[from..end];
		let n = body.matches(edits[0].0).count();
		if n == 0 && head.is_empty() { continue; } // a module without that entry
		if n == 0 || edits.iter().any(|(a, _)| body.matches(a).count() != n) {
			eprintln!("few rays: {head:?} of this look is another one, left as it is");
			continue;
		}
		let new = edits.iter().fold(body.to_owned(), |s, (a, b)| s.replace(a, b));
		out.to_mut().replace_range(from..end, &new);
	}
	out
}
