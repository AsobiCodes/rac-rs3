//! Ordered submissions are recorded on the encoding thread. The scope ends
//! before presenting, including on an aborted frame. No state crosses frames.
use crate::viewer::gpu::coverage::{self,Ledger};
use std::cell::RefCell;
thread_local! {
    static EXPECTED:RefCell<Vec<(&'static str,usize,usize,u32,u32)>>=const{RefCell::new(Vec::new())};
    static ISSUED:RefCell<std::collections::HashSet<(&'static str,usize,u32,u32)>>=RefCell::new(Default::default());
    static FRAME:RefCell<Option<Ledger>>=const{RefCell::new(None)};
}
pub(super) struct Scope;
pub(super) fn start(map:usize,active:bool)->Option<Scope>{
    if !active || !coverage::logging(){return None;}
    let ledger=Ledger::begin(map)?;
    ISSUED.with(|v|v.borrow_mut().clear());
    EXPECTED.with(|v|v.borrow_mut().clear());
    FRAME.with(|v|*v.borrow_mut()=Some(ledger));
    Some(Scope)
}
impl Drop for Scope {
    fn drop(&mut self){
        if let Some(mut l)=FRAME.with(|v|v.borrow_mut().take()){
            validate(&mut l);
            l.finish();
        }
    }
}
pub(super) fn with(f:impl FnOnce(&mut Ledger)){
    if coverage::logging(){
        FRAME.with(|v|if let Some(l)=v.borrow_mut().as_mut(){f(l);});
    }
}
pub(super) fn claim(class:&'static str,n:usize){
    with(|l|l.claim(class,n))
}
pub(super) fn lost(class:&str,mesh:usize,page:usize){
    with(|l|l.missing(class,mesh,page,page as u32,[0,0,2560,1440]))
}
pub(super) fn quad(qi:usize,tex:usize,reason:&'static str,fogged:bool,vp:&[[f32;4];4],pos:&[[f32;3];4]){
    with(|l|{
        match reason {
            "native"=>l.claim(if fogged {"water"}else{"fx"},1),
            "ordered"=>l.claim("packet_quad",1),
            "covered"=>l.claim("water_cover",1),
            "replaced"=>l.claim("effect_replacement",1),
            "fall"=>l.claim("waterfall",1),
            _=>l.missing(reason,qi,tex,tex as u32,project(vp,pos)),
        }
    })
}
fn project(m:&[[f32;4];4],points:&[[f32;3];4])->[i32;4] {
    let mut b=[i32::MAX,i32::MAX,i32::MIN,i32::MIN];
    for p in points {
        let v=|j:usize|m[3][j]+(0..3).map(|i|m[i][j]*p[i]).sum::<f32>();
        let w=v(3);
        if w<=0. {return [0,0,2560,1440];}
        for (i,x) in [(0,1280.*(1.+v(0)/w)),(1,720.*(1.-v(1)/w))] {
            b[i]=b[i].min(x.floor() as i32);
            b[i+2]=b[i+2].max(x.ceil() as i32);
        }
    }
    b
}

pub(super) fn issue(class:&'static str,tex:usize,r:&std::ops::Range<u32>){
    with(|l|if ISSUED.with(|v|v.borrow_mut().insert((class,tex,r.start,r.end))) {
        if r.is_empty(){l.missing("empty-tail",r.start as usize,tex,tex as u32,[0,0,2560,1440]);}
        else {l.claim(class,1);}
    })
}

// Compare the pre-filter source spans to the actual indexed ranges after
// clipping, glass subdivision and sorting. Two blend rounds count once.
pub(super) fn expect(class:&'static str,id:usize,tex:usize,start:u32,count:u32){
    if count!=0 {EXPECTED.with(|v|v.borrow_mut().push((class,id,tex,start,start+count)));}
}
fn validate(l:&mut Ledger){
    let mut groups=std::collections::HashMap::<_,Vec<_>>::new();
    ISSUED.with(|v|for &(class,tex,a,b) in v.borrow().iter(){
        groups.entry((class,tex)).or_default().push((a,b));
    });
    for spans in groups.values_mut(){spans.sort_unstable();}
    EXPECTED.with(|v|for (class,id,tex,start,end) in v.borrow_mut().drain(..){
        let mut next=start;
        if let Some(spans)=groups.get(&(class,tex)){
            for &(a,b) in spans {
                if a>next || next>=end{break;}
                next=next.max(b);
            }
        }
        if next<end {l.missing(class,id,next as usize,tex as u32,[0,0,2560,1440]);}
    });
}
