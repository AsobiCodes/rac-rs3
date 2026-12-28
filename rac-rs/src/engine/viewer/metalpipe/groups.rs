//! Keep the two culling modes beside their two-sided counterpart. All three
//! share vertex and fragment work. Different material groups run independently
//! and are checkpointed separately so a close cannot lose a long cold start.
use crate::viewer::{pipewarm,registry};
use std::sync::Mutex;
#[path="early.rs"]
mod early;

pub(super) struct Job {
    key:String,
    work:Vec<Box<dyn FnOnce()+Send>>,
    room:Option<Box<dyn Fn()->bool+Send>>,
}

/// [P85 FIRST START] The sets a new player needs at once: `shader_sets.txt` in the look folder, one `owner/tag/set` a line (tag in hex), as
/// `RAC_SHADER_USED=1` prints them. None (no file, or `RAC_SHADER_ALL=1`): every set is built before the start, as before.
fn short_list() -> Option<std::collections::HashSet<String>> {
    if std::env::var("RAC_SHADER_ALL").is_ok_and(|v|v=="1") {return None;}
    let file=std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_DIR")?).join("shader_sets.txt");
    let Ok(text)=std::fs::read_to_string(file) else {
        crate::refused::look("shader_sets.txt","every shader is built before the start, a first start takes many minutes");
        return None;
    };
    let list=parse(&text);
    (!list.is_empty()).then_some(list)
}

fn parse(text:&str) -> std::collections::HashSet<String> {
    text.lines().map(str::trim).filter(|l|!l.is_empty() && !l.starts_with('#'))
        .filter_map(|l|{let (owner,rest)=l.split_once('/')?; Some(format!("{}/{rest}",family(owner)))}).collect()
}

/// The culling modes of one material share a job.
fn family(owner:&str) -> String {
    owner.strip_suffix(".moby_cull").map(|s|format!("{s}.moby_pipelines")).unwrap_or_else(||owner.trim_end_matches("_cull").to_string())
}

/// The jobs left for the time after the start, and the device they are for.
static LATER:Mutex<Option<(wgpu::Device,Vec<Job>)>>=Mutex::new(None);
static LEFT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);

/// [P85 FIRST START] Is the scene lighting of map `id` built before the start? Lines `room/ID` of the short list name them; a list without such a
/// line, or no list, means all.
pub(crate) fn room_now(id:u8) -> bool {
    short_list().is_none_or(|l|!l.iter().any(|k|k.starts_with("room/")) || l.contains(&format!("room/{id}")))
}

/// One more job for the time after the start (before `start_later`).
pub(crate) fn add_later(d:&wgpu::Device,key:String,run:impl Fn()->bool+Send+'static) {
    let mut slot=LATER.lock().unwrap_or_else(|e|e.into_inner());
    let (_,jobs)=slot.get_or_insert_with(||(d.clone(),Vec::new()));
    jobs.insert(0,Job{key,work:Vec::new(),room:Some(Box::new(run))});
    LEFT.fetch_add(1,std::sync::atomic::Ordering::AcqRel);
}

/// The program ends: the background begins no further job.
pub(crate) fn stop() {STOP.store(true,std::sync::atomic::Ordering::Release);}
pub(crate) fn stopped()->bool {STOP.load(std::sync::atomic::Ordering::Acquire)}
static STOP:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

/// Sets still to be built in the background.
pub(crate) fn left() -> usize {LEFT.load(std::sync::atomic::Ordering::Acquire)}

/// A card with texture arrays draws ties, shrubs and terrain from `bindless.*`; their `world.*` twins are then only asked for by nobody.
pub(super) static ARRAYS:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

/// In which order the background builds (small first, then the number of the map): plain sets, the scene lighting of the maps as the story goes,
/// the other sets, the ones only fire that casts shadows needs, last what this card does not draw with.
fn rank(key:&str,arrays:bool) -> (u8,u32) {
    if let Some(rest)=key.strip_prefix("room/") {
        return (1,rest.split('/').next().and_then(|n|n.parse().ok()).unwrap_or(99));
    }
    let set=key.rsplit('/').next().and_then(|n|n.parse::<u32>().ok()).unwrap_or(0);
    let twin=["world.shrub","world.tfrag","world.tie"].iter().any(|t|key.starts_with(t));
    if arrays && twin {(4,set)} else if key.ends_with("/0/1") || key.ends_with("/0/0") {(0,set)} else if set&2!=0 {(3,set)} else {(2,set)}
}

/// After the start's list is complete: the rest, on `threads` threads below the game's priority. A set that a frame asks for meanwhile is drawn
/// with another set of its family (`Pipes::get`).
pub(crate) fn start_later(threads:usize) {
    let Some((d,mut jobs))=LATER.lock().unwrap_or_else(|e|e.into_inner()).take() else {return;};
    let arrays=ARRAYS.load(std::sync::atomic::Ordering::Relaxed);
    jobs.sort_by_key(|j|std::cmp::Reverse(rank(&j.key,arrays))); // taken from the end
    let jobs=std::sync::Arc::new(Mutex::new(jobs));
    for i in 0..threads.max(1) {
        let (d,jobs)=(d.clone(),jobs.clone());
        let _=std::thread::Builder::new().name(format!("pipewarm-late-{i}")).spawn(move || {
            crate::viewer::registry::below_normal();
            while !STOP.load(std::sync::atomic::Ordering::Acquire) {
                let Some(_turn)=crate::viewer::build_gate::enter(false) else {break}; // [P89]
                let item=jobs.lock().unwrap_or_else(|e|e.into_inner()).pop();
                let Some(Job{key,work,room})=item else {break};
                let n=work.len()+usize::from(room.is_some());
                if let Some(run)=room {
                    // A scene is several independent pipelines. Do not retain
                    // the gate or a cache while paused. Keep its one ticket.
                    let mut done=false;
                    pipewarm::material(&d,&key,||done=run());
                    if !done {
                        jobs.lock().unwrap_or_else(|e|e.into_inner()).push(Job{key,work,room:Some(run)});
                        continue;
                    }
                } else {
                    pipewarm::material(&d,&key,||for run in work {run();});
                }
                if LEFT.fetch_sub(n,std::sync::atomic::Ordering::AcqRel)==n {
                    eprintln!("shader boot: the sets left for later are complete, {:.1} s",crate::loadlog::secs());
                }
            }
        });
    }
}

