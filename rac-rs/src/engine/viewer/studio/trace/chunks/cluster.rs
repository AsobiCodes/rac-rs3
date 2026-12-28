//! Conservative broad phase for actor-only shadow rays. Near/overlapping
//! bounds stay together. This avoids connecting separate floors simply
//! because their x coordinates happen to be close.
type Bounds=[f32;8];

pub(super) fn union(a:Bounds,b:Bounds)->Bounds {
    let mut u=a;
    for axis in 0..3 {
        u[axis]=a[axis].min(b[axis]);
        u[4+axis]=a[4+axis].max(b[4+axis]);
    }
    u
}

fn half_area(a:Bounds)->f32 {
    let x=a[4]-a[0];
    let y=a[5]-a[1];
    let z=a[6]-a[2];
    x*y+y*z+z*x
}

pub(super) fn group(bounds:&mut Vec<Bounds>) {
    // At most 64 TLAS entries. Use fixed storage for pair scores and
    // refresh only distances involving the newly formed group.
    if bounds.len()<=8 {return;}
    let mut cost=[[0f32;super::MAX];super::MAX];
    let metric=|a,b| half_area(union(a,b))-half_area(a).max(half_area(b));
    for (i,&a) in bounds.iter().enumerate(){
        for j in 0..i {cost[i][j]=metric(a,bounds[j]);}
    }
    while bounds.len()>8{
        let mut winner=(1,0);
        let mut best=f32::INFINITY;
        for (i,row) in cost[..bounds.len()].iter().enumerate().skip(1){
            for (j,&score) in row[..i].iter().enumerate(){
                if score<best {best=score;winner=(i,j);}
            }
        }
        let (i,j)=winner;
        bounds[j]=union(bounds[j],bounds[i]);
        bounds.swap_remove(i);
        let last=bounds.len();
        if i!=last {
            for k in 0..last {
                if k!=i {cost[i.max(k)][i.min(k)]=cost[last][k];}
            }
        }
        for k in 0..last{
            if k!=j {cost[k.max(j)][k.min(j)]=metric(bounds[j],bounds[k]);}
        }
    }
}
