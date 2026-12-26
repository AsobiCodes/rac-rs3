//! A hard end for the scans without a window: a map whose data grows beyond the limit ends the program with one line instead of taking the memory of
//! everything else on the machine.
/// Memory the scan may take (bytes, private).
const MOST:u64=6<<30;
/// While the map is read: its files alone are more than that.
const READING:u64=9<<30;
static NOW:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(READING);
/// The map is read and its pictures are gone: from here on the smaller limit.
pub(super) fn read() {eprintln!("scan: map read, memory {:.1} GB",taken() as f64/1e9);NOW.store(MOST,std::sync::atomic::Ordering::Relaxed);}
#[cfg(windows)]
fn taken()->u64 {
    #[repr(C)]
    #[derive(Default)]
    struct Counts {cb:u32,faults:u32,peak_set:usize,set:usize,peak_paged:usize,paged:usize,peak_non:usize,non:usize,page_file:usize,peak_page_file:usize,private:usize}
    unsafe extern "system" {
        fn GetCurrentProcess()->isize;
        fn K32GetProcessMemoryInfo(h:isize,p:*mut Counts,cb:u32)->i32;
    }
    let mut c=Counts{cb:size_of::<Counts>() as u32,..Default::default()};
    // SAFETY: the structure is ours, with its size in `cb`; the handle is the program's own.
    if unsafe {K32GetProcessMemoryInfo(GetCurrentProcess(),&mut c,c.cb)}==0 {0} else {c.private as u64}
}
#[cfg(not(windows))]
fn taken()->u64 {
    std::fs::read_to_string("/proc/self/statm").ok().and_then(|t|t.split_whitespace().nth(1)?.parse::<u64>().ok()).map_or(0,|p|p*4096)
}
/// Watches from now to the end of the program, twenty times a second. Asked twice: one watcher.
pub(in super::super) fn watch() {
    static ONCE:std::sync::Once=std::sync::Once::new();
    ONCE.call_once(||{
        std::thread::spawn(||{
            let mut most=0;
            loop {
                let now=taken();
                let most_now=NOW.load(std::sync::atomic::Ordering::Relaxed);
                if now>most_now {eprintln!("scan: STOPPED, it took {:.1} GB, more than {} GB",now as f64/1e9,most_now>>30);std::process::exit(3);}
                if now>most+(1<<29) {most=now;eprintln!("scan: memory {:.1} GB",now as f64/1e9);}
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
    });
}
