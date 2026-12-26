//! Makes the packs of page_pack.rs: for the delivery all maps at once (`--page-packs`), for loose files of the player one folder after the other
//! beside the game.
use super::{*,super::{page_pics,page_relief}};
use crate::texpack::{bc7enc,png};
use std::{collections::HashSet,io::{Seek,SeekFrom,Write},sync::Mutex};

/// BC7 of a chain in plain colours (`page_pics::chain`).
fn packed(all:&[u8],side:usize)->Vec<u8> {
    let (mut out,mut at)=(Vec::with_capacity(bytes(side)),0);
    for k in 0..8 {
        let n=side>>k;
        out.extend(bc7enc::encode_level(n,n,all[at..at+4*n*n].as_chunks::<4>().0));
        at+=4*n*n;
    }
    out
}
struct Made {row:Row,data:[Vec<u8>;3]}
/// One picture with its partners. None: the colour cannot be read.
fn one(dir:&Path,name:&str,now:&HashMap<String,(u64,i64)>)->Option<Made> {
    let mut from=[Mark::default();4];
    let mut raw:[Vec<u8>;4]=Default::default();
    for ((file,m),raw) in parts(name).iter().zip(&mut from).zip(&mut raw) {
        let Some(&(_,time))=now.get(file) else {continue;};
        *raw=std::fs::read(dir.join(file)).ok()?;
        *m=Mark{size:raw.len() as u64,time,crc:crc32fast::hash(raw)};
    }
    let [colour,normal,height,rough]=&raw;
    let image=png::load(colour).map_err(|e|eprintln!("page pack: {name}.png left out: {e}")).ok()?;
    let (w,h)=(image.w as usize,image.h as usize);
    let rgba=image.levels.first().filter(|l|w>0 && h>0 && l.len()==4*w*h)?;
    let holes=page_pics::cut_out(rgba);
    let (big,small)=rayon::join(||packed(&page_pics::chain(rgba,w,h,1280),1280),||packed(&page_pics::chain(rgba,w,h,512),512));
    drop(image);
    let part=|raw:&Vec<u8>,k:usize|if raw.is_empty() {None} else {page_relief::picture(raw,&format!("{name}{}",PARTS[k]))};
    let (normal,(height,rough))=rayon::join(||part(normal,0),||rayon::join(||part(height,1),||part(rough,2)));
    let relief=normal.map_or_else(Vec::new,|n|page_relief::pack(n,height,rough));
    let data=[small,big,relief];
    let mut sum=crc32fast::Hasher::new();
    for d in &data {sum.update(d);}
    Some(Made{row:Row{name:name.into(),wide:w as u32,high:h as u32,holes,from,at:0,len:[0,1,2].map(|i|data[i].len() as u32),crc:sum.finalize()},data})
}

/// Fills up the pack `to` for `dir`: pictures that a pack holds already are taken over (from `to`) or left out (from the one beside the PNGs),
/// `many` are made at a time. Gives how many are new and how many it could not make.
/// `list`: where the check sums of files with another date are kept.
pub(in super::super) fn folder(dir:&Path,to:&Path,list:Option<&Path>,many:usize)->(usize,usize) {
    use rayon::prelude::*;
    static ONE:Mutex<()>=Mutex::new(());
    let _one=ONE.lock().unwrap_or_else(|e|e.into_inner());
    let began=std::time::Instant::now();
    let now=listing(dir);
    // A pack that was delivered without its PNGs stays as it is.
    if now.is_empty() && to==dir.join(NAME) {return (0,0);}
    let mut seen=list.map(super::seen).unwrap_or_default();
    let beside=dir.join(NAME);
    let packs:Vec<_>=[Some(to.to_path_buf()),(beside!=to).then_some(beside)].into_iter().map(|f|f.and_then(Pack::open)).collect();
    let mut names:Vec<_>=now.keys().filter_map(|n|n.strip_suffix(".png")).filter(|n|!page_relief::partner(n)).map(str::to_owned).collect();
    names.sort();
    // Only the dates are others: the files say whether they are the same.
    for r in names.iter().flat_map(|n|packs.iter().flatten().filter_map(|p|p.rows.get(n))) {
        if fit(r,&now,&seen)!=Fit::Unsure {continue;}
        for file in parts(&r.name) {
            let Some(&(size,time))=now.get(&file) else {continue;};
            if seen.get(&file).is_some_and(|s|s.size==size && s.time==time) {continue;}
            if let Ok(d)=std::fs::read(dir.join(&file)) {seen.insert(file,Mark{size,time,crc:crc32fast::hash(&d)});}
        }
    }
    seen.retain(|f,m|now.get(f)==Some(&(m.size,m.time)));
    if let Some(list)=list.filter(|l|!seen.is_empty() || l.is_file()) {
        let text:String=seen.iter().map(|(f,m)|format!("{f}\t{}\t{}\t{}\n",m.size,m.time,m.crc)).collect();
        let _=list.parent().map(std::fs::create_dir_all);
        let _=std::fs::write(list,text);
    }
    let good=|p:&Option<Pack>,n:&str|p.as_ref().and_then(|p|p.rows.get(n)).filter(|r|fit(r,&now,&seen)==Fit::Yes).cloned();
    let (mut keep,mut make)=(Vec::new(),Vec::new());
    for n in &names {
        if good(&packs[1],n).is_some() {continue;}
        if let Some(r)=good(&packs[0],n) {keep.push(r);} else {make.push(n);}
    }
    if make.is_empty() && packs[0].as_ref().map_or(0,|p|p.rows.len())==keep.len() {return (0,0);}
    if keep.is_empty() && make.is_empty() {let _=std::fs::remove_file(to);return (0,0);}
    // Beside the old one, and in its place only when it is whole.
    let new=to.with_extension("part");
    let _=to.parent().map(std::fs::create_dir_all);
    let old=packs[0].as_ref().and_then(|p|File::open(&p.file).ok());
    let mut rows=Vec::new();
    let mut lost=0;
    let r=(||->std::io::Result<()> {
        let mut out=std::io::BufWriter::with_capacity(1<<20,File::create(&new)?);
        // The head's size hangs on the names alone.
        let all:Vec<Row>=names.iter().map(|n|Row{name:n.clone(),..Row::default()}).collect();
        let mut at=16+head(&all).len() as u64;
        out.write_all(&vec![0;at as usize])?;
        for mut r in keep {
            let mut d=vec![0;r.len.iter().map(|&n|n as usize).sum()];
            if old.as_ref().and_then(|f|read_at(f,&mut d,r.at)).is_none() || crc32fast::hash(&d)!=r.crc {continue;}
            out.write_all(&d)?;
            for (file,m) in parts(&r.name).iter().zip(&mut r.from) {if let Some(&(_,time))=now.get(file) {m.time=time;}}
            r.at=at;at+=d.len() as u64;rows.push(r);
        }
        for some in make.chunks(many.max(1)) {
            let made:Vec<_>=some.par_iter().map(|n|one(dir,n,&now)).collect();
            for m in made {
                let Some(mut m)=m else {lost+=1;continue;};
                m.row.at=at;
                for d in &m.data {out.write_all(d)?;at+=d.len() as u64;}
                rows.push(m.row);
            }
        }
        let h=head(&rows);
        out.seek(SeekFrom::Start(0))?;
        out.write_all(MAGIC)?;
        out.write_all(&(h.len() as u32).to_le_bytes())?;
        out.write_all(&crc32fast::hash(&h).to_le_bytes())?;
        out.write_all(&h)?;
        out.into_inner().map_err(std::io::IntoInnerError::into_error)?.sync_all()
    })();
    drop((old,packs));
    if let Err(e)=r.and_then(|()|std::fs::rename(&new,to)) {
        eprintln!("page pack: {}: {e}",to.display());
        let _=std::fs::remove_file(&new);
        return (0,make.len());
    }
    let new=make.len()-lost;
    eprintln!("page pack: {}: {new} pictures made, {} in it, {lost} cannot be read, {:.1} s",to.display(),rows.len(),began.elapsed().as_secs_f32());
    (new,lost)
}

