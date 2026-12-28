//! Loose pictures for single pages of the scenery: `<sheet_tables>/NN/pages/NAME.png` beside `pieces.txt`. NAME = the page's key in
//! `catalog.tsv` in hex (`0e.png`, `20043.png`) or its number (`p606.png`) for the level itself, or `<piece>-<n>.png` for page n of an added piece. A picture
//! finer than the bank its page lies in gets a new layer in the finest bank it fills. RAC_TUNE page_pics=0 leaves them. They are read from ready-made packs
//! (page_pack.rs); page_pack=0 reads the PNGs themselves, which takes 0.3 to 0.4 s a picture.
mod load_peak;
use super::backend::Data;
use std::{collections::BTreeMap,path::{Path,PathBuf}};
pub(super) const SIDE:[usize;3]=[128,512,1280];

fn number(g:&Data,key:&str,at:usize)->Option<u32> {Some(u32::from_le_bytes(g.get(key)?.get(4*at..4*at+4)?.try_into().ok()?))}
fn linear(v:u8)->f32 {let c=f32::from(v)/255.;if c<=0.04045 {c/12.92} else {((c+0.055)/1.055).powf(2.4)}}
fn coded(v:f32)->u8 {let c=if v<=0.0031308 {v*12.92} else {1.055*v.powf(1./2.4)-0.055};(c*255.+0.5).clamp(0.,255.) as u8}

