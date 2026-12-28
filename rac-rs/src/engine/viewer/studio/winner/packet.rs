//! Relocatable, versioned map folders. No external path is accepted from a manifest.
//! An optional station folder distinguishes two live rigs in the same room.
use super::backend::{Data,piece};
use std::path::{Path,PathBuf};
pub(super) fn folder(root:&Path,level:usize)->Option<PathBuf>{
    let base=root.join(format!("{level:02}"));
    if let Ok(key)=std::env::var("RAC_STUDIO_VARIANT") {
        if key.len()==4 && key.bytes().all(|v|v.is_ascii_digit()){
            let dir=base.join(key);
            if dir.is_dir(){return Some(dir);}
        }
    }
    base.is_dir().then_some(base)
}
fn words(v:&[u8])->Option<&[u32]>{bytemuck::try_cast_slice(v).ok()}
pub(super) fn text(path:&Path,limit:u64)->Option<String>{
    use std::io::Read;
    let mut s=String::new();
    std::fs::File::open(path).ok()?.take(limit+1).read_to_string(&mut s).ok()?;
    ((s.len() as u64)<=limit).then_some(s)
}
fn read(dir:&Path,key:&str,budget:&mut usize)->Option<Vec<u8>> {
    let path=dir.join(format!("{key}.bin"));
    let len=usize::try_from(crate::slim::size(&path).ok()?).ok()?;
    *budget=budget.checked_sub(len)?;
    let bytes=crate::slim::read(path).ok()?;
    (bytes.len()==len).then_some(bytes)
}
// The renderer builds a CPU list per batch, including for add-on scenery.
// Check each piece before rebasing so offsets cannot cross into another piece.
pub(super) fn spans(a:&Data)->Option<()> {
    let c=words(a.get("counts")?)?;
    let batches=words(a.get("batches")?)?;
    let mut remaining=Vec::with_capacity(c[1] as usize);
    let mut end=0;
    for (i,b) in batches.chunks_exact(4).enumerate() {
        let next=batches.get(4*i+7).copied().unwrap_or(c[2]);
        if b[3]!=end || next>c[2] {return None;}
        remaining.push(next.checked_sub(end)?);
        end=next;
    }
    let slot=|v:u32| {
        let n=f32::from_bits(v);
        (n.is_finite() && n.fract()==0. && n>=0. && n<=c[1] as f32).then_some(n as usize)
    };
    for row in words(a.get("instances")?)?.chunks_exact(24) {
        let first=slot(row[15])?;
        let count=slot(row[22])?;
        for left in remaining.get_mut(first..first.checked_add(count)?)? {
            *left=left.checked_sub(1)?;
        }
    }
    remaining.iter().all(|&n|n==0).then_some(())
}

pub(super) fn fits(d:&wgpu::Device,batches:u64,links:u64)->bool {
    let l=d.limits();
    let cap=l.max_buffer_size.min(u64::from(l.max_storage_buffer_binding_size));
    batches*40<=cap && (links+batches)*4<=cap
}

pub(super) fn check_pages(bytes:&[u8],start:&[u32],count:&[u32])->Option<()> {
    for p in bytemuck::try_cast_slice::<u8,[f32;8]>(bytes).ok()? {
        if !p.iter().all(|v|v.is_finite()) || !matches!(p[0],0.0|1.0|2.0) || p[1].fract()!=0.0 {return None;}
        let i=3+p[0] as usize;
        if !(start[i] as f32..start[i].checked_add(count[i])? as f32).contains(&p[1]) {return None;}
    }
    Some(())
}

