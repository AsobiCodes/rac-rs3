//! Pages of one level with all but the same picture (a floor tile and its neighbour with another edge) stand side by side; made apart in the
//! packet, they had another kind of material each: one brushed blue metal, the other green stone. Such twins are now both
//! stone, and show their picture's own colour (one eighth in the row number, host own_colour.rs).
//! RAC_TUNE page_twins=0 leaves them. Pages with a loose picture are not touched: they have the mark already.
use super::backend::Data;
const SIDE:[usize;3]=super::page_pics::SIDE;
const N:usize=16;
const STONE:u32=10;
/// Painted, brushed and bare metal.
const METAL:[u32;3]=[3,2,1];
type Look=[[f32;N];N];

/// The picture in 16 x 16 grey points and its mean colour, from one of its small sizes.
fn look(bank:&[u8],side:usize,layer:usize)->Option<(Look,[f32;3])> {
    let whole:usize=(0..8).map(|k|4*(side>>k).pow(2)).sum();
    let level=(0..8).rev().find(|&k|side>>k>=N)?;
    let (n,skip)=(side>>level,(0..level).map(|k|4*(side>>k).pow(2)).sum::<usize>());
    let b=bank.get(layer*whole+skip..layer*whole+skip+4*n*n)?;
    let across:Vec<_>=(0..N).map(|i|super::page_pics::taps(n,N,i)).collect();
    let (mut grey,mut mean)=([[0.;N];N],[0f32;3]);
    for y in 0..N {for x in 0..N {
        let (mut sum,mut all)=([0f32;3],0f32);
        for &(j,a) in &across[y] {for &(i,c) in &across[x] {
            for k in 0..3 {sum[k]+=f32::from(b[4*(j*n+i)+k])*a*c;}
            all+=a*c;
        }}
        for k in 0..3 {sum[k]/=all.max(1e-6);mean[k]+=sum[k]/(N*N) as f32;}
        grey[y][x]=(sum[0]+sum[1]+sum[2])/3.;
    }}
    Some((grey,mean))
}
/// The same drawing: like colours, and the points agree but for the outermost two rows and columns, where tiles differ by their edge.
fn same(a:&(Look,[f32;3]),b:&(Look,[f32;3]))->bool {
    if (0..3).any(|k|(a.1[k]-b.1[k]).abs()>8.) {return false;}
    let at=2..N-2;
    let points:Vec<[f32;2]>=at.clone().flat_map(|y|at.clone().map(move |x|[a.0[y][x],b.0[y][x]])).collect();
    let n=points.len() as f32;
    let m=[0,1].map(|k|points.iter().map(|p|p[k]).sum::<f32>()/n);
    let sum=|i:usize,j:usize|points.iter().map(|p|(p[i]-m[i])*(p[j]-m[j])).sum::<f32>();
    // Plain surfaces have no drawing to compare: a spread below one step says nothing.
    sum(0,0)>n && sum(1,1)>n && sum(0,1)>0.88*(sum(0,0)*sum(1,1)).sqrt()
}
pub(super) fn level(g:&mut Data) {
    if crate::devtune::f32("page_twins",1.)<0.5 {return;}
    let word=|g:&Data,i:usize|g["pages"].get(4*i..4*i+4).map_or(0.,|b|f32::from_le_bytes(b.try_into().unwrap()));
    let count=g["pages"].len()/32;
    let list:Vec<_>=(0..count).filter_map(|p|{
        let [bank,layer,kind,mark,row]=[0,1,2,3,7].map(|k|word(g,8*p+k));
        if !(0. ..=2.).contains(&bank) || layer<0. || !(kind as u32==STONE || METAL.contains(&(kind as u32))) || row<1. || row.fract()!=0. || mark>0. {return None;}
        Some((p,kind as u32,look(g.get(&format!("bank{bank}"))?,SIDE[bank as usize],layer as usize)?))
    }).collect();
    let mut twins=std::collections::BTreeSet::new();
    for a in list.iter().filter(|a|a.1==STONE) {for b in list.iter().filter(|b|b.1!=STONE) {
        if same(&a.2,&b.2) {twins.extend([a.0,b.0]);}
    }}
    let Some(pages)=g.get_mut("pages") else {return;};
    for &p in &twins {
        let row=f32::from_le_bytes(pages[32*p+28..32*p+32].try_into().unwrap());
        pages[32*p+8..32*p+12].copy_from_slice(&(STONE as f32).to_le_bytes());
        pages[32*p+28..32*p+32].copy_from_slice(&(row+0.125).to_le_bytes());
    }
    if !twins.is_empty() {eprintln!("winner: floor pages of one picture, now one kind: {twins:?}");}
}
