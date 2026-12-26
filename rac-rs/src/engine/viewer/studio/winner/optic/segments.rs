//! Preserve the original index order in a mixed transparent draw.
//! Only whole, consecutively placed panes may share a lighting record.
use crate::viewer::Draw;

pub(super) fn select(d:&Draw,spans:&[(u32,u32,u32)],classes:&[u32],
    known:&[(u32,u32,usize)],mode:u8)->Vec<Draw>{
    let mut out:Vec<Draw>=Vec::new();
    if d.count==0 || d.count%3!=0 || mode==0{return out;}
    let Some(end)=d.start.checked_add(d.count)else{return out;};
    if mode==3{return vec![*d];} // timing diagnostic, including unregistered sheets
    let mut cursor=d.start;
    for &(a,count,class) in spans{
        let Some(b)=a.checked_add(count)else{return Vec::new();};
        if b<=d.start || count==0{continue;}
        if a>=end{break;}
        if a!=cursor || count%3!=0 || b>end{return Vec::new();}
        if classes.contains(&class) || known.iter().any(|&(x,y,_)|x<=a && y>=b){
            if let Some(prev)=out.last_mut().filter(|v|v.start+v.count==a){
                prev.count+=count;
            }else{
                out.push(Draw{start:a,count,..*d});
            }
        }else if mode==1{return Vec::new();}
        cursor=b;
    }
    if cursor==end{out}else{Vec::new()}
}

// An empty result asks the caller to submit the unsplit draw. Clips that
// intersect only part of a recorded span therefore always use native shading.
pub(super) fn partition(d:&Draw,issued:&[Draw])->Vec<Draw>{
    let mut out=Vec::new();
    let Some(end)=d.start.checked_add(d.count)else{return out;};
    let mut cursor=d.start;
    for r in issued {
        if (d.texture,d.cull,d.inst)!=(r.texture,r.cull,r.inst){continue;}
        let Some(b)=r.start.checked_add(r.count)else{return Vec::new();};
        if b<=d.start || r.start>=end{continue;}
        if r.start<cursor || b>end || (r.start-cursor)%3!=0{return Vec::new();}
        if cursor<r.start{out.push(Draw{start:cursor,count:r.start-cursor,..*d});}
        out.push(*r);
        cursor=b;
    }
    if cursor<end && !out.is_empty(){out.push(Draw{start:cursor,count:end-cursor,..*d});}
    out
}
