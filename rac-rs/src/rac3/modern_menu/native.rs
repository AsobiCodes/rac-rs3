//! The optimized native path has a separate startup lighting budget.
//! Keep PC lighting on in all three presets. High draws the picture at 100 % (DLSS or FSR as edge smoothing); Low and Medium let them draw it
//! smaller: Performance and Balanced.
//! The classic option and manually selected upscalers are still available.
use rac_engine::{pcopts::PcOptions,ui::UiPresetDef};
use super::{LOW,MEDIUM,HIGH};

type Change=(&'static str,i32);
const fn settings(main:[Change;20],tier:i32)->[Change;49] {
    // All three keep the enhanced weapon cues. Low reduces particle detail
    // through the existing effects row without cutting out an entire weapon.
    let mut base=main;
    base[0]=("lighting",1);
    // 2 = DLSS, FSR where it does not run (ui/model_edit.rs `preset_target`); 3 Performance, 2 Balanced, 0 native: full size, the
    // upscaler only smooths. High is the highest value of every row (the player), frame generation too where the card can.
    base[17]=("upscaler",2);
    base[18]=("upscale_q",match tier {0=>3,1=>2,_=>0});
    base[19]=("framegen",if tier<2 {0} else {4});
    super::page::whole(crate::weapon_options::preset(base,1),tier)
}

static NATIVE:[UiPresetDef;3]=[
    UiPresetDef{name:crate::opt_rows_light::LOW,sets:&settings(LOW,0)},
    UiPresetDef{name:crate::opt_rows_light::MEDIUM,sets:&settings(MEDIUM,1)},
    UiPresetDef{name:crate::opt_rows_light::HIGH,sets:&settings(HIGH,2)},
];

pub(super) fn running()->Option<i32>{
    match std::env::var("RAC_RENDER_TIER").as_deref(){
        Ok("high")=>Some(2), Ok("medium")=>Some(1), Ok("low")=>Some(0), _=>None,
    }
}

pub(super) fn presets()->&'static [UiPresetDef]{
    if running().is_some(){&NATIVE}else{&super::PRESETS}
}

/// The rows of a preset into an options file that is not in use yet.
pub(crate) fn set(o:&mut PcOptions,tier:usize)->&'static UiPresetDef{
    let selected=&NATIVE[tier];
    for &(id,value) in selected.sets {
        match id{
            // The live setters use the running device. At startup initialize
            // these three from their normal serialized values instead.
            "framegen"=>o.extra_set(id,Some("off".to_owned())),
            "upscaler"=>o.extra_set(id,Some(if value>0 {"auto"} else {"off"}.to_owned())),
            "upscale_q"=>o.extra_set(id,rac_engine::viewer::upscale_choice::QUALITIES.get(value as usize).map(|q|(*q).to_owned())),
            _=>if !crate::opt_rows::apply(o,id,value){
                eprintln!("native preset: missing option {id}");
            }
        }
    }
    selected
}

// A named preset shortcut starts from the same table as the PC menu. This
// alone performs no file I/O. Only normal changes to options save the profile.
pub(crate) fn launch(o:&mut PcOptions){
    let Ok(name)=std::env::var("RAC_GRAPHICS_PRESET")else{return;};
    let Some(tier)=running()else{return;};
    if ["low","medium","high"][tier as usize]!=name{return;}
    let selected=set(o,tier as usize);
    eprintln!("native preset: {name}, {} rows, scale {}%, PC lighting {}",selected.sets.len(),
        o.render_scale(),crate::opt_rows_light::lighting(o));
}
