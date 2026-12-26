//! Run nearby contact queries in the short sunlight pass, before material
//! evaluation. This keeps the original directions, distances and full f32
//! result. No shadow data from another view or another pixel is consulted.
use super::*;

pub(super) fn enabled()->bool {
    std::env::var("RAC_SPLIT_CONTACT").as_deref()==Ok("1")
}

pub(super) fn shader(source:&mut String) {
    let store="textureStore(visibility,p,vec4f(direct,ao,grounded,1.));";
    let shade="grContact(p,pos,grPlane,grDist)";
    assert_eq!(source.matches(store).count(),1);
    assert_eq!(source.matches(shade).count(),1);
    *source=source.replacen(shade,"textureLoad(nearRead,p,0).x",1);
    // Keep a small halo around the two cutoffs to cover variation in the
    // lowered floating-point distance test in independent compute pipelines.
    // The shading pass still applies the exact original inclusion test.
    let at=source.find(store).unwrap();
    source.insert_str(at,r#"
 var nearRaw=1.;
 if(!tagged(g.w&4095u,128u) && !(room[1026].w<0.) && z<14.01){
  let nearDist=distance(pos,grAnchor());
  if(nearDist<3.61){nearRaw=grContact(p,pos,n,nearDist);}
 }
 textureStore(nearWrite,p,vec4f(nearRaw));
 "#);
    source.push_str(r#"
@group(0) @binding(25) var nearWrite:texture_storage_2d<r32float,write>;
@group(0) @binding(26) var nearRead:texture_2d<f32>;
"#);
}

pub(super) fn sun<'a>(d:&Device,light:&ShaderModule,resources:Vec<(u32,Res<'a>)>,
    split:bool,pages:&'a Buffer)->(ComputeJob,Option<TextureView>){
    let target=split.then(||texture(d,size(extent::w(),extent::h(),1),TextureFormat::R32Float,
        TextureUsages::STORAGE_BINDING|TextureUsages::TEXTURE_BINDING).create_view(&Default::default()));
    let mut b=resources;
    if let Some(view)=&target{
        b.push((10,pages.as_entire_binding()));
        b.push((25,BindingResource::TextureView(view)));
    }
    (cp(d,light,"sunlight",b),target)
}
