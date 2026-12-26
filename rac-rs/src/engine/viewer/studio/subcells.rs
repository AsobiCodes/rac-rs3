//! Refine the resident room's spatial clusters, once at load. Keep the
//! original candidate bit number: rank controls cavity and shadow budgets.
//! A mask to the existing rows also avoids duplicating the material library.
use wgpu::util::DeviceExt;
const MAX_WORDS:usize=16*1024*1024;
pub(super) fn on()->bool {crate::devtune::f32("studio_subcells",0.)>0.5}
pub(super) fn layout()->wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding:21,visibility:wgpu::ShaderStages::FRAGMENT,count:None,
        ty:wgpu::BindingType::Buffer { ty:wgpu::BufferBindingType::Storage{read_only:true},has_dynamic_offset:false,min_binding_size:None }}
}
pub(super) fn buffer(dev:&wgpu::Device,data:&[u8],family:Option<u32>)->Option<wgpu::Buffer>{
    if !on(){return None;}
    let words=family.filter(|&v|v==1).and_then(|_|build(bytemuck::try_cast_slice(data).ok()?))
        .filter(|v|v.len()*4<=dev.limits().max_storage_buffer_binding_size as usize)
        .unwrap_or_else(||vec![0u32;4]);
    Some(dev.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("ranked light subcells"),
        contents:bytemuck::cast_slice(&words),usage:wgpu::BufferUsages::STORAGE}))
}
fn int(v:f32)->Option<usize> {
    (v.is_finite() && v>=0. && v.fract()==0. && v<=16_777_216.).then_some(v as usize)
}
#[derive(Clone,Copy)]
struct Lamp { start:[f32;4], strip:[f32;4], energy:f32, vv:f32 }
impl Lamp {
    fn new(rows:&[[f32;4]],index:usize)->Option<Self> {
        let start=*rows.get(index)?;
        let energy=rows.get(index+1)?[3];
        let strip=*rows.get(index+2)?;
        if start[3]<=0. || !energy.is_finite() || energy<0. || !start.iter().chain(&strip).all(|v|v.is_finite()){return None;}
        let vv=strip[0]*strip[0]+strip[1]*strip[1]+strip[2]*strip[2];
        Some(Self {start,strip,energy,vv})
    }
    fn reaches(self,p:[f32;3],radius:f32)->bool {
        let q:[f32;3]=std::array::from_fn(|k|self.start[k]-p[k]);
        let s=self.strip;
        let t=(-(q[0]*s[0]+q[1]*s[1]+q[2]*s[2])/self.vv.max(1e-12)).clamp(-1.,1.);
        let a=q[0]+s[0]*t;
        let b=q[1]+s[1]*t;
        let c=q[2]+s[2]*t;
        let dist=((a*a+b*b+c*c).sqrt()-radius).max(0.);
        let dd=dist*dist;
        let gate=(1.-dd/(self.start[3]*self.start[3])).max(0.);
        self.energy*gate*gate>=0.000995*(dd+2.*s[3]*s[3]+self.vv*0.32+0.35)
    }
}
fn build(rows:&[[f32;4]])->Option<Vec<u32>> {
    let a=*rows.get(1024)?;
    let b=*rows.get(1025)?;
    if !a.iter().all(|v|v.is_finite() && v.abs()<=100000.) || a[3]<0.1 {return None;}
    let (nx,ny,nz,base)=(int(b[0])?,int(b[1])?,int(b[2])?,int(b[3])?);
    let len=nx.checked_mul(ny)?.checked_mul(nz)?;
    if len==0 || len>4_000_000 {return None;}
    let grid=rows.get(base..base+len)?;
    let side=if a[3]>=12. {8usize}else{4};
    let width=a[3]/side as f32;
    let margin=0.01+0.00001*(a[0].abs()+a[1].abs()+a[2].abs()+a[3]*(nx+ny+nz) as f32);
    let radius=width*0.866026+margin;
    let mut masks=vec![0u32;len+4];
    masks[0]=side as u32;
    let (mut original,mut retained)=(0u64,0u64);
    let mut lamps=Vec::with_capacity(29);
    for (i,c) in grid.iter().enumerate(){
        let n=int(c[1])?.min(29);
        if n==0{continue;}
        let start=int(c[0])?;
        lamps.clear();
        for j in 0..n {
            let id=int(rows.get(start+j/4)?[j&3])?;
            lamps.push(Lamp::new(rows,id)?);
        }
        let sub=side.pow(3);
        if masks.len()+sub>MAX_WORDS {return None;}
        masks[i+4]=masks.len() as u32;
        let cell=[i%nx,(i/nx)%ny,i/(nx*ny)];
        for index in 0..sub {
            let local=[index%side,(index/side)%side,index/(side*side)];
            let p=std::array::from_fn(|j|a[j]+a[3]*cell[j] as f32+width*(local[j] as f32+0.5));
            let mut bits=0u32;
            for (j,&lamp) in lamps.iter().enumerate(){
                if lamp.reaches(p,radius){bits|=1u32<<j;}
            }
            masks.push(bits);
            original+=n as u64;
            retained+=bits.count_ones() as u64;
        }
    }
    eprintln!("studio subcells: {side} per axis, {retained}/{original} candidate references, {} bytes",masks.len()*4);
    Some(masks)
}
pub(super) fn source(s:&mut String){
    let Some(a)=s.find("fn st_incident(") else{return};
    let Some(b)=s[a..].find("\n}") else{return};
    let mut body=s[a..a+b].to_owned();
    let old="if((j&3u)==0u){ids=st_data[cell.x+(j>>2u)];} let id=u32(ids[j&3u]);";
    if !body.contains(old) || !body.contains("for(var j=0u;j<count;j++) {"){return;}
    body=body.replace("for(var j=0u;j<count;j++) {",r#"var eligible=lc_ranks(pos,count);
    while(any(eligible!=vec2u(0u))){
        let upper=eligible.x==0u;
        let j=select(firstTrailingBit(eligible.x),32u+firstTrailingBit(eligible.y),upper);
        if(upper){eligible.y&=eligible.y-1u;}else{eligible.x&=eligible.x-1u;}"#);
    body=body.replace(old,"let id=st_key(cell,j);");
    s.replace_range(a..a+b,&body);
    s.push_str(include_str!("subcells.wgsl"));
}
