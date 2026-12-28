//! Prune only existing static lamp references. For any receiver inside a
//! subcell the shader tests a point of the lamp segment, with t in [-1,1].
//! Bound the closest possible receiver-to-segment distance conservatively.
//! This does not depend on camera position, normals, roughness or occluders.
pub(super) mod rank;
type Row=[f32;4];
type Point=[f64;3];

struct Lamp {
    origin:Point,
    strip:Point,
    norm:f64,
    energy:f64,
    square:f64,
    floor:f64,
}

fn dot(x:Point,y:Point)->f64 {x[0]*y[0]+x[1]*y[1]+x[2]*y[2]}

impl Lamp {
    fn read(rows:&[Row],k:usize)->Option<Self> {
        if k<1040 {return None;}
        let (a,e,b)=(*rows.get(k)?,*rows.get(k+1)?,*rows.get(k+2)?);
        if a[3]<0.0001 || e[3]<0. || a.iter().chain(&b).chain(&e).chain(rows.get(k+3)?)
            .any(|v|!v.is_finite() || v.abs()>100_000.) {return None;}
        let strip=std::array::from_fn(|j|f64::from(b[j]));
        let norm=dot(strip,strip);
        Some(Self { origin:std::array::from_fn(|j|f64::from(a[j])),strip,norm,
            energy:e[3].into(),square:f64::from(a[3]).powi(2),
            floor:2.*f64::from(b[3]).powi(2)+0.32*norm+0.35 })
    }

    fn distance_squared(&self,p:Point,half:f64,pad:f64)->f64 {
        let v:Point=std::array::from_fn(|j|p[j]-self.origin[j]);
        let t=if self.norm>0. {(dot(self.strip,v)/self.norm).clamp(-1.,1.)}else{0.};
        let delta:Point=std::array::from_fn(|j|v[j]-self.strip[j]*t);
        let edge=half+pad;
        let outside:Point=std::array::from_fn(|j|(v[j].abs()-self.strip[j].abs()-edge).max(0.));
        let near=(dot(delta,delta).sqrt()-1.733*edge).max(0.);
        (near*near).max(dot(outside,outside))
    }

    fn keep(&self,p:Point,half:f64,pad:f64)->bool {
        let dd=self.distance_squared(p,half,pad);
        let gate=(1.-dd/self.square).max(0.);
        // The shader rejects gate <= 0 or a product below .000999 times
        // this denominator. Allow extra room for all f32 operations.
        self.energy*gate*gate>=0.00094*(dd+self.floor)
    }
}

fn extent(v:f32)->Option<usize> {
    (v.is_finite() && v.fract()==0. && (1.0..=4096.0).contains(&v)).then_some(v as usize)
}

pub(super) fn shorten(bytes:&[u8], lights:&[u8], dim:&mut f32, capacity:usize)->Option<Vec<u32>> {
    let ordinary=prune(bytes,lights,*dim);
    if !rank::enabled() {return ordinary;}
    // lampList converts this field to u32 before every calculation. Exclude
    // a pre-existing fractional tag on nonstandard inputs as well.
    if dim.fract()==0.125 { *dim=dim.trunc(); return ordinary; }
    let input=ordinary.as_deref().or_else(||bytemuck::try_cast_slice::<u8,u32>(bytes).ok());
    let limit=capacity.min(bytes.len()/4+1_048_576);
    if let Some(data)=input.and_then(|words|rank::build(words,lights,*dim,limit)) {
        *dim+=0.125;
        return Some(data);
    }
    ordinary
}

fn prune(bytes:&[u8], lights:&[u8], dim:f32)->Option<Vec<u32>> {
    if super::programs::geology::tuned("lamp_cells",0.)<=0.5
        || ["RAC_E28_TAP","RAC_WGSL_DIR","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"].iter()
            .any(|k|std::env::var_os(k).is_some()) {return None;}
    let words=bytemuck::try_cast_slice::<u8,u32>(bytes).ok()?;
    let rows=bytemuck::try_cast_slice::<u8,Row>(lights).ok()?;
    let a=*rows.get(1024)?;
    let b=*rows.get(1025)?;
    let side=extent(dim)?;
    if !matches!(side,1|2|4|8|16) || a[3]<0.1 ||
        a.iter().any(|v|!v.is_finite() || v.abs()>100_000.) {return None;}
    let dims=[extent(b[0])?,extent(b[1])?,extent(b[2])?];
    let count=dims.iter().product::<usize>();
    let width=f64::from(a[3])/side as f64;
    let magnitude=(0..3).map(|j|f64::from(a[j]).abs()+dims[j] as f64*f64::from(a[3])).fold(0.,f64::max);
    if magnitude>100_000. || count>4_194_304 || count>words.len(){return None;}
    let pad=0.03+0.00002*magnitude;
    let size=side.pow(3);
    let mut out=vec![0u32;count];
    let mut log=(0u64,0u64);
    let mut candidates=std::collections::HashMap::<u32,Option<Lamp>>::new();
    for (i,&table) in words[..count].iter().enumerate() {
        if table==0 {continue;}
        let cell=[i%dims[0],(i/dims[0])%dims[1],i/(dims[0]*dims[1])];
        let base=out.len();
        if base+size>words.len() {return overflow(side);}
        out[i]=base as u32;
        out.resize(base+size,0);
        let start=table as usize;
        for (j,&entry) in words.get(start..start+size)?.iter().enumerate() {
            if entry&31==0 {continue;}
            let sub=[j%side,(j/side)%side,j/(side*side)];
            let p=std::array::from_fn(|k|f64::from(a[k])+width*((cell[k]*side+sub[k]) as f64+0.5));
            let addr=(entry>>5) as usize;
            let n=(entry&31) as usize;
            let off=out.len();
            for &k in words.get(addr..addr+n)? {
                let lamp=candidates.entry(k).or_insert_with(||Lamp::read(rows,k as usize));
                if lamp.as_ref().is_none_or(|l|l.keep(p,width*0.5,pad)) {out.push(k);}
            }
            if out.len()>words.len() || off>0x07ff_ffff {return overflow(side);}
            let left=out.len()-off;
            out[base+j]=((off as u32)<<5)|left as u32;
            log.0+=n as u64;
            log.1+=left as u64;
        }
    }
    eprintln!("static lights: {} of {} references remain, side {side}",log.1,log.0);
    (log.1<log.0).then_some(out)
}

fn overflow(side:usize)->Option<Vec<u32>> {
    eprintln!("static lights: retained shared source lists, side {side}");
    None
}
