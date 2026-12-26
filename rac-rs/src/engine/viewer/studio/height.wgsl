// Top-down water occluders. No lighting, contact queries or colour
// attachment writes. The depth-writing tests mirror fs and fs_tfrag.
@fragment fn height_world(i: VOut) {
    let gn=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(i);
    var c=world_texel(i);
    if(i.metal==0x80000000u){c.a*=i.l.y;}
    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv,gs_level(i));}
    if(c.a<.25){discard;}
    if((i.c.a>=0. || (moby_tail(i) && u.keep_tail.x<=0.)) && floor(c.a*128.+.5)<128.){discard;}
    if(i.c.a>=0. && i.c.a-floor(i.c.a+.5)>.0005){discard;}
    if(i.c.a< -1.5){
        if(i.c.a< -2.0005){discard;}
        if(crater_hole(i.w,gn,false)){discard;}
    }
}
@fragment fn height_terrain(i: VOut) {
    let gn=cross(dpdx(i.w),dpdy(i.w));
    st_prepare(i);
    if(i.c.a< -2.0005 || crater_hole(i.w,gn,true)){discard;}
    let c=shrub_bb_texel(i);
    if(world_alpha(c)*128.<96.){discard;}
}
