//! A packet sidecar signed against both the base geometry table and compiler
//! provenance. Keep all original offsets stable for costumes and overlays.
use super::backend::Data;
use crate::viewer::gpu::coverage;
pub(super) struct Sources {
    original:usize,lines:String,extra:Vec<u8>,
}
pub(super) fn read(level:usize,g:&Data)->Option<Sources>{
    if !coverage::enabled() && !coverage::logging(){return None;}
    let root=std::path::PathBuf::from(std::env::var_os("RAC_GF_SOURCES")?);
    let stamp=crc32fast::hash(&g["instances"]);
    let variant=root.join(format!("{level:02}-{stamp:08x}.bin"));
    let path=if crate::slim::is_file(&variant){variant}else{root.join(format!("{level:02}.bin"))};
    crate::refused::check(&path,parse(&path,stamp,g),"does not belong to this packet (check numbers or length): the level is drawn the slower way")
}
fn parse(path:&std::path::Path,stamp:u32,g:&Data)->Option<Sources>{
    if crate::slim::size(path).ok()?>64<<20{return None;}
    let raw=crate::slim::read(path).ok()?;
    let header=raw.get(..24)?;
    let get=|i:usize|u32::from_le_bytes(header[i..i+4].try_into().unwrap());
    let original=get(12) as usize;
    let more=get(16) as usize;
    if &header[..4]!=b"GF02" || get(4)!=stamp ||
        get(8)!=crc32fast::hash(g.get("instances.tsv")?) || original*96!=g["instances"].len() ||
        get(20)!=crc32fast::hash(&raw[24..]) {return None;}
    let at=raw.len().checked_sub(more*96)?;
    let lines=std::str::from_utf8(raw.get(24..at)?).ok()?.to_owned();
    if lines.lines().count()!=original+more{return None;}
    Some(Sources{original,lines,extra:raw[at..].to_vec()})
}
impl Sources {
    pub(super) fn extend(self,d:&wgpu::Device,g:&mut Data)->Option<()> {
        let mut table=String::from("instance\tasset\tmesh\tplacement\tpiece\n");
        let mut lines=self.lines.split_inclusive('\n');
        table.extend(lines.by_ref().take(self.original));
        let n=g["instances"].len()/96;
        if coverage::enabled() && !self.extra.is_empty(){
            for id in self.original..n {table.push_str(&format!("{id}\tfixture\t-\t-\t-\n"));}
            let mut add=vec![0u32;g["batches"].len()/16];
            for (i,(a,line)) in self.extra.chunks_exact(96).zip(lines).enumerate(){
                let row:[f32;24]=bytemuck::pod_read_unaligned(a);
                if !row.iter().all(|v|v.is_finite()) || row[15].fract()!=0. || row[15]<0. ||
                    row[22]!=1. || row[23]!=0. || row[16..19].iter().any(|v|*v<0.) {return None;}
                *add.get_mut(row[15] as usize)?+=1;
                table.push_str(&format!("{}\t{}",n+i,line.split_once('\t')?.1));
            }
            let mut inserted=0;
            for (b,amount) in g.get_mut("batches")?.chunks_exact_mut(16).zip(&add){
                let base=u32::from_le_bytes(b[12..].try_into().ok()?);
                b[12..].copy_from_slice(&base.checked_add(inserted)?.to_le_bytes());
                inserted+=amount;
            }
            let h:&mut [u32]=bytemuck::try_cast_slice_mut(g.get_mut("counts")?).ok()?;
            h[0]=h[0].checked_add(inserted)?;
            h[2]=h[2].checked_add(inserted)?;
            if !super::packet::fits(d,h[1] as u64,h[2] as u64) ||
                h[0] as u64*96>d.limits().max_storage_buffer_binding_size as u64{return None;}
            g.get_mut("instances")?.extend(self.extra);
            super::packet::spans(g)?;
            eprintln!("GF_APPEND {inserted} placements from source compaction");
        }
        g.insert("instances.tsv".into(),table.into_bytes());
        Some(())
    }
}

pub(super) fn prepare(level:usize,dir:&std::path::Path,geometry:&mut Data)->Option<Sources>{
    if !coverage::enabled() && !coverage::logging(){return None;}
    for name in ["instances.tsv","catalog.tsv"] {
        if let Some(text)=super::packet::text(&dir.join(name),64<<20) {
            geometry.insert(name.into(),text.into_bytes());
        } else {
            // [P83 INSTALL] Every packet has both tables. Without them the only sign was a general line and a slower level.
            crate::refused::note(&dir.join(name),"missing or not readable: the level is drawn the slower way");
        }
    }
    read(level,geometry)
}
