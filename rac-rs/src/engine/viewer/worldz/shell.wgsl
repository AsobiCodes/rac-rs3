// Exact coverage and material ownership are already in the per-sample
// stencil. Keep original pixel footprints when shading a 2x2 fragment.
@fragment @early_depth_test(force) @diagnostic(off, derivative_uniformity)
fn fs_shell(i:VOut,@builtin(sample_mask) mask_in:u32)->@location(0) vec4f {
    // HAS_COVERAGE
    st_pixel=i.pos.xy;
    st_dx=.5*dpdx(i.w);st_dy=.5*dpdy(i.w);
    st_du=.5*dpdx(i.uv);st_dv=.5*dpdy(i.uv);
    let sampleColour=textureSampleGrad(tex,samp,i.uv,st_du,st_dv);
    let c=vec4f(sampleColour.rgb*(1.+.38*i.l.x),sampleColour.a*i.l.y);
    let gn=cross(st_dx,st_dy);
    var rgb=st_world(i,c,gn);
    if(any(abs(i.amb-vec3f(1.))>vec3f(.00001))){rgb=min(vec3f(1.),rgb*i.amb);}
    return vec4f(rgb,1.);
}

@vertex fn vs_shell_clear(@builtin(vertex_index) ix:u32)->@builtin(position) vec4f {
    let v=array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.));
    return vec4f(v[ix],0.,1.);
}

@fragment fn fs_shell_clear(){}
