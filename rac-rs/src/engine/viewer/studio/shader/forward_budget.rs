//! Opt-in sampling reduction on ordinary ordered prop fragments only.
//! Resolve the style after chart decoding. Leave the base quality and the
//! independent low-alpha override intact, including its zero-ray tier.
fn edit(src:&mut String, marker:&str, old:&str, new:&str)->Option<()> {
    let a=src.find(marker)?;
    let body=src[a..].split_once("\n}")?.0;
    if body.matches(old).count()!=1 {return None;}
    let p=a+body.find(old)?;
    src.replace_range(p..p+old.len(),new);
    Some(())
}

fn patch(src:&mut String, medium:bool)->Option<()> {
    for entry in ["fn fs_moby_a(","fn fs_moby_b("] {
        let ret="return vec4<f32>(moby_rgb(i, c), ra);";
        edit(src,entry,ret,&format!("st_ordered_prop=true; {ret}"))?;
    }
    // Ordinary props use style zero. Keep the hero's immediate equipment,
    // tagged chrome, coated panes and every other entry at full quality.
    let ship="let ship=family==0u;";
    edit(src,"fn at_resolve(",ship,&format!("{ship}
    st_ordered_prop=st_ordered_prop && placed && family==1u && !ST_FIXED_COAT &&
        i.style==0u && i.metal==0u && i.l.w>= -3.5 && ST_VIEW==0u &&
        u.keep_tail.x<=.0 && distance(u.metal[14].yzw,i.w)>1.86;"))?;
    // Keep the first visibility query for each source at its normal
    // target. Omit only the additional taps that soften the shadow edge.
    edit(src,"fn st_incident(","soft && (at_family()==0u || at_quality()>1u)",
        "soft && !st_ordered_prop && (at_family()==0u || at_quality()>1u)")?;
    edit(src,"fn sc_impact(","let soft=(!aux && rays<budget",
        "let soft=(!st_ordered_prop && !aux && rays<budget")?;
    if medium {
        // Apply the medium caps after q selection so a lower tier wins.
        edit(src,"fn st_incident(","budget[q]","budget[st_prop_tier(q)]")?;
        edit(src,"fn st_incident(","cap[q]","cap[st_prop_tier(q)]")?;
        edit(src,"fn st_close(","budget[at_quality()]","budget[st_prop_tier(at_quality())]")?;
        src.push_str("\nfn st_prop_tier(q:u32)->u32{return select(q,min(q,1u),st_ordered_prop);}\n");
    }
    src.push_str("\nvar<private> st_ordered_prop:bool=false;\n");
    Some(())
}

pub(in crate::viewer::studio::shader) fn adapt(src:&mut String) {
    let mode=crate::devtune::f32("forward_budget",0.) as u32;
    if !matches!(mode,1|2) || !src.contains("var st_scene: acceleration_structure;")
        || std::env::var_os("RAC_SAMPLE_FIELD").is_some() {return;}
    let mut candidate=src.clone();
    if patch(&mut candidate,mode==2).is_some(){
        *src=candidate;
        eprintln!("studio: forward prop budget mode {mode}");
    }else{
        eprintln!("studio: forward prop budget skipped, unfamiliar shader");
    }
}
