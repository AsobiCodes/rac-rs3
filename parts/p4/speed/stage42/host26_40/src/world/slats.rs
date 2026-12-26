//! Recover the coordinate across an elongated panel in mesh space.
//! Some surfaces duplicate the same positions across UV seams. Join only
//! coincident points on the same material, never nearby faces or assemblies.
use super::{SceneInputs,WorldFinish,float,uint};
use std::collections::HashMap;

fn root(set:&mut [usize],mut i:usize)->usize{
    while set[i]!=i{
        set[i]=set[set[i]];
        i=set[i];
    }
    i
}

fn coordinates(src:&SceneInputs,slot:u32)->Option<Vec<(usize,u8)>>{
    let vertices=src.geometry.get("vertices")?;
    let indices=src.geometry.get("indices")?;
    let mut keys=HashMap::<[u32;3],usize>::new();
    let mut lookup=HashMap::<usize,usize>::new();
    let mut points=Vec::<[f32;3]>::new();
    for (i,p) in vertices.chunks_exact(32).enumerate(){
        if float(p,12)!=slot as f32{continue;}
        // This channel is constant on the entire signed material.
        // Leave the original path untouched for painted or animated inputs.
        if p[24..28]!=[128,128,128,0]{return None;}
        let position=[float(p,0),float(p,4),float(p,8)];
        if !position.iter().all(|v|v.is_finite()){return None;}
        let key=position.map(|c|if c==0.{0}else{c.to_bits()});
        let index=*keys.entry(key).or_insert_with(||{points.push(position);points.len()-1});
        lookup.insert(i,index);
    }
    if lookup.is_empty(){return None;}
    let mut parent:Vec<usize>=(0..points.len()).collect();
    let mut faces=indices.chunks_exact(12);
    for tri in &mut faces{
        let at=|offset|lookup.get(&(uint(tri,offset) as usize)).copied();
        let [a,b,c]=[at(0),at(4),at(8)];
        if a.is_none() && b.is_none() && c.is_none(){continue;}
        let id=root(&mut parent,a?);
        for i in [b?,c?]{
            let other=root(&mut parent,i);
            parent[other]=id;
        }
    }
    if !faces.remainder().is_empty(){return None;}
    let mut bounds=vec![([f32::INFINITY;3],[f32::NEG_INFINITY;3]);points.len()];
    for (i,p) in points.iter().enumerate(){
        let (lo,hi)=&mut bounds[root(&mut parent,i)];
        for j in 0..3{lo[j]=lo[j].min(p[j]);hi[j]=hi[j].max(p[j]);}
    }
    let mut out=Vec::with_capacity(lookup.len());
    for (index,i) in lookup{
        let (lo,hi)=bounds[root(&mut parent,i)];
        let extent:[f32;3]=std::array::from_fn(|j|hi[j]-lo[j]);
        let mut order=[0usize,1,2];
        order.sort_unstable_by(|&a,&b|extent[a].total_cmp(&extent[b]));
        let [depth,width,length]=order;
        let span=extent[width];
        if span<0.0001 || extent[length]<4.*span || extent[depth]>0.75*span{return None;}
        let coord=((points[i][width]-lo[width])/span).clamp(0.,1.);
        out.push((index,(coord*255.).round() as u8));
    }
    Some(out)
}

impl SceneInputs{
    pub fn slat_chart(&mut self,slot:u32)->bool{
        let Some(points)=coordinates(self,slot)else{return false;};
        if !self.set_world_finish(slot,WorldFinish::Slatted){return false;}
        let vertices=self.geometry.get_mut("vertices").unwrap();
        for (index,x) in points{vertices[32*index+26]=x;}
        true
    }
}

// Both world variants share this draw contract. Recover the exact constant
// bake before applying lighting. Reconstruct the bevel along the long axis.
pub(crate) fn adapt(text:&mut String) {
    if !text.contains("worldRole==2u"){return;}
    let original="let bake=select(unpack4x8unorm(g.z).rgb*2.,vec3f(1.),gear);";
    assert_eq!(text.matches(original).count(),1);
    *text=text.replace(original,r#"let bakedInput=unpack4x8unorm(g.z).rgb;
 let slat=(!actors && worldRole==6u);
 let bake=select(select(bakedInput,vec3f(bakedInput.xy,128./255.),slat)*2.,vec3f(1.),gear);"#);
    *text=text.replace("if(worldRole==2u){",r#"if(worldRole==6u){
   let crossRail=abs(bakedInput.z*2.-1.);
   let upward=smoothstep(.72,.975,normal(g,d).z);
   let bandWidth=clamp(.004*z,.014,.20);
   let stripe=smoothstep(.66-bandWidth,.66+bandWidth,crossRail);
   color*=mix(1.,mix(.13,2.0,stripe),upward);
   m.w*=mix(.12,.52,stripe*upward);
  }else if(worldRole==2u){"#);
}
