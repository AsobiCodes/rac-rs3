//! Machines behind a window that the game turns or moves (`Gpu::move_tie`). The sea out there has its own body of each, at the place of the
//! level file; the body that lies where such a tie stands takes the tie's movement, at every picture. Any tie, any window.
//! `RAC_TUNE=bay_moves=0` = off; the bodies go back.
use super::backend::aperture::PortalBasis;
use std::collections::HashMap;

/// Floats of a row: axes x, y, z (w of x = scale, w of z = kind, 0 = stands still), place + radius, centre from the place, the rest.
const ROW:usize=32;
type Row=[f32;ROW];
type Turn=[f64;12];

pub(in super::super) struct Turning {
    rows:Vec<Row>,
    /// Tie -> its row (None = no body of its own out there), and the movement written last.
    of:HashMap<usize,(Option<usize>,Option<Turn>)>,
}

fn place(r:&Row)->[f32;3] {std::array::from_fn(|k|r[12+k]+r[16+k])}

/// The movement `a` (column-major, world) seen in the window's own axes: turn by rows, and shift.
fn local(a:&Turn,b:&PortalBasis)->([[f64;3];3],[f64;3]) {
    let (ax,o,u)=(b.local_axes.map(|v|v.map(f64::from)),b.origin.map(f64::from),f64::from(b.units_per_metre));
    let turn=|v:[f64;3]|->[f64;3] {std::array::from_fn(|r|a[r]*v[0]+a[3+r]*v[1]+a[6+r]*v[2])};
    let into=|v:[f64;3]|->[f64;3] {std::array::from_fn(|i|ax[i][0]*v[0]+ax[i][1]*v[1]+ax[i][2]*v[2])};
    let cols=ax.map(|v|into(turn(v)));
    let t=turn(o);
    (std::array::from_fn(|r|std::array::from_fn(|c|cols[c][r])),into(std::array::from_fn(|k|(t[k]+a[9+k]-o[k])/u)))
}

fn moved(r:&Row,l:&([[f64;3];3],[f64;3]))->Row {
    let mut out=*r;
    // Axes and centre turn, the place turns and shifts.
    for (at,shift) in [(0,0.),(4,0.),(8,0.),(12,1.),(16,0.)] {
        for k in 0..3 {out[at+k]=((0..3).map(|c|l.0[k][c]*f64::from(r[at+c])).sum::<f64>()+shift*l.1[k]) as f32;}
    }
    out
}

impl Turning {
    pub(super) fn new(clumps:&[u8])->Self {
        let f=|b:&[u8]|f32::from_le_bytes([b[0],b[1],b[2],b[3]]);
        let rows=clumps.chunks_exact(4*ROW).map(|c|std::array::from_fn(|i|f(&c[4*i..]))).collect();
        Self{rows,of:HashMap::new()}
    }
    /// As `new`, but only rows with a mark (float 27) may follow a tie: a whole sea has rocks of any size.
    pub(in super::super) fn marked(clumps:&[u8])->Self {
        let mut t=Self::new(clumps);
        for r in &mut t.rows {if r[27]<0.5 {r[15]=0.;}}
        t
    }
    /// The standing body whose middle and size are the tie's.
    fn find(&self,centre:[f32;3],radius:f32)->Option<usize> {
        self.rows.iter().enumerate().filter(|(_,r)|r[11]==0. && r[15]>0.).filter_map(|(i,r)|{
            let c=place(r);
            let off=(0..3).map(|k|(c[k]-centre[k]).powi(2)).sum::<f32>().sqrt()/radius;
            let size=(r[15]/radius).ln().abs();
            (off<0.3 && size<0.35).then_some((i,off+size))
        }).min_by(|a,b|a.1.total_cmp(&b.1)).map(|x|x.0)
    }
    pub(in super::super) fn follow(&mut self,q:&wgpu::Queue,items:&wgpu::Buffer,basis:&PortalBasis,scene:&crate::viewer::Scene) {
        let on=crate::devtune::f32("bay_moves",1.)>0.5;
        if !on && self.of.is_empty() {return;}
        for (&tie,h) in scene.tie_home.iter().filter(|_|on) {
            if self.of.contains_key(&tie) {continue;}
            // Middle and size of the tie's own corners: the bodies out there were measured the same way.
            let (mut lo,mut hi)=([f32::MAX;3],[f32::MIN;3]);
            for p in &h.base[0] {for k in 0..3 {lo[k]=lo[k].min(p[k]);hi[k]=hi[k].max(p[k]);}}
            if h.base[0].is_empty() {continue;}
            let mid:[f32;3]=std::array::from_fn(|k|(lo[k]+hi[k])*0.5);
            let far=h.base[0].iter().map(|p|(0..3).map(|k|(p[k]-mid[k]).powi(2)).sum::<f32>()).fold(0.,f32::max).sqrt()/basis.units_per_metre;
            let row=(far>0.).then(||self.find(basis.to_local(mid),far)).flatten().filter(|r|!self.of.values().any(|v|v.0==Some(*r)));
            if let Some(r)=row {eprintln!("winner: sea body {r} follows tie {tie} (radius {far:.2} m)");}
            self.of.insert(tie,(row,None));
        }
        for (tie,(row,last)) in &mut self.of {
            let Some(r)=*row else {continue};
            let want=scene.tie_home.get(tie).filter(|_|on).map(|h|h.want);
            if want==*last {continue;}
            let now=want.map_or(self.rows[r],|a|moved(&self.rows[r],&local(&a,basis)));
            q.write_buffer(items,(r*4*ROW) as u64,bytemuck::cast_slice(&now));
            *last=want;
        }
    }
}
