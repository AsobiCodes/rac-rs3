//! Dispatch typed actors and general receivers separately. Each actor
//! pixel belongs to exactly one pass, both before and after the late
//! fade. The grade, depth and velocity still have one history owner.
use super::{CommandEncoder, ComputeJob, Device, Res, ShaderModule, cp, compute, shade_wave};

pub(super) fn enabled() -> bool {
    crate::programs::geology::tuned("actor_pass",0.) > 0.5
        && ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"]
            .iter().all(|k|std::env::var_os(k).is_none())
}

pub(super) fn adapt(text:&mut String) {
    if !enabled() { return; }
    // Keep shader reflection (including optional bindings) identical for
    // both entries. The entry assigns the branch selector, the original
    // pixel test only admits the receiver that belongs in this branch.
    const HEAD:&str = "if(tagged(g.w&4095u,128u)!=actors){return;}";
    const ICE:&str = "let mobileIce=actors && pages[slot].info.w== -126.4375;";
    const TYPED:&str = "let typed=actors && tagged(slot,4096u) && !mobileIce;";
    for piece in [HEAD, ICE, TYPED] {
        assert_eq!(text.matches(piece).count(), 1, "actor lighting source {piece}");
    }
    let at = text.find(HEAD).unwrap()+HEAD.len();
    text.insert_str(at,r#"
 if(actors){
  let form=g.w&4095u;
  let styled=tagged(form,4096u) && !(pages[form].info.w== -126.4375);
  if(styled!=onlyStyled){return;}
 }
"#);
    *text = text.replacen(TYPED,"let typed=actors && onlyStyled;",1);
    let fixture=text.contains("fn l01_prepare(");
    let extra=r#"
var<private> onlyStyled:bool=false;
@compute @workgroup_size(8,8) fn castStyled(@builtin(global_invocation_id) id:vec3u){
 onlyStyled=true;shade(id,true,false);
}
@compute @workgroup_size(8,8) fn castStyledMetal(@builtin(global_invocation_id) id:vec3u){
 onlyStyled=true;shade(id,true,true);
}
"#;
    if fixture {
        text.push_str(&extra.replace("onlyStyled=true;","l01_prepare(id);onlyStyled=true;"));
    } else { text.push_str(extra); }
}

struct Receivers {
    general: ComputeJob,
    styled: Option<ComputeJob>,
}

impl Receivers {
    // Alternate views must use the exact same pipelines as the first draw,
    // including the inferred bind layout and optional styled actor pass.
    fn rebound(&self,d:&Device,b:Vec<(u32,Res<'_>)>)->Self {
        let bind = |job:&ComputeJob, resources| {
            let group=super::group(d,&job.0.get_bind_group_layout(0),resources);
            (job.0.clone(),group)
        };
        let styled=self.styled.as_ref().map(|job|bind(job,b.clone()));
        Self {general:bind(&self.general,b),styled}
    }

    fn dispatch(&self,e:&mut CommandEncoder,x:u32,y:u32) {
        shade_wave::dispatch(e,&self.general,x,y);
        if let Some(job)=&self.styled { compute(e,job,x,y); }
    }
}

pub(super) fn empty_enabled()->bool {
    super::programs::geology::tuned("actor_empty",0.)>0.5
        && !super::repeat_light::enabled()
        && ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"].iter().all(|k|std::env::var_os(k).is_none())
}

pub(super) struct Light {
    empty: Option<Box<Light>>,
    pub(super) delta: Option<super::delta::Light>,
    first: Receivers,
    second: Option<Box<Receivers>>,
    previous: Option<(super::repeat_light::Prior, ComputeJob)>,
}

impl Light {
    pub(super) fn new(d:&Device, m:&ShaderModule, metal:bool, b:Vec<(u32,Res<'_>)>,
        prior:Option<&super::repeat_light::Prior>, target:Option<&wgpu::TextureView>) -> Self {
        let previous=prior.map(|p|(p.clone(),p.job(d,m,metal,b.clone())));
        let alternate=target.filter(|_| previous.is_none()).map(|view| {
            b.iter().map(|(slot,res)| (*slot,if *slot==7 {
                wgpu::BindingResource::TextureView(view)
            } else {res.clone()})).collect()
        });
        let styled=enabled().then(|| cp(d,m,if metal {"castStyledMetal"} else {"castStyled"},b.clone()));
        let general=cp(d,m,if metal {"actorLightMetal"} else {"actorLight"},b);
        let first=Receivers {general,styled};
        let second=alternate.map(|args|Box::new(first.rebound(d,args)));
        Self { first, second, previous, empty:None, delta:None }
    }

    pub(super) fn with_empty(&mut self, light:Self) {
        if self.fade_target()==light.fade_target() {self.empty=Some(Box::new(light));}
    }

    pub(super) fn for_frame(&self, shapes:bool)->&Self {
        if shapes {self} else {self.empty.as_deref().unwrap_or(self)}
    }

    pub(super) fn fade_target(&self)->bool {
        self.second.is_some()
    }

    pub(super) fn save(&self,e:&mut CommandEncoder,depth:&wgpu::TextureView) {
        if let Some((prior,_))=&self.previous { prior.save(e,depth); }
    }

    pub(super) fn relight(&self,e:&mut CommandEncoder,x:u32,y:u32) {
        if let Some((_,job))=&self.previous { compute(e,job,x,y); }
        else { self.second.as_deref().unwrap_or(&self.first).dispatch(e,x,y); }
    }

    pub(super) fn dispatch(&self,e:&mut CommandEncoder,x:u32,y:u32) {
        self.first.dispatch(e,x,y);
    }
}
