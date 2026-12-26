//! Map lighting calibration before the common shoulder and host film.
//! Parameters depend only on illumination and optical distance, never screen coordinates.
pub(super) struct Response(pub [[f32;4];4]);
impl Response {
    pub fn read(level:usize)->Self{
        let neutral=Self([[1.,1.,1.,1.],[0.,0.,0.,1.],[1.,1.,1.,1.],[0.,0.,0.,0.]]);
        let Some(dir)=std::env::var_os("RAC_STUDIO_RESPONSE") else{return neutral;};
        let Ok(src)=std::fs::read_to_string(std::path::PathBuf::from(dir).join(format!("{level:02}.txt"))) else{return neutral;};
        let Ok(values)=src.lines().map(|l|l.split('#').next().unwrap_or(""))
            .flat_map(str::split_ascii_whitespace).map(str::parse::<f32>).collect::<Result<Vec<_>,_>>() else{return neutral;};
        if values.len()!=16 || !values.iter().all(|v|v.is_finite() && v.abs()<=4.) ||
            !(0.5..=2.).contains(&values[3]) || values[15]<0. {return neutral;}
        let mut out=neutral;
        for (row,v) in out.0.iter_mut().zip(values.chunks_exact(4)){row.copy_from_slice(v);}
        eprintln!("winner: calibrated map {level} {:?}",out.0);
        out
    }
}