pub(super) fn queue(jobs:&mut Vec<Job>, owner:&str, tag:usize, set:usize, run:impl FnOnce()+Send+'static) {
    let name=family(owner);
    // The full tag distinguishes VRS glass and the full-rate coat.
    // Reuse the common first alpha pass through the device registry.
    let key=format!("{name}/{tag:x}/{set}");
    if let Some(job)=jobs.iter_mut().find(|j|j.key==key) {
        job.work.push(Box::new(run));
    } else {
        jobs.push(Job{key,work:vec![Box::new(run)],room:None});
    }
}

/// Threads that make the start's sets.
fn threads()->usize {
    let threads=std::thread::available_parallelism().map_or(2, |n| n.get()*2/3).clamp(1,14);
    // [P83] RAC_TUNE=shader_threads=N: another number of threads (to be measured on a first start).
    match crate::devtune::f32("shader_threads",0.) {n if n>=1. => n as usize,_=>threads}
}

/// The sets of the short list, and `single` (thread name, work) each on a thread of its own, while the start goes on with its other steps
/// (ahead.rs). Nobody joins them: the steps wait in the registry for what they need. Without a short list nothing is begun early.
pub(super) fn ahead(d:&wgpu::Device,mut jobs:Vec<Job>,single:Vec<(&'static str,Box<dyn FnOnce()+Send>)>) {
    let Some(list)=short_list() else {return;};
    jobs=early::split(jobs,&list).0;
    jobs.reverse(); // taken from the end
    for (name,run) in single {
        let _=std::thread::Builder::new().name(name.into()).spawn(move||{registry::uncounted(); run();});
    }
    let n=threads().min(jobs.len());
    let jobs=std::sync::Arc::new(Mutex::new(jobs));
    for i in 0..n {
        let (d,jobs)=(d.clone(),jobs.clone());
        let _=std::thread::Builder::new().name(format!("shader-ahead-set-{i}")).spawn(move || {
            registry::uncounted();
            loop {
                let item=jobs.lock().unwrap_or_else(|e|e.into_inner()).pop();
                let Some(Job{key,work,..})=item else {break};
                pipewarm::material(&d,&key,||for run in work {run();});
            }
        });
    }
}

/// `beside`: large pipelines of later start steps, each on a thread of its own next to the sets; the registry hands them over when their step comes.
pub(super) fn build(d:&wgpu::Device,mut jobs:Vec<Job>,scenes:usize,beside:Vec<Box<dyn FnOnce()+Send+'_>>) {
    if let Some(list)=short_list() {
        let (now,later)=early::split(jobs,&list);
        let n=later.iter().map(|j|j.work.len()).sum::<usize>();
        eprintln!("shader boot: {} of {} jobs before the start, {n} sets later",now.len(),now.len()+later.len());
        LEFT.store(n,std::sync::atomic::Ordering::Release);
        *LATER.lock().unwrap_or_else(|e|e.into_inner())=(n>0).then(||(d.clone(),later));
        jobs=now;
    }
    registry::inventory(jobs.iter().map(|j|j.work.len()).sum(),scenes);
    let threads=threads();
    jobs.reverse();
    let pending=Mutex::new(jobs);
    std::thread::scope(|scope| {
        let drain=|| loop {
            let item=pending.lock().unwrap().pop();
            let Some(Job{key,work,..})=item else {break};
            pipewarm::material(d,&key,||for run in work {run();});
        };
        for (i,run) in beside.into_iter().enumerate() {
            let _=std::thread::Builder::new().name(format!("shader-beside-{i}")).spawn_scoped(scope,run);
        }
        // The render worker participates even if a thread cannot be spawned.
        for i in 1..threads {
            if std::thread::Builder::new().name(format!("shader-boot-{i}"))
                .spawn_scoped(scope,drain).is_err(){break;}
        }
        drain();
    });
}

#[cfg(test)]
mod order_tests {
    use super::rank;

    #[test]
    fn plain_sets_then_the_maps_in_story_order_then_the_rest() {
        let mut k=["world.tie_pipelines/0/1","bindless.tie/0/7","room/12/0","props.moby_pipelines/40/1","room/4/1","bindless.tie/0/1"];
        k.sort_by_key(|k|rank(k,true));
        assert_eq!(k,["bindless.tie/0/1","room/4/1","room/12/0","props.moby_pipelines/40/1","bindless.tie/0/7","world.tie_pipelines/0/1"]);
        assert_eq!(rank("world.tie_pipelines/0/1",false).0,0,"without texture arrays it is drawn with");
    }
}
