
@fragment fn fs_count_all(i:VOut) {}
@fragment fn fs_count_zero(i:VOut) {
    let c=moby_texel(i);
    if(moby_a(i,c)>0.){discard;}
}
fn count_blend(i:VOut,high:bool){
    let c=moby_texel(i);
    let ra=moby_a(i,c);
    st_prepare(i);
    if(moby_alpha(i)==128. && (floor(c.a*128.+.5)>=128. || (i.c.a<0. && !moby_tail(i)))){discard;}
    if(ra<=0. || (ra>=.75)!=high){discard;}
}
@fragment fn fs_count_a(i:VOut){count_blend(i,true);}
@fragment fn fs_count_b(i:VOut){count_blend(i,false);}
@fragment fn fs_count_opaque(i:VOut){
    let gn=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(i);
    var c=world_texel(i);
    if(i.metal==0x80000000u){c.a*=i.l.y;}
    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv, gs_level(i));}
    if(c.a<.25 || ((i.c.a>=0. || (moby_tail(i) && u.keep_tail.x<=0.)) && floor(c.a*128.+.5)<128.)){discard;}
    if(i.c.a>=0. && i.c.a-floor(i.c.a+.5)>.0005){discard;}
    if(i.c.a< -1.5 && (i.c.a< -2.0005 || crater_hole(i.w,gn,false))){discard;}
}
