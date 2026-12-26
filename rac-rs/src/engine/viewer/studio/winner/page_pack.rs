//! Loose pictures of the scenery (page_pics.rs, page_relief.rs) in a ready-made form: one `pages.pack` for the folder of a map, each picture
//! scaled and packed for the card with its smaller sizes (colour BC7, relief BC5), so that a map with 60 of them opens as fast as one without
//! (from the PNGs it took 15 to 25 s more). The PNGs stay the source: a pack counts for a picture only while name, size and date of its files,
//! or their check sums, are the ones it was made from. Beside the PNGs lies the pack that was delivered; the game keeps its own ones in the
//! player's cache folder and makes what is missing beside the game (make.rs), with the old pictures until the next visit of the map.
//! A folder with a pack and no PNG at all is a delivery without its sources: every row of that pack counts (`alone`).
//! Form: MAGIC, u32 size and u32 CRC of the head, head (`Row`s), then the pictures: colour 512, colour 1280, relief.
use std::{collections::HashMap,fs::File,path::{Path,PathBuf},time::UNIX_EPOCH};
use super::{backend::page_relief as host,page_relief::PARTS};
use crate::texpack::bc7dec;
pub(super) mod make;

/// Another number at the end = another way of making them: older packs are made again.
const MAGIC:&[u8;8]=b"RACPAGE1";
pub(super) const NAME:&str="pages.pack";
/// BC7 bytes of a picture of `side` with its eight sizes.
pub(super) const fn bytes(side:usize)->usize {
    let (mut sum,mut k)=(0,0);
    while k<8 {let n=(side>>k).div_ceil(4);sum+=16*n*n;k+=1;}
    sum
}
pub(super) const SMALL:usize=bytes(512);
const _:()=assert!(bytes(1280)==host::PAINT);

/// One PNG as it was when the pack was made: bytes, milliseconds since 1970, CRC. No bytes = there is none.
#[derive(Clone,Copy,Default,Debug,PartialEq)]
pub(super) struct Mark {pub size:u64,pub time:i64,pub crc:u32}
#[derive(Clone,Default,Debug,PartialEq)]
pub(super) struct Row {
    pub name:String,
    /// Of the colour picture, and whether it is cut out.
    pub wide:u32,pub high:u32,pub holes:bool,
    /// Colour, normal, height, roughness.
    pub from:[Mark;4],
    pub at:u64,
    /// Bytes of the three pictures and the CRC of all of them. No relief without a normal picture.
    pub len:[u32;3],pub crc:u32,
}
/// How far a row stands for the files that lie there now: `Unsure` = only the dates differ (a copy, an installation).
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(super) enum Fit {Yes,Unsure,No}

pub(super) struct Pack {pub file:PathBuf,pub rows:HashMap<String,Row>}

