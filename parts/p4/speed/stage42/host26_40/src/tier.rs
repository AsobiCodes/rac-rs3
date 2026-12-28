//! Native scene budgets. The High path is unchanged. Medium and Low keep
//! the same visibility, actors, material tables, output dimensions and rig.
mod secondary;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Tier{Low,Medium,High}

pub fn current()->Tier{
    match std::env::var("RAC_RENDER_TIER").as_deref(){
        Ok("medium")=>Tier::Medium, Ok("low")=>Tier::Low, _=>Tier::High,
    }
}

/// One text of the ordinary shader for all three (`_`): the fast renderer draws nearly everything, another quality step would be another set of shaders.
pub fn forward(original:u32)->u32{original}

/// The number the shaders read (`cam.params[3].w`, free until now): 0 Low, 1 Medium, 2 High.
pub(crate) const SLOT:usize=39;
pub(crate) fn value()->f32{match current(){Tier::Low=>0.,Tier::Medium=>1.,Tier::High=>2.}}

const BUDGET:&str="\nfn budget(high:f32,medium:f32,low:f32)->f32{let t=cam.params[3].w;return select(select(low,medium,t>.5),high,t>1.5);}\n";

/// Sample counts from the camera buffer. High keeps every count it had. A text without a place keeps its own numbers.
pub(super) fn specialize(text:&mut String){
    if text.contains("fn e28row("){return;}
    for (from,to) in [
        // Rays through see-through surfaces towards a lamp.
        ("if(rays<5 && rating>.025","if(rays<i32(budget(5.,3.,1.)) && rating>.025"),
        // Contact shadow of feet and bodies.
        ("let count=select(8u,22u,feet);","let count=u32(select(budget(8.,4.,2.),budget(22.,12.,6.),feet));"),
        ("let count=select(3u,8u,dst<3.6);","let count=u32(select(budget(3.,2.,1.),budget(8.,5.,2.),dst<3.6));"),
        // Relief of the walls.
        ("422.*exp2(-mip)),8.,31.","422.*exp2(-mip)),budget(8.,6.,4.),budget(31.,16.,8.)"),
        ("i<5;i++){let t=(a+b)*.5","i<i32(budget(5.,5.,2.));i++){let t=(a+b)*.5"),
        // Weak reflections: no ray below this gloss.
        ("if(k<=0.){textureStore(reflected","if(k<=budget(0.,.031,.087)){textureStore(reflected"),
        ("if(anis>.35){","if(anis>budget(.35,.35,.73)){"),
    ]{
        *text=text.replace(from,to);
    }
    // Moving shadows: fewer samples of the same pattern, divided by as many.
    if let Some(i)=text.find("fn grLamp(") && let Some(n)=text[i..].find("\n}"){
        let mut f=text[i..i+n].to_owned();
        if f.contains("ki<6u;ki++") && f.contains("ki*4u+phase") && f.contains("return sum/6.;"){
            f=f.replace("ki<6u;ki++","ki<u32(budget(6.,6.,3.));ki++").replace("ki*4u+phase","ki*u32(budget(4.,4.,8.))+phase").replace("return sum/6.;","return sum/budget(6.,6.,3.);");
        }else if f.contains("j<24u;j++") && f.contains("return sum/24.;"){
            f=f.replace("j<24u;j++","j<u32(budget(24.,12.,4.));j++").replace("return sum/24.;","return sum/budget(24.,12.,4.);");
        }
        text.replace_range(i..i+n,&f);
    }
    secondary::apply(text);
    // The render tier is chosen when the application starts. Only fold
    // these selectors. The medium/low/high sample sets and the frame data
    // stay identical, including the independent shadow and material budgets.
    if std::env::var("RAC_STATIC_TIER").as_deref() == Ok("1") {
        let term = match current() { Tier::Low => "low", Tier::Medium => "medium", Tier::High => "high" };
        text.push_str("\nfn budget(high:f32,medium:f32,low:f32)->f32{return ");
        text.push_str(term);
        text.push_str(";}\n");
    } else {
        text.push_str(BUDGET);
    }
}
