//! A material list alone cannot certify a decimated solid. Collapsed facade
//! panels still name the same pages. Compare the projected areas on each side
//! and the occupied bounds per page before allowing a distance transition.
use super::sources::Packet;
use std::collections::{BTreeMap,HashMap};

#[derive(Default)]
struct Surface {
    area:[f64;6],
    bounds:Option<([f32;3],[f32;3])>,
}
type Shape=BTreeMap<u32,Surface>;

fn shape(v:&[[f32;8]],ix:&[u32],batch:[u32;4])->Option<Shape>{
    let [start,count,leaves,_]=batch;
    let size=count.checked_add(leaves)? as usize;
    if size==0 || size%3!=0{return None;}
    let mut out=Shape::new();
    for face in ix.get(start as usize..start as usize+size)?.chunks_exact(3){
        let a=v.get(face[0] as usize)?;
        let b=v.get(face[1] as usize)?;
        let c=v.get(face[2] as usize)?;
        let item=out.entry(a[3].to_bits()).or_default();
        let point=[a[0],a[1],a[2]];
        let (lo,hi)=item.bounds.get_or_insert((point,point));
        for j in 0..3 {
            lo[j]=lo[j].min(a[j]).min(b[j]).min(c[j]);
            hi[j]=hi[j].max(a[j]).max(b[j]).max(c[j]);
            let (x,y)=((j+1)%3,(j+2)%3);
            let area=f64::from(b[x]-a[x])*f64::from(c[y]-a[y])
                -f64::from(b[y]-a[y])*f64::from(c[x]-a[x]);
            if !area.is_finite(){return None;}
            item.area[2*j+usize::from(area<0.)]+=area.abs();
        }
    }
    Some(out)
}

fn preserves(a:&Shape,b:&Shape)->bool{
    a.len()==b.len() && a.iter().all(|(page,x)|{
        let Some(y)=b.get(page) else{return false};
        let (Some((lo,hi)),Some((left,right)))=(x.bounds,y.bounds) else{return false};
        let size=x.area.iter().sum::<f64>();
        // Allow sub-percent numerical changes on edge-on faces, but no
        // significant loss or growth of either winding on any material.
        let error=x.area.iter().zip(y.area).map(|(x,y)|(x-y).abs()).sum::<f64>();
        error<=size*0.035+1e-8 && (0..3).all(|j|{
            let tol=(hi[j]-lo[j])*0.015+0.001;
            (lo[j]-left[j]).abs()<=tol && (hi[j]-right[j]).abs()<=tol
        })
    })
}

pub(super) fn tiers(packet:&Packet,data:&scene_winner::Data)->Option<HashMap<usize,usize>>{
    let v:&[[f32;8]]=bytemuck::try_cast_slice(data.get("vertices")?).ok()?;
    let ix:&[u32]=bytemuck::try_cast_slice(data.get("indices")?).ok()?;
    let batches:&[[u32;4]]=bytemuck::try_cast_slice(data.get("batches")?).ok()?;
    let mut valid=HashMap::new();
    for row in data.get("instances")?.chunks_exact(96){
        let item:&[f32;24]=bytemuck::from_bytes(row);
        let first=item[15] as usize;
        let count=item[22] as usize;
        if count<=1 || item[23]<0. || !packet.structures.contains(&first) || valid.contains_key(&first){continue;}
        let spans=packet.batches.get(first..first.checked_add(count)?)?;
        // Pure cutout foliage has a different silhouette at each authored
        // distance. Retain the existing foliage eligibility test.
        if !spans[0].solid || spans[0].masked{continue;}
        let mut keep=1;
        if let Some(full)=shape(v,ix,*batches.get(first)?){
            for k in 1..count {
                let Some(lod)=shape(v,ix,*batches.get(first+k)?) else{break};
                if !preserves(&full,&lod){break;}
                keep+=1;
            }
        }
        valid.insert(first,keep);
    }
    Some(valid)
}

// An original distance mesh always tests texture alpha against .25, even
// on materials whose fourth channel is a low-intensity surface response.
// Sample the actual resident mip, once at import. A page with no half-opaque
// texel that loses most of its surface is unsafe for a fully solid group.
// Keep the registered detail tiers in this case. Do not force any cutout
// fragment opaque (the same page can also be used for a real cutout).
pub(super) fn sparse_alpha(data:&scene_winner::Data,n:usize)->std::collections::HashSet<usize>{
    let mut result=std::collections::HashSet::new();
    let Some(pages)=data.get("pages") else{return result};
    for (i,row) in pages.chunks_exact(32).take(n).enumerate(){
        let [bank,layer,..]:[f32;8]=bytemuck::pod_read_unaligned(row);
        let (key,side,mip)=match bank as usize {
            0=>("bank0",128usize,2usize),
            1=>("bank1",512,4),
            2=>("bank2",1280,5),
            _=>continue,
        };
        let Some(bytes)=data.get(key) else{continue};
        let size=|k:usize|4*(side>>k)*(side>>k);
        let stride=(0..8).map(size).sum::<usize>();
        if !layer.is_finite() || layer.fract()!=0. || layer<0. || layer as usize>=bytes.len()/stride{continue;}
        let start=layer as usize*stride+(0..mip).map(size).sum::<usize>();
        let pixels=&bytes[start..start+size(mip)];
        let mut pass=0usize;
        let mut peak=0u8;
        for px in pixels.chunks_exact(4){
            peak=peak.max(px[3]);
            if peak>=128 {break;}
            pass+=usize::from(px[3]>=64);
        }
        if peak<128 && pass*8<pixels.len(){result.insert(i);}
    }
    result
}