/// The parts of the source line that one point covers: (first, share) pairs, wrapped at the edge.
pub(super) fn taps(src:usize,dst:usize,i:usize)->Vec<(usize,f32)> {
    let k=src as f32/dst as f32;
    if k<=1. {
        let x=(i as f32+0.5)*k-0.5;
        let a=x.floor();
        let wrap=|v:f32|v.rem_euclid(src as f32) as usize%src;
        return vec![(wrap(a),1.-(x-a)),(wrap(a+1.),x-a)];
    }
    let (a,b)=(i as f32*k,(i+1) as f32*k);
    (a as usize..(b.ceil() as usize).min(src)).map(|j|(j,((j+1) as f32).min(b)-(j as f32).max(a))).filter(|t|t.1>0.).collect()
}
/// All eight sizes of the picture, largest first, averaged in linear light.
pub(super) fn chain(rgba:&[u8],w:usize,h:usize,side:usize)->Vec<u8> {
    use rayon::prelude::*;
    let table:Vec<f32>=(0..=255).map(linear).collect();
    let across:Vec<_>=(0..side).map(|i|taps(w,side,i)).collect();
    let mut now=vec![[0f32;4];side*side];
    now.par_chunks_mut(side).enumerate().for_each(|(y,row)| {
        let down=taps(h,side,y);
        for (x,out) in row.iter_mut().enumerate() {
            let mut sum=[0f32;5];
            for &(j,a) in &down {for &(i,b) in &across[x] {
                let p=&rgba[4*(j*w+i)..4*(j*w+i)+4];
                let k=a*b;
                for c in 0..3 {sum[c]+=table[p[c] as usize]*k;}
                sum[3]+=f32::from(p[3])*k;
                sum[4]+=k;
            }}
            *out=std::array::from_fn(|c|sum[c]/sum[4].max(1e-9));
        }
    });
    let mut out=Vec::new();
    for level in 0..8 {
        let n=side>>level;
        out.extend(now.iter().flat_map(|p|[coded(p[0]),coded(p[1]),coded(p[2]),(p[3]+0.5) as u8]));
        if level==7 {break;}
        let m=n/2;
        now=(0..m*m).map(|i|{let (x,y)=(2*(i%m),2*(i/m));std::array::from_fn(|c|(now[y*n+x][c]+now[y*n+x+1][c]+now[(y+1)*n+x][c]+now[(y+1)*n+x+1][c])/4.)}).collect();
    }
    out
}
/// Holes: more than a point in 500 can be seen through.
pub(super) fn cut_out(rgba:&[u8])->bool {rgba.chunks_exact(4).filter(|p|p[3]<250).count()*500>rgba.len()/4}
/// The bank a page lies in, its layer there, and the finest bank a picture of this size fills.
fn stand(g:&Data,page:usize,w:usize,h:usize)->Option<(usize,usize,usize)> {
    let word=|i:usize|number(g,"pages",8*page+i).map(f32::from_bits);
    let (bank,layer)=(word(0)? as usize,word(1)? as usize);
    if bank>2 {return None;}
    Some((bank,layer,(0..3).rev().find(|&b|w.min(h)>=SIDE[b]).unwrap_or(0).max(bank)))
}
/// The bank `best`, or the one the page lies in when there is no room for one more layer.
fn room(g:&Data,bank:usize,best:usize,layers:u32)->Option<usize> {Some(if best>bank && number(g,"counts",3+best)?<layers {best} else {bank})}
/// A picture with its eight sizes: over the page's old one, or on a new layer of bank `to`.
fn place(g:&mut Data,page:usize,to:usize,bytes:&[u8],new:bool)->Option<()> {
    super::bare_page::strip(g,page,bytes,SIDE[to]);
    let layer=number(g,"pages",8*page+1).map(f32::from_bits)? as usize;
    if !new {
        g.get_mut(&format!("bank{to}"))?.get_mut(layer*bytes.len()..(layer+1)*bytes.len())?.copy_from_slice(bytes);
        return Some(());
    }
    let full=number(g,"counts",3+to)?;
    g.get_mut(&format!("bank{to}"))?.extend(bytes);
    g.get_mut("counts")?[4*(3+to)..4*(4+to)].copy_from_slice(&(full+1).to_le_bytes());
    let row=&mut g.get_mut("pages")?[32*page..32*page+8];
    row[..4].copy_from_slice(&(to as f32).to_le_bytes());
    row[4..].copy_from_slice(&(full as f32).to_le_bytes());
    // Live bodies lie behind the scenery in every bank: their layers move up by one (as in `append_piece`).
    if let Some(skins)=g.get_mut("skin_pages") {
        for p in skins.chunks_exact_mut(32) {
            let f=|b:&[u8]|f32::from_le_bytes(b.try_into().unwrap());
            if f(&p[..4])==to as f32 {let v=f(&p[4..8])+1.;p[4..8].copy_from_slice(&v.to_le_bytes());}
        }
    }
    Some(())
}
/// Straight from the PNG (RAC_TUNE page_pack=0).
fn put(g:&mut Data,page:usize,file:&Path,layers:u32)->Option<(String,bool)> {
    let raw=std::fs::read(file).ok()?;
    let image=crate::texpack::png::load(&raw).ok()?;
    let (w,h)=(image.w as usize,image.h as usize);
    let rgba=image.levels.first()?;
    if w==0 || h==0 || rgba.len()!=w*h*4 {return None;}
    let (bank,_,best)=stand(g,page,w,h)?;
    let to=room(g,bank,best,layers)?;
    place(g,page,to,&chain(rgba,w,h,SIDE[to]),to!=bank)?;
    Some((format!("page {page} of {}, {w} x {h}",SIDE[to]),cut_out(rgba)))
}
/// Pictures that found their page: page, name, file.
type Want=(usize,String,PathBuf);
fn lay(d:&wgpu::Device,dir:&Path,g:&mut Data,wants:Vec<Want>) {
    if wants.is_empty() {return;}
    let layers=d.limits().max_texture_array_layers;
    if super::page_pack::on() {ready(d,dir,g,wants,layers);return;}
    let mut jobs=Vec::new();
    for (page,name,file) in wants {
        let done=put(g,page,&file,layers);
        say(dir,&name,done.as_ref().map(|d|d.0.as_str()));
        if let Some((_,holes))=done {jobs.push(super::page_relief::Job{page,name,file,holes});}
    }
    super::page_relief::add(d,dir,g,jobs);
}
/// The pictures from the packs (page_pack.rs). One with relief goes to the card as BC7 beside its relief, and its page keeps a small copy in
/// the bank it lies in: for the holes, the far picture and whatever reads the banks. The others go into the banks as before.
fn ready(d:&wgpu::Device,dir:&Path,g:&mut Data,wants:Vec<Want>,layers:u32) {
    use rayon::prelude::*;
    let began=std::time::Instant::now();
    let mut by:BTreeMap<PathBuf,Vec<String>>=BTreeMap::new();
    for (_,name,file) in &wants {if let Some(f)=file.parent() {by.entry(f.to_path_buf()).or_default().push(name.clone());}}
    let shelves:BTreeMap<_,_>=by.iter().map(|(f,names)|(f.clone(),super::page_pack::Shelf::with(f,names))).collect();
    // The map's additions come last and win.
    let mut found=BTreeMap::new();
    for (page,name,file) in &wants {
        let Some(f)=file.parent().and_then(|f|shelves[f].get(name)) else {eprintln!("winner: picture {name} is not ready yet, the old one stays");continue;};
        if let Some(s)=stand(g,*page,f.row.wide as usize,f.row.high as usize) {found.insert(*page,(f,name,file,s));} else {say(dir,name,None);}
    }
    let mut uses:std::collections::HashMap<[u8;8],u32>=Default::default();
    for p in g["pages"].chunks_exact(32) {*uses.entry(p[..8].try_into().unwrap()).or_default()+=1;}
    let mut slots=super::page_relief::Slots::take(d,dir,g);
    // Bank, on a new layer of it, layer of the relief, and whether that one is new.
    let mut counts:[u32;3]=std::array::from_fn(|i|number(g,"counts",3+i).unwrap_or(layers));
    let jobs:Vec<_>=found.into_iter().map(|(page,(f,name,file,(bank,_,best)))| {
        let slot=if f.row.len[2]>0 {slots.of(file,name)} else {None};
        // A layer that other pages show too keeps its old picture.
        let shared=uses[&g["pages"][32*page..32*page+8]]>1;
        let to=if slot.is_none() && best>bank && counts[best]<layers {best} else {bank};
        let new=(to!=bank || shared) && counts[to]<layers;
        if new {counts[to]+=1;}
        (page,f,name,to,new,slot)
    }).collect();
    let n=jobs.len();
    if crate::devtune::f32("load_peak",0.)>0.5 {
        load_peak::fill(dir,g,&mut slots,jobs);
    } else {
        let rooms=slots.rooms(&jobs.iter().map(|j|j.5.is_some_and(|s|s.1)).collect::<Vec<_>>());
        let made:Vec<_>=jobs.par_iter().zip(rooms).map(|((_,f,_,to,_,_),room)|match room {
            Some((paint,relief))=>f.whole(SIDE[*to],paint,relief),
            None=>f.colour(SIDE[*to]),
        }).collect();
        for ((page,f,name,to,new,slot),picture) in jobs.into_iter().zip(made) {
            let done=picture.and_then(|p|place(g,page,to,&p,new));
            if done.is_none() {eprintln!("winner: picture {name}: its pack is damaged, the old one stays");continue;}
            say(dir,name,Some(&format!("page {page} of {}, {} x {}",SIDE[to],f.row.wide,f.row.high)));
            if let Some((layer,_))=slot {slots.row(name,page,layer,f.row.holes || f.row.from[2].size==0);}
        }
    }
    slots.give(g);
    if n>0 {eprintln!("winner: {n} pictures from their packs in {:.2} s",began.elapsed().as_secs_f32());}
}
/// Where the loose pictures of a map lie; for trials also `RAC_PAGES_DIR/NN/pages`, taken with the map's own additions.
pub(super) fn folders(dir:&Path)->Vec<PathBuf> {
    let mut out=vec![dir.join("pages")];
    let home=std::env::var_os("RAC_STUDIO_RESPONSE").map(PathBuf::from);
    if let (Some(more),Some(nn))=(std::env::var_os("RAC_PAGES_DIR").filter(|v|!v.is_empty()),dir.file_name()) && home.as_deref()==dir.parent() {
        out.push(Path::new(&more).join(nn).join("pages"));
    }
    out
}
fn wanted(dir:&Path)->Vec<(String,PathBuf)> {
    if crate::devtune::f32("page_pics",1.)<0.5 {return Vec::new();}
    let mut out=Vec::new();
    for f in folders(dir) {
        let mut all:Vec<_>=std::fs::read_dir(&f).into_iter().flatten().flatten().map(|e|e.path()).filter(|p|p.extension().is_some_and(|e|e=="png"))
            .filter_map(|p|Some((p.file_stem()?.to_str()?.to_owned(),p))).collect();
        // Delivered as a pack only: the pack knows the names.
        if all.is_empty() {all=super::page_pack::alone(&f);}
        out.extend(all.into_iter().filter(|(n,_)|!super::page_relief::partner(n)));
    }
    out.sort();
    out
}
/// Is there a picture of this name, as a PNG or in a pack without PNGs?
pub(super) fn has(dir:&Path,name:&str)->bool {
    folders(dir).iter().any(|f|f.join(format!("{name}.png")).is_file()) || wanted(dir).iter().any(|(n,_)|n==name)
}
fn say(dir:&Path,name:&str,done:Option<&str>) {
    match done {
        Some(t)=>eprintln!("winner: picture {name} on {t}"),
        None=>eprintln!("winner: picture {name} of {} has no page here (or cannot be read)",dir.display()),
    }
}
/// Pictures for the level's own pages.
pub(super) fn level(d:&wgpu::Device,dir:&Path,g:&mut Data) {
    super::bare_page::list(g);
    let list:Vec<_>=wanted(dir).into_iter().filter(|(n,_)|!n.contains('-')).collect();
    if list.is_empty() {return;}
    let keys:std::collections::HashMap<u32,usize>=g.get("catalog.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().enumerate()
        .filter_map(|(i,l)|Some((u32::from_str_radix(l.split_whitespace().next()?,16).ok()?,i))).collect();
    // Added pieces have no line in the table; a page number stands for itself with a leading p.
    let count=g["pages"].len()/32;
    let mut wants=Vec::new();
    for (name,file) in list {
        let page=match name.strip_prefix('p') {
            Some(n)=>n.parse().ok(),
            None=>u32::from_str_radix(&name,16).ok().and_then(|k|keys.get(&k).copied()),
        }.filter(|&p|p<count);
        if let Some(p)=page {wants.push((p,name,file));} else {say(dir,&name,None);}
    }
    lay(d,dir,g,wants);
}
/// As for the level's own pages: beside the packet, then the map's additions.
fn homes(dir:&Path)->Vec<PathBuf> {
    let more=std::env::var_os("RAC_STUDIO_RESPONSE").zip(dir.file_name()).map(|(r,nn)|Path::new(&r).join(nn));
    std::iter::once(dir.to_path_buf()).chain(more.filter(|m|m!=dir)).collect()
}
/// The keys `own` finds a picture for.
pub(super) fn keys(dir:&Path)->std::collections::HashSet<u32> {
    homes(dir).iter().flat_map(|dir|wanted(dir)).filter_map(|(n,_)|u32::from_str_radix(&n,16).ok()).collect()
}
/// Pictures for pages made for the disc's own pieces (own.rs): key and page, pairs.
pub(super) fn own(d:&wgpu::Device,dir:&Path,g:&mut Data,keys:&[u32]) {
    for dir in &homes(dir) {
        let wants=wanted(dir).into_iter().filter_map(|(name,file)| {
            let k=u32::from_str_radix(&name,16).ok()?;
            Some((keys.chunks_exact(2).find(|p|p[0]==k)?[1] as usize,name,file))
        }).collect();
        lay(d,dir,g,wants);
    }
}
/// Pictures for bodies that had a palette only (skins.rs): `skin-NAME.png` and the page made for it.
pub(super) fn skins(d:&wgpu::Device,dir:&Path,g:&mut Data,pages:&BTreeMap<String,usize>) {
    let wants=wanted(dir).into_iter().filter_map(|(n,file)|Some((*pages.get(n.strip_prefix("skin-")?)?,n,file))).collect();
    lay(d,dir,g,wants);
}
/// Pictures for the pages of the piece `name`, before it is checked and added.
pub(super) fn piece(d:&wgpu::Device,dir:&Path,name:&str,part:&mut Data) {
    let count=part["pages"].len()/32;
    let mut wants=Vec::new();
    for (n,file) in wanted(dir) {
        let Some(page)=n.strip_prefix(name).and_then(|r|r.strip_prefix('-')) else {continue;};
        if let Some(p)=page.parse::<usize>().ok().filter(|&p|p<count) {wants.push((p,n,file));} else {say(dir,&n,None);}
    }
    lay(d,dir,part,wants);
}
