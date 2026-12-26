//! Keep the leading visible emitters on the native pixel, recombine the
//! rest from this view, and reject mismatched cells and material edges.
pub(super) fn adapt(text:&mut String,first:u32){
    let Some(a)=text.find("struct FieldLight {")else{return;};
    if !text.contains("const STEP=4u;") {return;}
    let Some(z)=text[a..].find("@compute @workgroup_size(")else{return;};
    let mut next=text.clone();
    let code=include_str!("../dense.wgsl").replace("LIMIT",&first.to_string());
    next.replace_range(a..a+z,&code);
    let Some(i)=next.find(" if(writing && pos.z>grAnchor().z+1.39){")else{return;};
    let Some(j)=next[i..].find(" let v=-normalize(d);")else{return;};
    next.replace_range(i..i+j,"");
    let Some(i)=next.find("fn lamps(")else{return;};
    let Some(j)=next[i..].find("\n}")else{return;};
    let mut body=next[i..i+j].to_owned();
    for (from,to) in [
        (" let q=lampList(pos);var result=Incident",r#" let q=lampList(pos);keyCell=q.x;
 let count=select(q.y,min(q.y,DIRECT_COUNT),!writing && seed>=0. && haveField);
 var result=Incident"#),
        (" for(var j=0u;j<q.y;j++){"," for(var j=0u;j<count;j++){"),
        ("   if(!writing){\n   var rq:ray_query;","   if(!writing || j>=DIRECT_COUNT){\n   var rq:ray_query;"),
        ("  result.diffuse+=light*factor;",""),
        ("  result.specular+=light*glossCoeff;",r#"  if(writing && j>=DIRECT_COUNT){
    restLight.diffuse+=light*factor;restLight.specular+=light*glossCoeff;
    continue;
  }
  result.diffuse+=light*factor;
  result.specular+=light*glossCoeff;"#),
    ]{
        if body.matches(from).count()!=1{return;}
        body=body.replacen(from,to,1);
    }
    next.replace_range(i..i+j,&body);
    for (from,to) in [
        ("var lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));",r#"var shadow=Incident(vec3f(1.),vec3f(1.));
 if(!actors && !writing){shadow=applyLight(id.xy,slot,z,normal(g,d),pos);}
 var lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));"#),
        (" if(!actors){lightfield=applyLight(id.xy,slot,z,normal(g,d),lightfield);}",r#" if(!actors){
    lightfield=Incident(lightfield.diffuse*shadow.diffuse+restLight.diffuse,lightfield.specular*shadow.specular+restLight.specular);
 }"#),
    ]{
        if next.matches(from).count()!=1{return;}
        next=next.replacen(from,to,1);
    }
    *text=next;
    eprintln!("winner: native direct lights {first}, same-cell shared remainder");
}
