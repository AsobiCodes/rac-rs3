
@group(0) @binding(21) var<storage,read> lc_grid:array<u32>;
fn lc_ranks(pos:vec3f,count:u32)->vec2u {
    let allRanks=vec2u(select((1u<<(count&31u))-1u,0xffffffffu,count>=32u),
        (1u<<(max(count,32u)-32u))-1u);
    let side=lc_grid[0];
    if(side==0u || at_family()!=1u || count>29u){return allRanks;}
    let a=st_data[1024];
    let b=st_data[1025];
    let q=(pos-a.xyz)/max(.001,a.w);
    let c=floor(q);
    if(any(c<vec3f(0.)) || any(c>=b.xyz)){return allRanks;}
    let index=u32(c.x+b.x*(c.y+c.z*b.y));
    let offset=lc_grid[index+4u];
    if(offset==0u){return allRanks;}
    let sub=min(vec3u(fract(q)*f32(side)),vec3u(side-1u));
    return vec2u(allRanks.x&lc_grid[offset+sub.x+side*(sub.y+side*sub.z)],0u);
}