fn head(rows:&[Row])->Vec<u8> {
    let mut o=(rows.len() as u32).to_le_bytes().to_vec();
    for r in rows {
        o.push(r.name.len() as u8);o.extend(r.name.as_bytes());
        o.extend(r.wide.to_le_bytes());o.extend(r.high.to_le_bytes());o.push(r.holes.into());
        for m in &r.from {o.extend(m.size.to_le_bytes());o.extend(m.time.to_le_bytes());o.extend(m.crc.to_le_bytes());}
        o.extend(r.at.to_le_bytes());
        for n in r.len {o.extend(n.to_le_bytes());}
        o.extend(r.crc.to_le_bytes());
    }
    o
}
struct Words<'a>(&'a [u8]);
impl<'a> Words<'a> {
    fn take(&mut self,n:usize)->Option<&'a [u8]> {let (a,b)=self.0.split_at_checked(n)?;self.0=b;Some(a)}
    fn u32(&mut self)->Option<u32> {Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))}
    fn u64(&mut self)->Option<u64> {Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))}
}
fn rows(d:&[u8],whole:u64)->Option<HashMap<String,Row>> {
    let mut w=Words(d);
    let mut out=HashMap::new();
    for _ in 0..w.u32()? {
        let n=w.take(1)?[0] as usize;
        let mut r=Row{name:std::str::from_utf8(w.take(n)?).ok()?.to_owned(),wide:w.u32()?,high:w.u32()?,holes:w.take(1)?[0]!=0,..Row::default()};
        for m in &mut r.from {*m=Mark{size:w.u64()?,time:w.u64()? as i64,crc:w.u32()?};}
        r.at=w.u64()?;
        for n in &mut r.len {*n=w.u32()?;}
        r.crc=w.u32()?;
        let right=r.len[0] as usize==SMALL && r.len[1] as usize==host::PAINT && [0,2*host::LAYER].contains(&(r.len[2] as usize));
        if !right || r.at.checked_add(r.len.iter().map(|&n|u64::from(n)).sum())?>whole {return None;}
        out.insert(r.name.clone(),r);
    }
    Some(out)
}
fn read_at(f:&File,to:&mut [u8],at:u64)->Option<()> {
    #[cfg(windows)]
    {
        let (mut to,mut at)=(to,at);
        while !to.is_empty() {
            let n=std::os::windows::fs::FileExt::seek_read(f,to,at).ok().filter(|&n|n>0)?;
            to=&mut to[n..];at+=n as u64;
        }
        Some(())
    }
    #[cfg(unix)]
    {std::os::unix::fs::FileExt::read_exact_at(f,to,at).ok()}
}
impl Pack {
    pub fn open(file:PathBuf)->Option<Self> {
        let f=File::open(&file).ok()?;
        let whole=f.metadata().ok()?.len();
        let mut a=[0;16];
        read_at(&f,&mut a,0)?;
        if a[..8]!=*MAGIC {return None;}
        let (n,crc)=(u32::from_le_bytes(a[8..12].try_into().ok()?),u32::from_le_bytes(a[12..].try_into().ok()?));
        if u64::from(n)>whole.min(64<<20) {return None;}
        let mut d=vec![0;n as usize];
        read_at(&f,&mut d,16)?;
        let rows=(crc32fast::hash(&d)==crc).then(||rows(&d,whole)).flatten();
        if rows.is_none() {eprintln!("page pack: {} is damaged, left out",file.display());}
        Some(Self{file,rows:rows?})
    }
}
/// The colour at 512 with its sizes, at 1280, and the relief (empty: none), each into its place. None: damaged.
fn load(f:&File,r:&Row,small:&mut [u8],paint:&mut [u8],relief:&mut [u8])->Option<()> {
    let [a,b,_]=r.len.map(u64::from);
    read_at(f,small,r.at)?;read_at(f,paint,r.at+a)?;read_at(f,relief,r.at+a+b)?;
    let mut h=crc32fast::Hasher::new();
    for d in [&*small,&*paint,&*relief] {h.update(d);}
    (h.finalize()==r.crc).then_some(())
}
/// BC7 with its eight sizes as plain colours.
fn plain(d:&[u8],side:usize)->Vec<u8> {
    let (mut out,mut at)=(Vec::with_capacity(side*side*6),0);
    for k in 0..8 {
        let (n,blocks)=(side>>k,(side>>k).div_ceil(4));
        out.extend(bc7dec::decode_level(n as u32,n as u32,&d[at..at+16*blocks*blocks]).unwrap_or_default());
        at+=16*blocks*blocks;
    }
    out
}

pub(super) fn on()->bool {crate::devtune::f32("page_pack",1.)>0.5}
/// Hidden test runs wait for what is not ready, so that a look at new pictures shows them; a player never waits.
fn wait()->bool {
    let hidden=std::env::var("RAC_TEST_WINDOW").is_ok_and(|v|v=="hidden");
    crate::devtune::f32("page_wait",if hidden {1.} else {0.})>0.5
}

