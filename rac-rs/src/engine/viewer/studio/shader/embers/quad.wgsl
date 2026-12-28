
// Same feature and probe as the fire-shadow quad path. Exclude helper
// lanes, partial triangles, threshold crossings and different step counts.
fn pmq_whole(inside:bool,count:u32)->bool {
    if(pmq_id==0xffffffffu){return false;}
    let bits=subgroupBallot(inside);
    let word=bits[(pmq_id>>5u)&3u];
    if(((word>>(pmq_id&28u))&15u)!=15u){return false;}
    let tag=(count<<2u)|(pmq_id&3u);
    let group=vec4u(quadBroadcast(tag,0u),quadBroadcast(tag,1u),
                    quadBroadcast(tag,2u),quadBroadcast(tag,3u));
    return all(group==vec4u(count<<2u)+vec4u(0u,1u,2u,3u));
}

fn pmq_mean(p:vec4f)->vec4f {
    let pair=p+quadSwapX(p);
    return (pair+quadSwapY(pair))*.25;
}

// xyz = emitted radiance, w = remaining transmission. All four broadcasts
// precede the extinction decision. Padded samples have zero opacity.
fn pmq_step(acc:vec4f,v:vec4f)->vec4f {
    return vec4f(acc.rgb+acc.w*v.w*v.rgb,acc.w*(1.-v.w));
}

fn pmq_over(acc:vec4f,v:vec4f,cut:f32)->vec4f {
    let a=quadBroadcast(v,0u);
    let b=quadBroadcast(v,1u);
    let c=quadBroadcast(v,2u);
    let d=quadBroadcast(v,3u);
    var result=pmq_step(acc,a);
    if(result.w>=cut){result=pmq_step(result,b);}
    if(result.w>=cut){result=pmq_step(result,c);}
    if(result.w>=cut){result=pmq_step(result,d);}
    return result;
}
