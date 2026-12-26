//! Specialize the water pass only for the optional hardware pipeline.
//! Preserve the reference program if any of the material hooks is absent.
fn once(src:&mut String,old:&str,new:&str)->Option<()> {
    let pos=src.find(old)?;
    if src[pos+old.len()..].contains(old){return None;}
    src.replace_range(pos..pos+old.len(),new);
    Some(())
}
fn section(src:&mut String,entry:&str,start:&str,stop:&str,body:&str)->Option<()> {
    let first=src.find(entry)?;
    let begin=first+src[first..].find(start)?;
    let end=begin+src[begin..].find(stop)?;
    if src[first..end].contains("\n}"){return None;}
    src.replace_range(begin..end,body);
    Some(())
}

fn clear(src:&mut String)->Option<()> {
    once(src,"let n = normalize(g + vec3<f32>(-rs.x, -rs.y, 0.0));",r#"
    let film=liq_film(q*sc,time*select(1.,.51,iced),fp*sc);
    if(!frozen){rs+=film.tilt*select(1.,1.24,iced);}
    let n=normalize(g+vec3f(-rs,0.));"#)?;
    once(src,"let lb = luma(base);",r#"
    if(!frozen){
        base*=1.+film.light;
        base+=mix(base,vec3f(luma(base)),.24)*film.rim*select(.24,.47,iced);
    }
    let lb = luma(base);"#)?;
    once(src,"if (ml < 0) {",r#"
    let micro=normalize(g+vec3f(-(gpart+.69*(rs-gpart)),0.));
    let ri=reflect(-view,micro);
    let direction=normalize(vec3f(ri.xy,max(.04,ri.z)));
    let probe=liq_trace(p+g*.028,direction,select(.105,.18,iced));
    if (ml < 0 && probe.w <= 0.) {"#)?;
    once(src,"if (cold > 0.0) {",r#"
    if(probe.w>0.){
        if(ml<0){refl=env(direction,base);}
        refl=mix(refl,probe.rgb,probe.w*select(1.,.64,ml>=0));
        sure=max(sure,probe.w);
    }
    if (cold > 0.0) {"#)?;
    once(src,"let nu = normalize(vec3<f32>(-rs.x, -rs.y, 1.0));",r#"
    rs+=liq_film(p.xy,time,fp).tilt;
    let nu=normalize(vec3f(-rs,1.));"#)?;
    section(src,"fn under_side(","let hit = reflect_ray(","var col = refl;",r#"
    let underwaterRay=liq_trace(p-nu*.05,rr,.15);
    if(underwaterRay.w>0.){
        refl=mix(deep,underwaterRay.rgb,underwaterRay.w*exp(-liq_travel/UND_FADE));
    }else{
        let hit=reflect_ray(p-nu*.05,rr,jit);
        if(hit.w>0.){refl=mix(deep,soft_scene(hit.xy,.002,jit),hit.w*exp(-hit.z/UND_FADE));}
    }
    "#)
}

fn sludge(src:&mut String)->Option<()> {
    once(src,"let s = g * SLUDGE_SWELL + bub.xy;",r#"
    let slickFilm=liq_slick(p.xy,t,fp);
    let s=g*SLUDGE_SWELL+bub.xy+slickFilm.xy;"#)?;
    section(src,"fn sludge(","let hit = reflect_ray(","col = mix(col, refl,",r#"
    let refl=liq_gloss(p,r,dist,jit,base*.6,.006,.285);
    col+=.14*slickFilm.z*base;
    "#)?;
    // The full-resolution HQ path keeps its froth, vein lighting and
    // luminance-based preservation of the live palette.
    once(src,"let s = swg * 1.4 + gs * 0.6 + pg * (1.0 - scum) + bub.xy * 1.5 + bub2.xy * 1.5 + froth.xy * 0.6 + wrk.yz * 1.4 * 0.35 * scum;",r#"
    let slickFilm=liq_slick(p.xy,t,fp);
    let s=swg*1.4+gs*.6+pg*(1.-scum)+bub.xy*1.5+bub2.xy*1.5+froth.xy*.6
        +wrk.yz*1.4*.35*scum+slickFilm.xy*(1.-scum);"#)?;
    section(src,"fn lq_reflect(","let hit = reflect_ray(","return refl;",r#"
    let refl=liq_gloss(p,r,dist,jit,air,soft,.265);
    "#)?;
    once(src,"return body * shape;",r#"
        let rimLight=slickFilm.z*(1.-scum);
        let glint=mix(body,vec3f(luma(body)),.31)*rimLight*.24;
        return body*shape+glint;
    "#)
}

fn hot(src:&mut String)->Option<()> {
    once(src,"let s = lava_slope(p.xy, t, fp);",r#"
    let basalt=liq_basalt(p.xy,t,fp);
    let s=lava_slope(p.xy,t,fp)+basalt.xy;"#)?;
    section(src,"fn lava(","let hit = reflect_ray(","molten += refl * fres",r#"
    let refl=liq_gloss(p,r,dist,jit,w.fog.rgb,.003,.17+.18*plate);
    molten+=base*basalt.z*.27;
    crust+=base*basalt.z*(.07+.15*hem);
    "#)?;
    once(src,"return base * (0.98 + 0.09 * pulse + 0.22 * dot(slope, key.xy))",r#"
        let polish=liq_hot_skin(p,view,fp,base,n,true);
        return polish*(.98+.09*pulse+.22*dot(slope,key.xy))"#)?;
    once(src,"return base * (0.95 + 0.08 * pulse + 0.35 * filament)",r#"
    let filamentFilm=liq_hot_skin(p,view,fp,base,n,false);
    return filamentFilm*(.95+.08*pulse+.35*filament)"#)
}

pub(super) fn specialize(mut src:String)->Option<String> {
    clear(&mut src)?;
    sludge(&mut src)?;
    hot(&mut src)?;
    src.insert_str(0,"enable wgpu_ray_query;\n");
    src.push('\n');
    src.push_str(&super::super::fine::rays());
    src.push('\n');
    src.push_str(include_str!("liquid_paint.wgsl"));
    Some(src)
}