/// Folders that were worked on in this start of the game: what cannot be made is not tried at every visit.
static ASKED:Mutex<Option<HashSet<PathBuf>>>=Mutex::new(None);
/// Beside the game, a picture at a time on a few threads that only get what nobody else wants.
pub(in super::super) fn later(dir:&Path) {
    if !ASKED.lock().unwrap_or_else(|e|e.into_inner()).get_or_insert_default().insert(dir.to_path_buf()) {return;}
    let dir=dir.to_path_buf();
    let _=std::thread::Builder::new().name("page-packs".into()).spawn(move|| {
        crate::viewer::registry::below_normal();
        sweep(&dir);
        let Ok(pool)=rayon::ThreadPoolBuilder::new().num_threads(4).thread_name(|i|format!("page-packs-{i}")).start_handler(|_|crate::viewer::registry::below_normal()).build() else {return;};
        let (to,list)=kept(&dir);
        pool.install(||folder(&dir,&to,Some(&list),1));
    });
}
/// Packs of folders that are gone: every one has the way to its folder beside it.
fn sweep(dir:&Path) {
    let own=kept(dir).0;
    let Some(all)=own.parent() else {return;};
    let _=std::fs::create_dir_all(all);
    let _=std::fs::write(own.with_extension("from"),dir.to_string_lossy().as_bytes());
    for f in std::fs::read_dir(all).into_iter().flatten().flatten().map(|e|e.path()).filter(|p|p.extension().is_some_and(|e|e=="from")) {
        if std::fs::read_to_string(&f).is_ok_and(|t|!t.is_empty() && !Path::new(&t).is_dir()) {
            for e in ["pack","seen","from"] {let _=std::fs::remove_file(f.with_extension(e));}
        }
    }
}

/// `--page-packs ROOT [OUT]`: for every `ROOT\NN\pages` its pages.pack beside the PNGs, or in `OUT\NN\pages`. Without a window or a card.
pub(in super::super) fn all(root:&Path,out:Option<&Path>)->u8 {
    crate::viewer::registry::program_below_normal();
    let mut maps:Vec<_>=std::fs::read_dir(root).into_iter().flatten().flatten().map(|e|e.path()).filter(|p|p.join("pages").is_dir()).collect();
    maps.sort();
    let many=std::thread::available_parallelism().map_or(4,|n|n.get()).div_ceil(3);
    let (mut new,mut lost)=(0,0);
    for m in &maps {
        let dir=m.join("pages");
        let to=out.zip(m.file_name()).map_or_else(||dir.clone(),|(o,n)|o.join(n).join("pages")).join(NAME);
        let (a,b)=folder(&dir,&to,None,many);
        new+=a;lost+=b;
    }
    println!("page packs: {} maps, {new} pictures made, {lost} not",maps.len());
    u8::from(lost>0 || maps.is_empty())
}
