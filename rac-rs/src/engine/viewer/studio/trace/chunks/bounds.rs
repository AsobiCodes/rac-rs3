//! Conservative world-space bounds of the posed positions given to a BLAS.
//! Using transformed positions avoids the empty corners of rotated equipment.
//! The caller already checked the positions and placement matrix for finiteness.
pub(super) fn posed(points:&[[f32;3]],matrix:[f32;12])->Option<[f32;8]> {
    if points.is_empty() || matrix.iter().any(|a|!a.is_finite()) {return None;}
    // Track extrema across four vertices at a time. Transforms here are
    // renderer-only. Keep a portable scalar path for the trailing vertices.
    let mut lo=[[f32::INFINITY;4];3];
    let mut hi=[[f32::NEG_INFINITY;4];3];
    let mut mag=[[0f32;4];3];
    let mut it=points.chunks_exact(4);
    for chunk in &mut it {
        for j in 0..3 {
            let row=&matrix[4*j..4*j+4];
            for i in 0..4 {
                let v=chunk[i];
                let a=v[j].abs();
                if a>mag[j][i] {mag[j][i]=a;}
                let x=row[3]+row[0]*v[0]+row[1]*v[1]+row[2]*v[2];
                if x<lo[j][i] {lo[j][i]=x;}
                if x>hi[j][i] {hi[j][i]=x;}
            }
        }
    }
    for v in it.remainder(){
        for j in 0..3 {
            let row=&matrix[4*j..4*j+4];
            let x=row[3]+row[0]*v[0]+row[1]*v[1]+row[2]*v[2];
            lo[j][0]=lo[j][0].min(x);
            hi[j][0]=hi[j][0].max(x);
            mag[j][0]=mag[j][0].max(v[j].abs());
        }
    }
    let abs=mag.map(|a|a.into_iter().fold(0f32,f32::max));
    let mut bounds=[0f32;8];
    for j in 0..3 {
        let row=&matrix[4*j..4*j+4];
        let scale=row[3].abs()+row[0].abs()*abs[0]+row[1].abs()*abs[1]+row[2].abs()*abs[2];
        // Six operations on CPU and GPU, independent rounding and final
        // subtraction. Use the absolute sum before cancellation plus slack.
        let margin=0.00390625+32.*f32::EPSILON*scale;
        let low=lo[j].into_iter().fold(f32::INFINITY,f32::min)-margin;
        let high=hi[j].into_iter().fold(f32::NEG_INFINITY,f32::max)+margin;
        if !low.is_finite() || !high.is_finite() || low>high {return None;}
        bounds[j]=low;
        bounds[j+4]=high;
    }
    Some(bounds)
}