/// The PNGs of a folder: size and date by file name. One listing, no file is opened.
pub(super) fn listing(folder:&Path)->HashMap<String,(u64,i64)> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| {
        let name=e.file_name().into_string().ok().filter(|n|n.ends_with(".png"))?;
        let m=e.metadata().ok().filter(|m|m.is_file())?;
        let time=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map_or(0,|t|t.as_millis() as i64);
        Some((name,(m.len(),time)))
    }).collect()
}
/// The pictures of a folder that was delivered as its pack only: name, and the PNG it was made from. None when the pack is missing or damaged.
pub(super) fn alone(folder:&Path)->Vec<(String,PathBuf)> {
    if !on() {return Vec::new();}
    Pack::open(folder.join(NAME)).into_iter().flat_map(|p|p.rows.into_keys()).map(|n|{let f=folder.join(format!("{n}.png"));(n,f)}).collect()
}
pub(super) fn parts(name:&str)->[String;4] {["",PARTS[0],PARTS[1],PARTS[2]].map(|p|format!("{name}{p}.png"))}
/// What was read again because only the dates were others: size, date and CRC by file name, a small list in the cache folder.
pub(super) type Seen=HashMap<String,Mark>;
pub(super) fn fit(r:&Row,now:&HashMap<String,(u64,i64)>,seen:&Seen)->Fit {
    let mut all=Fit::Yes;
    for (file,m) in parts(&r.name).iter().zip(r.from) {
        let &(size,time)=now.get(file).unwrap_or(&(0,0));
        if size!=m.size {return Fit::No;}
        // Archives keep dates to two seconds.
        if size==0 || time.abs_diff(m.time)<=2000 {continue;}
        match seen.get(file).filter(|s|s.size==size && s.time==time) {
            Some(s) if s.crc==m.crc=>{}
            Some(_)=>return Fit::No,
            None=>all=Fit::Unsure,
        }
    }
    all
}
/// What the game made itself for a folder: the pack and the list of what was read again.
pub(super) fn kept(folder:&Path)->(PathBuf,PathBuf) {
    let dir=std::env::var_os("RAC_GSGPU_CACHEDIR").map(PathBuf::from).unwrap_or_else(crate::pcopts::player_dir).join("pages");
    let whole=std::path::absolute(folder).unwrap_or_else(|_|folder.to_path_buf());
    let text=whole.to_string_lossy().to_lowercase().replace('/',"\\");
    // The map's number, for whoever looks into the folder.
    let map=whole.parent().and_then(|p|p.file_name()).map_or_else(String::new,|n|n.to_string_lossy().into_owned());
    let name=format!("{map}_{:08x}",crc32fast::hash(text.as_bytes()));
    (dir.join(format!("{name}.pack")),dir.join(format!("{name}.seen")))
}
pub(super) fn seen(file:&Path)->Seen {
    std::fs::read_to_string(file).unwrap_or_default().lines().filter_map(|l| {
        let mut w=l.split('\t');
        Some((w.next()?.to_owned(),Mark{size:w.next()?.parse().ok()?,time:w.next()?.parse().ok()?,crc:w.next()?.parse().ok()?}))
    }).collect()
}