pub(super) fn check_room(d:&wgpu::Device,room:&Data)->Option<()> {
    let limits=d.limits();
    let lights=room["lights.bin"].len();
    // Link40 appends finish.bin (13,472 bytes) and at most one profile row.
    if lights<1039*16 || lights%16!=0 || lights+13472+16>limits.max_storage_buffer_binding_size as usize {return None;}
    for (key,volume) in [("irradiance.bin",true),("surfaces.bin",false)] {
        let data=&room[key];
        let [w,h,z,m]:[u32;4]=bytemuck::pod_read_unaligned(data.get(..16)?);
        if w==0 || h==0 || z==0 || m==0 || m>1+w.max(h).ilog2() {return None;}
        if volume {
            if m!=1 || w.max(h).max(z)>limits.max_texture_dimension_3d {return None;}
        } else if w.max(h)>limits.max_texture_dimension_2d || z<2 || z>limits.max_texture_array_layers {return None;}
        let bytes:u64=(0..m).map(|k|u64::from((w>>k).max(1))*u64::from((h>>k).max(1))*u64::from(z)*4).sum();
        if bytes+16!=data.len() as u64 {return None;}
    }
    Some(())
}
fn valid(d:&wgpu::Device,base:&Data,a:&Data,n:&[u32],sizes:&mut [usize;2])->Option<()> {
    let c=words(&a["counts"])?;
    if c.len()!=8 || c[6]!=0 || c[..3].contains(&0) || c[0] as usize*96!=a["instances"].len() ||
        c[1] as usize*16!=a["batches"].len() || c[7] as usize*32!=a["pages"].len() ||
        a["vertices"].len()%32!=0 || a["indices"].len()%12!=0 {return None;}
    let sk=base.get("skin_count").and_then(|b|words(b)).unwrap_or(&[0;7]);
    let cap=d.limits().max_storage_buffer_binding_size as u64;
    let combined=|i:usize|u64::from(n[i])+u64::from(c[i]);
    if !fits(d,combined(1),combined(2)){return None;}
    if combined(7)+u64::from(sk[6])>2048 || combined(0)*96>cap || combined(1)*16>cap || combined(2)*4>cap ||
        combined(0).div_ceil(64)>d.limits().max_compute_workgroups_per_dimension as u64 ||
        combined(1).div_ceil(64)>d.limits().max_compute_workgroups_per_dimension as u64 {return None;}
    for (size,k) in sizes.iter_mut().zip(["vertices","indices"]){
        *size=size.checked_add(a[k].len())?;
        if *size as u64>d.limits().max_buffer_size {return None;}
    }
    for (i,w) in [128usize,512,1280].into_iter().enumerate(){
        let layer=(0..8).map(|k|(w>>k).pow(2)*4).sum::<usize>();
        if combined(i+3)+u64::from(sk[i+3])>u64::from(d.limits().max_texture_array_layers) ||
            a.get(&format!("bank{i}"))?.len()!=layer*c[i+3] as usize {return None;}
    }
    if (!a["remove"].is_empty() && words(&a["remove"])?.iter().any(|&v|v>=n[0])) ||
        words(&a["indices"])?.iter().any(|&v|v as usize>=a["vertices"].len()/32){return None;}
    for b in words(&a["batches"])?.chunks_exact(4){
        if u64::from(b[0])+u64::from(b[1])+u64::from(b[2])>(a["indices"].len()/4) as u64 ||
            b[3]>=c[2] || b[1]%3!=0 || b[2]%3!=0 {return None;}
    }
    spans(a)?;
    for v in bytemuck::try_cast_slice::<u8,[f32;8]>(&a["vertices"]).ok()? {
        if v[3].fract()!=0.0 || !(0.0..c[7] as f32).contains(&v[3]) {return None;}
    }
    check_pages(&a["pages"],&[0;6],c)
}
// A's per-map receipt carries the family cap as textures + margin.
// Only base banks (including the signed rig), mask and the two atlas payloads count.
pub(super) fn family(root:&Path)->Option<&Path>{
    if root.ends_with("winner19") {root.parent()}
    else {root.parent().filter(|p|p.ends_with("chunk19"))?.parent()}
}
pub(super) fn payload(g:&Data,room:&Data)->usize {
    let banks=["bank0","bank1","bank2","mask","skin_bank0","skin_bank1","skin_bank2"];
    banks.iter().filter_map(|&k|g.get(k)).map(Vec::len).sum::<usize>()
        +room["surfaces.bin"].len()+room["irradiance.bin"].len()-32
}
pub(super) fn budget(root:&Path,level:usize)->Option<Option<usize>> {
    let Some(dir)=family(root) else{return Some(None);};
    let receipt=dir.join(format!("{level:02}.ok"));
    let index=dir.join("verified.json");
    let known=matches!(dir.file_name().and_then(|s|s.to_str()),Some("plain"|"Textures"|"Surfaces"));
    let indexed=index.try_exists().ok()?;
    if !known && !indexed && !receipt.try_exists().ok()? {return Some(None);}
    let v=crate::texpack::json::parse(&text(&receipt,64<<10)?).ok()?;
    let fields=|row:&crate::texpack::json::Json| {
        let number=|k:&str| {
            let n=row.get(k)?.as_f64()?;
            (n.fract()==0. && (0.0..=4294967295.0).contains(&n)).then_some(n as usize)
        };
        Some((number("textures")?,number("margin")?))
    };
    let pair=fields(&v)?;
    if known || indexed {
        let table=crate::texpack::json::parse(&text(&index,2<<20)?).ok()?;
        if fields(table.get(&format!("{level:02}"))?)?!=pair {return None;}
    }
    Some(Some(pair.0.checked_add(pair.1)?))
}

