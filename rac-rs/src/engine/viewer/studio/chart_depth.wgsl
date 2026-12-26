// Match equip_surface and atelier_finish. Material channel 10 can discard
// after shading (stippled glass). Never use those samples as occluders.
// The colour pass still tests all surfaces in the same submission order.
fn chart_depth(uv:vec2f)->bool {
    if (equip_uv(uv)) {
        let ij=vec2i(floor(uv));
        let index=u32((ij.x-10)*35-ij.y-10);
        let swatch=EQUIP_SWATCH[min(index,420u)];
        let chart=fract(uv)-swatch-vec2f(10.);
        let band=u32(floor(-chart.x)-9.);
        return ARMORY_GRAIN[band].y!=10.;
    }
    if (atelier_encoded(uv)) {
        let band=u32(floor(-uv.x)-9.);
        return ATELIER_GRAIN[band].y!=10.;
    }
    return false;
}
