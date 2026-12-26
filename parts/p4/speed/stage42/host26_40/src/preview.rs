//! Optional inspection of the complete lighting program. The filename
//! follows the final source so incompatible permutations cannot collide by
//! level number alone. No shader I/O or hashing on a normal launch.
use std::io::Write;
use wgpu::{Device, ErrorFilter, ShaderModule, ShaderModuleDescriptor, ShaderSource};

pub(super) fn load(device:&Device,code:&str)->Option<ShaderModule>{
    let dir=std::env::var_os("RAC_WGSL_DIR").filter(|p| !p.is_empty())?;
    let dir=std::path::Path::new(&dir);
    let id=code.bytes().fold(0xcbf2_9ce4_8422_2325u64,|h,b|(h^u64::from(b)).wrapping_mul(0x100_0000_01b3));
    let path=dir.join(format!("lighting_{id:016x}.wgsl"));
    let candidate=match std::fs::read_to_string(&path) {
        Ok(s) if s==code=>return None,
        Ok(s)=>s,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
            std::fs::create_dir_all(dir).ok()?;
            let mut out=std::fs::File::create_new(&path).ok()?;
            out.write_all(code.as_bytes()).ok()?;
            eprintln!("Lighting preview written to {}",path.display());
            return None;
        }
        Err(e)=>{
            eprintln!("Lighting preview {} unavailable, using built-in code. {e}",path.display());
            return None;
        }
    };
    // The file is the text before the size step of `programs::shader`: without this a trial below 2560 x 1440 puts all light in the wrong place.
    let candidate=super::extent::shader(&candidate).unwrap_or(candidate);
    let validation=device.push_error_scope(ErrorFilter::Validation);
    let internal=device.push_error_scope(ErrorFilter::Internal);
    let module=device.create_shader_module(ShaderModuleDescriptor{
        label:Some("lighting preview"),source:ShaderSource::Wgsl(candidate.into()),
    });
    let bad=pollster::block_on(internal.pop());
    let refused=pollster::block_on(validation.pop());
    if let Some(e)=bad.or(refused) {
        eprintln!("Lighting preview {} rejected. Using built-in code. {e}",path.display());
        return None;
    }
    eprintln!("Lighting preview active from {}",path.display());
    Some(module)
}

/// Find-out: the labelled programs outside the lighting (`ordered` = lake and effects, `pool coverage`, `open water`) as files of
/// `RAC_WGSL_DIR`: written there when missing, read from there when present. Nothing without that folder.
pub(super) fn named<'a>(label:Option<&str>,source:ShaderSource<'a>)->ShaderSource<'a>{
    let (Some(name),Some(dir))=(label,std::env::var_os("RAC_WGSL_DIR").filter(|p| !p.is_empty())) else {return source};
    let ShaderSource::Wgsl(code)=source else {return source};
    let path=std::path::Path::new(&dir).join(format!("host_{}.wgsl",name.replace(' ',"_")));
    match std::fs::read_to_string(&path) {
        Ok(s) if s!=*code => {eprintln!("Program preview active from {}",path.display()); ShaderSource::Wgsl(s.into())}
        Ok(_) => ShaderSource::Wgsl(code),
        Err(_) => {let _=std::fs::write(&path,code.as_bytes()); ShaderSource::Wgsl(code)}
    }
}