/// A folder of a map with what is ready for it.
/// `alone`: no PNG lies there, the delivered pack stands for itself.
pub(super) struct Shelf {packs:Vec<(Pack,File)>,now:HashMap<String,(u64,i64)>,seen:Seen,alone:bool}
/// A picture that is ready.
pub(super) struct Found<'a> {pub row:&'a Row,file:&'a File}
impl Shelf {
    fn open(folder:&Path)->Self {
        let (own,list)=kept(folder);
        let now=listing(folder);
        let alone=now.is_empty();
        let packs=[Some(folder.join(NAME)),(!alone).then_some(own)].into_iter().flatten().filter_map(Pack::open).filter_map(|p|{let f=File::open(&p.file).ok()?;Some((p,f))}).collect();
        Self{packs,now,seen:seen(&list),alone}
    }
    fn best(&self,name:&str)->(Fit,Option<Found<'_>>) {
        let mut unsure=None;
        for (p,file) in &self.packs {
            let Some(row)=p.rows.get(name) else {continue;};
            match if self.alone {Fit::Yes} else {fit(row,&self.now,&self.seen)} {
                Fit::Yes=>return (Fit::Yes,Some(Found{row,file})),
                Fit::Unsure if unsure.is_none()=>unsure=Some(Found{row,file}),
                _=>{}
            }
        }
        if unsure.is_some() {(Fit::Unsure,unsure)} else {(Fit::No,None)}
    }
    pub fn get(&self,name:&str)->Option<Found<'_>> {self.best(name).1}
    /// The packs for `names`. What is not ready, or only seems to be, is made or looked at beside the game.
    pub fn with(folder:&Path,names:&[String])->Self {
        let s=Self::open(folder);
        let fits:Vec<_>=names.iter().map(|n|s.best(n).0).collect();
        // Without a PNG there is nothing to make a missing one from.
        if s.alone || fits.iter().all(|f|*f==Fit::Yes) {return s;}
        let (missing,unsure)=(fits.iter().filter(|f|**f==Fit::No).count(),fits.iter().filter(|f|**f==Fit::Unsure).count());
        eprintln!("page pack: {}: {missing} of {} pictures are not ready, {unsure} have another date",folder.display(),names.len());
        if missing>0 && wait() {
            let (to,list)=kept(folder);
            make::folder(folder,&to,Some(&list),8);
            return Self::open(folder);
        }
        make::later(folder);
        s
    }
}
impl Found<'_> {
    /// The colour for a page of `side` in plain colours, and nothing else.
    pub fn colour(&self,side:usize)->Option<Vec<u8>> {
        let (mut small,mut paint,mut relief)=(vec![0;SMALL],vec![0;host::PAINT],vec![0;self.row.len[2] as usize]);
        load(self.file,self.row,&mut small,&mut paint,&mut relief)?;
        Some(match side {1280=>plain(&paint,1280),_=>sized(&small,side)})
    }
    /// Colour and relief for the card into their places; gives the colour in plain colours for the page of `side` the picture stands on.
    pub fn whole(&self,side:usize,paint:&mut [u8],relief:&mut [u8])->Option<Vec<u8>> {
        let mut small=vec![0;SMALL];
        load(self.file,self.row,&mut small,paint,relief)?;
        Some(if side==1280 {plain(paint,1280)} else {sized(&small,side)})
    }
}
/// 512 as it is; 128 = its smaller sizes, and two more.
fn sized(small:&[u8],side:usize)->Vec<u8> {
    let mut all=plain(small,512);
    if side==512 {return all;}
    all.drain(..4*(512*512+256*256));
    for n in [4usize,2] {
        let last=all[all.len()-4*n*n..].to_vec();
        for i in 0..n*n/4 {
            let at=2*(i/(n/2))*n+2*(i%(n/2));
            for c in 0..4 {all.push(([at,at+1,at+n,at+n+1].iter().map(|p|u32::from(last[4*p+c])).sum::<u32>()/4) as u8);}
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_row_counts_while_its_files_are_the_same() {
        let m=|size,time,crc|Mark{size,time,crc};
        let r=Row{name:"0e".into(),from:[m(10,5000,1),m(20,5000,2),Mark::default(),Mark::default()],len:[SMALL as u32,host::PAINT as u32,0],..Row::default()};
        let now=|a,b,t|HashMap::from([("0e.png".to_owned(),(a,t)),("0e_normal.png".to_owned(),(b,5000))]);
        let mut seen=Seen::new();
        assert_eq!(fit(&r,&now(10,20,6000),&seen),Fit::Yes);
        assert_eq!(fit(&r,&now(11,20,5000),&seen),Fit::No);
        assert_eq!(fit(&r,&now(10,20,90000),&seen),Fit::Unsure);
        seen.insert("0e.png".into(),m(10,90000,1));
        assert_eq!(fit(&r,&now(10,20,90000),&seen),Fit::Yes);
        seen.insert("0e.png".into(),m(10,90000,7));
        assert_eq!(fit(&r,&now(10,20,90000),&seen),Fit::No);
        let d=head(std::slice::from_ref(&r));
        assert_eq!(rows(&d,1<<30).unwrap()["0e"],r);
        assert!(rows(&d,1000).is_none() && rows(&d[..d.len()-1],1<<30).is_none());
    }
    #[test]
    fn the_smallest_bank_has_eight_sizes() {assert_eq!(sized(&vec![0;SMALL],128).len(),(0..8).map(|k|4*(128usize>>k).pow(2)).sum::<usize>());}
}
