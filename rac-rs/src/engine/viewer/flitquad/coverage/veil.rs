//! Opt-in forward lighting for faint blended props. The blend entry owns
//! the final alpha. Keep all sampling, derivatives, material and discard
//! logic intact. Only the receiver uses the smaller local light budgets.
fn edit(src:&mut String, marker:&str, old:&str, new:&str)->Option<()> {
    let a=src.find(marker)?;
    let body=src[a..].split_once("\n}")?.0;
    if body.matches(old).count()!=1 {return None;}
    let p=a+body.find(old)?;
    src.replace_range(p..p+old.len(),new);
    Some(())
}

fn patch(src:&mut String, gate:&str, flash_only:bool)->Option<()> {
    // Limit this to the ordinary blend entry. Depth, additive, fire and
    // opaque fragments start with the private flag clear.
    let entry="fn fs_moby_b(";
    let ret="return vec4<f32>(moby_rgb(i, c), ra);";
    edit(src,entry,ret,&format!("st_veil={gate};\n    {ret}"))?;
    // Check style after chart decoding, before any lighting is evaluated.
    let ship="let ship=family==0u;";
    edit(src,"fn at_resolve(",ship,&format!("{ship}
    st_veil=st_veil && placed && family==1u && i.style==0u && i.metal==0u && u.keep_tail.x<=.0 && ST_VIEW==0u;"))?;
    // Keep every flash and its haze. Only skip shadow transmission on
    // this fragment, leaving the same source visible to all other surfaces.
    edit(src,"fn sc_impact(","let quality=at_quality();",
        "let quality=select(at_quality(),0u,st_veil);")?;
    if !flash_only {
        // Existing quality zero uses eight fixtures with no local shadows.
        // Leave direct sunlight, ambient and environment radiance intact.
        edit(src,"fn st_incident(","let q=at_quality();",
            "let q=select(at_quality(),0u,st_veil);")?;
        edit(src,"fn at_resolve(","if(!aux && camera<select(14.,13.,ship)",
            "if(!st_veil && !aux && camera<select(14.,13.,ship)")?;
        edit(src,"fn st_reflection(","if(coat_mirror_class!=0u &&",
            "if(!st_veil && coat_mirror_class!=0u &&")?;
    }
    src.push_str("\nvar<private> st_veil:bool=false;\n");
    Some(())
}

pub(super) fn adapt(src:&mut String) {
    let mode=crate::devtune::f32("studio_veil",0.) as u32;
    let gate=match mode {
        1|4=>"moby_alpha(i)<=16. && ra<=.125",
        2=>"ra<=.125",
        3=>"ra<=.25",
        _=>return,
    };
    if !src.contains("fn fs_moby_b(") || !src.contains("fn at_resolve(") {return;}
    let mut candidate=src.clone();
    if patch(&mut candidate,gate,mode==4).is_some(){
        *src=candidate;
        eprintln!("studio: faint prop lighting mode {mode}");
    }else{
        eprintln!("studio: faint prop lighting skipped, unfamiliar shader");
    }
}
