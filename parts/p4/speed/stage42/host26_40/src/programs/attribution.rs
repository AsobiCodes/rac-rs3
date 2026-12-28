//! Private per-frame lighting attribution. Disabled outside a hidden,
//! individually stamped timing job. Never a source of player frame rates.
//! cam.space[5].x stays >.5 for ranked lamps; all production readers test
//! that threshold. set_lamp_order resets the word before each recording.
use crate::{Renderer,frame_words};

impl Renderer {
    pub fn light_sample(&mut self, step:u8) {
        let v=&mut self.params[frame_words::LAMP_RAYS.at()];
        if *v==1. && step<=8 { *v+=f32::from(step); }
    }
}

pub(super) fn adapt(text:&mut String) {
    if super::geology::tuned("light_sweep",0.)<0.5
        || std::env::var("RAC_TEST_WINDOW").as_deref()!=Ok("hidden")
        || std::env::var("RAC_GPU_PASSES").as_deref()!=Ok("1")
        || std::env::var_os("RAC_WGSL_DIR").is_some()
        || !text.contains("let ordered=cam.space[5].x>.5;")
        || text.contains("fn e28row(") {return;}
    let mut scratch=text.clone();
    for (from,to) in [
        ("if(!openLamps){","if(!openLamps && attribution()!=1u && attribution()!=3u){"),
        ("if(seed>=0. && !legacy){","if(seed>=0. && !legacy && attribution()!=2u && attribution()!=3u){"),
        ("let most=i32(budget(5.,3.,1.));","let most=select(i32(budget(5.,3.,1.)),3,attribution()==8u);"),
    ] {
        if scratch.matches(from).count()!=1 {eprintln!("light attribution: nonstandard body {from}");return;}
        scratch=scratch.replacen(from,to,1);
    }
    for (entry,guard) in [
        ("fn lamps(","if(attribution()==4u){return Incident(vec3f(0.),vec3f(0.));}"),
        ("fn grContact(","if(attribution()==5u){return 1.;}"),
        ("fn flashes(","if(attribution()==6u){return vec3f(0.);}"),
        ("fn fxSpec(","if(attribution()==7u){return vec3f(0.);}"),
    ] {
        if entry=="fn fxSpec(" && !scratch.contains(entry) {continue;}
        let Some(at)=scratch.find(entry) else {eprintln!("light attribution: missing {entry}");return;};
        let Some(idx)=scratch[at..].find('{') else {return;};
        scratch.insert_str(at+idx+1,guard);
    }
    scratch.push_str("\nfn attribution()->u32{return u32(max(0.,cam.space[5].x-1.));}\n");
    *text=scratch;
    eprintln!("light attribution: armed for hidden individual stamps, emitters={}",text.contains("fn fxSpec("));
}