pub(super) fn pieces(d:&wgpu::Device,dir:&Path,base:&mut Data)->Option<Vec<std::ops::Range<usize>>>{
    super::page_seams::before(base);
    super::page_pics::level(d,dir,base);
    let list=dir.join("pieces.txt");
    if !list.try_exists().ok()? {super::flat::lay(d,dir,base);super::petals::soften(dir,base);super::skins::dress(d,dir,base);return Some(Vec::new());}
    // Keep only the bounded additions until the whole list validates.
    let mut pending=Vec::new();
    let mut counts=words(&base["counts"])?.to_vec();
    let mut sizes=[base["vertices"].len(),base["indices"].len()];
    let mut budget=512usize<<20;
    let mut seen=std::collections::BTreeSet::new();
    let data=text(&list,64<<10)?;
    for name in data.lines().map(str::trim).filter(|s|!s.is_empty()){
        if !name.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_') || !seen.insert(name) {return None;}
        let path=dir.join("pieces").join(name);
        let mut part=Data::new();
        for key in ["counts","vertices","indices","pages","batches","instances","bank0","bank1","bank2","remove"]{
            part.insert(key.into(),read(&path,key,&mut budget)?);
        }
        super::page_pics::piece(d,dir,name,&mut part);
        super::gone::find(&path,base,&mut part);
        valid(d,base,&part,&counts,&mut sizes)?;
        for (total,&add) in counts.iter_mut().zip(words(&part["counts"])?){
            *total=total.checked_add(add)?;
        }
        pending.push((name,part));
    }
    super::cut::apply(dir,base);
    for (name,_) in &pending {super::cut::apply(&dir.join("pieces").join(name),base);}
    let mut additions=Vec::new();
    for (name,mut part) in pending {
        // A replacement inherits the coverage of the objects it removes.
        // Only additive scenery belongs to the distant extension.
        if part["remove"].is_empty() {
            let first=base["pages"].len()/32;
            additions.push(first..first+part["pages"].len()/32);
        }
        // The paired replacement contract uses removal order for the new
        // placements. Keep the source ID even when a kit replaces every page.
        if !part["remove"].is_empty() && part["instances"].len()/96==part["remove"].len()/4 {
            let at=base["instances"].len()/96;
            let ids=base.entry("source_replacements".into()).or_default();
            for (j,&id) in words(&part["remove"])?.iter().enumerate(){
                ids.extend_from_slice(&id.to_le_bytes());
                ids.extend_from_slice(&((at+j) as u32).to_le_bytes());
            }
        }
        super::page_relief::join(base,&mut part);
        if crate::devtune::f32("pick_layers",0.)>0.5 && std::env::var_os("RAC_PICK").is_some() {
            let from=base["instances"].len()/96;
            let first=base["pages"].len()/32;
            let ids=from..from+part["instances"].len()/96;
            let pages=first..first+part["pages"].len()/32;
            eprintln!("PICK_PIECE {name} rows={ids:?} pages={pages:?} replacements={}",part["remove"].len()/4);
        }
        piece::append_piece(base,part);
        eprintln!("winner: appended {name}");
    }
    super::flat::lay(d,dir,base);
    super::petals::soften(dir,base);
    super::skins::dress(d,dir,base);
    Some(additions)
}

pub(super) fn check_static(level:usize,geometry:&Data,h:&[u32])->Option<()> {
    if (crate::viewer::gpu::coverage::enabled() || matches!(level,8|10)) && h[1]<=65535 {
        let ix:&[u32]=bytemuck::try_cast_slice(&geometry["indices"]).ok()?;
        let nv=geometry["vertices"].len()/32;
        let batches:&[[u32;4]]=bytemuck::try_cast_slice(&geometry["batches"]).ok()?;
        for &[start,count,leaves,_] in batches {
            if count==0 && leaves==0 {continue;}
            let first=start as usize;
            if ix.get(first..first+count as usize+leaves as usize)?.iter().any(|&v|v as usize>=nv){return None;}
        }
    }
    Some(())
}
