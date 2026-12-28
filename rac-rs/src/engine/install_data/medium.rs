//! Startup defaults for real-time ray tracing on tested hardware classes.
//! The menu, installed assets and all quality parameters are untouched.
//! Explicit overrides are applied last by install_data::apply.
#[cfg(windows)]
const PIPELINE: &str = concat!(
    "body_ready=0,ray_boxes=1,route_keep=1,ray_stream=1,pose_fast=1,cast_fast=1,cast_patch=1,",
    "ap_patch=1,ap_holes=1,page_stream=1,page_demand=1,cast_runs=1,packet_share=1,ray_stage=1,",
    "form_fast=1,rim_fast=1,ray_expand=1,scene_ahead=1,ap_stream=1,cast_cold=1,gear_ahead=1,",
    "body_quick=1,ray_gate=1,bodies_ahead=1,fade_sun=1,tex_pair=1,slot_fast=1,live_skin=1,",
    "cast_share=1,lamp_reuse=1,room_wait=1,flash_cells=1,prop_depth_trim=1,slot_ahead=1,",
    "post_gate=1,ap_arrive=1,cast_arrive=1,flash_pool=1,form_arrive=1,page_arrive=1,prop_frustum=0,",
    "lamp_direct=1,rim_arrive=1,ray_arrive=1,late_window=1,ordered_tint=1,pose_batch=1,ray_ranges=1,",
    "cast_prepare=1,ap_start=1,metal_reuse=1,paint_live=1,ray_prep=1,motion_span=1,frame_spare=1,",
    "art_ahead=1,paint_prime=1,cast_prime=1,orbit_mesh=1,paint_index=1,ap_place=1,cast_place=1,",
    "shadow_plain=1,room_post=1,room_boxes=1,ray_policy=1,form_prime=1,rim_prime=1,slot_prime=1,",
    "cast_order=1,move_card=0,submit_batch=0,submit_stage=0,submit_merge=0,submit_skip=0,",
    "submit_reuse=0,",
    "visibility_scan=1,raster_pair=1,plant_clip=1,shadow_fetch=1,pose_quads=1,pose_tiles=1,",
    "window_after=1,window_release=1,room_margin=1,present_one=1"
);

#[cfg(windows)]
fn supported(tier:&str) -> bool {
    use crate::viewer::fgen::sl_card;
    let Some(name) = sl_card::preferred_name() else { return false; };
    let name = name.to_ascii_lowercase();
    if !name.contains("nvidia") || !name.contains("rtx")
        || !std::thread::available_parallelism().is_ok_and(|n| n.get() >= 10) { return false; }
    match (tier,sl_card::preferred_mb()) {
        ("low"|"medium",Some(5500..=6600)) => true,
        ("high",Some(15000..=17000)) => name.contains("5070 ti") && !name.contains("laptop"),
        _ => false,
    }
}

/// # Safety
/// Call after applying the installed settings and before creating workers.
pub unsafe fn apply() {
    #[cfg(windows)]
    {
        let read = |key: &str| std::env::var(key);
        let Ok(tier) = read("RAC_RENDER_TIER") else { return; };
        if !matches!(tier.as_str(),"high"|"medium"|"low")
            || read("RAC_NEED_RT").as_deref()!=Ok("1")
            || read("RAC_STUDIO_RT").as_deref()==Ok("0")
            || std::env::var_os("RAC_STUDIO_WINNER_ROOT").is_none()
            || std::env::var_os("RAC_WGSL_DIR").is_some()
            || std::env::var_os("RAC_E28_TAP").is_some()
            || crate::serve::on() { return; }
        let use_it = match read("RAC_MEDIUM_PATH").as_deref() {
            Ok("0") => false,
            Ok("1") => true,
            _ => supported(&tier),
        };
        if !use_it { return; }
        let mut values = vec![
            ("RAC_TUNE", PIPELINE),
            ("RAC_R10_HIZ", "1"),
            ("RAC_GSFULL_THREADS", "6"),
            ("RAC_RENDER_WORKERS", "5"),
        ];
        if std::env::var_os("RAC_GSCAP_DEV").is_none() {
            values.push(("RAC_GSCAP_GPU","0"));
        }
        // SAFETY: the caller passes the same startup guarantee.
        unsafe { super::apply(values.into_iter().map(|(k,v)| (k.into(),v.into()))) };
        eprintln!("render: {tier} RT frame scheduling enabled");
    }
}
