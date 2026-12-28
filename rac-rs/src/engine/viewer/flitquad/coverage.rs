//! Keep the hardware sample mask separate from alpha coverage. Raster helper
//! lanes still compute position, material, gradients and quad operations.
//! Only the scalar ray results for samples that cannot be stored are unused.
//! Apply after specialization so fire + early Z entry rewrites keep matching.
mod scalar;
mod veil;
pub(in crate::viewer) fn adapt(mut src:String)->String {
    if !cfg!(feature="scene-winner") || !src.contains("fn st_close(")
        || !src.contains("fn st_clear(") || !src.contains("var st_scene: acceleration_structure;")
        || std::env::var_os("RAC_SAMPLE_FIELD").is_some() {return src;}
    veil::adapt(&mut src);
    let mode=crate::devtune::f32("studio_covered_rays",0.);
    if mode<0.5 {return src;}
    let mut count=0;
    for name in ["fs_subject_z","fs","fs_front_colour","fs_moby_a","fs_moby_b"] {
        let marker=format!("fn {name}(i: VOut");
        let Some(at)=src.find(&marker) else {continue};
        let Some((args,_))=src[at..].split_once("->") else {continue};
        if args.contains("sample_mask") || !args.trim_end().ends_with(')') {continue;}
        let end=at+args.trim_end().len()-1;
        let Some(body)=src[end..].find('{') else {continue};
        src.insert_str(end+body+1,"\n    st_has_samples=st_mask_in!=0u;");
        src.insert_str(end,", @builtin(sample_mask) st_mask_in: u32");
        count+=1;
    }
    if count==0 {return src;}
    if mode>=2.5 {scalar::adapt(&mut src,mode>=3.5);}
    for (name,result) in [("st_close","1."),("st_clear","1."),("st_ray","vec4f(0.)")] {
        if name=="st_ray" && mode<1.5 {continue;}
        let Some(at)=src.find(&format!("fn {name}(")) else {continue};
        let Some(body)=src[at..].find('{') else {continue};
        src.insert_str(at+body+1,&format!("\n    if(!st_has_samples){{return {result};}}"));
    }
    src.push_str("\nvar<private> st_has_samples:bool=true;\n");
    eprintln!("studio: coverage mask for {count} fragment entries, mode {mode}");
    src
}
