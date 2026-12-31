//! Performance flags for the game's Java.
//!
//! The game freezes for every "stop the world" garbage collection, which shows up as random frame drops and, because
//! packets are handled on the render thread, as ping spikes.

use crate::settings::{GcMode, Performance};

/// The computer and the game's Java
#[derive(Debug, Clone, Copy)]
pub struct Machine {
    pub java: u32,
    pub threads: usize,
    pub ram_mb: u64,
    pub linux: bool,
}

impl Machine {
    #[must_use]
    pub fn this(java: u32) -> Self {
        Self {
            java,
            threads: std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
            ram_mb: oneclient_common::total_ram_mb().into(),
            linux: cfg!(target_os = "linux"),
        }
    }
}

/// Whether this argument is about the garbage collector
pub(crate) fn is_collector_flag(arg: &str) -> bool {
    let named = ["G1", "MaxGCPauseMillis", "Shenandoah", "ZGenerational", "ParallelGCThreads", "ConcGCThreads"];
    picks_collector(arg) || named.iter().any(|part| arg.contains(part))
}

fn picks_collector(arg: &str) -> bool {
    arg.starts_with("-XX:+Use") && arg.ends_with("GC")
}

fn picks_own_collector(args: &[String]) -> bool {
    let tunes = ["G1", "MaxGCPauseMillis", "Shenandoah", "ZGenerational"];
    args.iter().any(|arg| picks_collector(arg) || tunes.iter().any(|part| arg.contains(part)))
}

/// What OneClient picks for the garbage collector, which these flags take the place of: two collectors stop Java
fn is_base_choice(arg: &str) -> bool {
    [
        "-Xms",
        "-XX:+UseG1GC",
        "-XX:+UseZGC",
        "-XX:+ZGenerational",
        "-XX:SoftMaxHeapSize=",
        "-XX:+ParallelRefProcEnabled",
        "-XX:MaxGCPauseMillis=",
        "-XX:+ExplicitGCInvokesConcurrent",
    ]
    .iter()
    .any(|flag| arg.starts_with(flag))
}

/// Puts the flags in front. `args` ends with the player's `own`, so theirs win. Nothing when they picked a garbage
/// collector themselves.
pub fn tune(args: &mut Vec<String>, own: &[String], heap_mb: u32, settings: &Performance, machine: Machine) {
    if !settings.optimized_flags || machine.java < 8 || picks_own_collector(own) {
        return;
    }
    let start_heap = args.iter().find(|arg| arg.starts_with("-Xms")).cloned();
    let theirs = args.split_off(args.len().saturating_sub(own.len()));
    args.retain(|arg| !is_base_choice(arg));
    args.extend(theirs);
    // Generational ZGC (Java 21+): collections run alongside the game, pauses stay well under a millisecond whatever the
    // heap size. It costs some CPU and memory, so "auto" keeps it for PCs with cores and RAM to spare.
    let zgc = machine.java >= 21
        && match settings.gc {
            GcMode::Zgc => true,
            GcMode::Auto => machine.threads >= 8 && heap_mb >= 4096,
            GcMode::G1 => false,
        };

    // unknown flags (a JVM build without C2, or a flag a newer Java dropped) must never stop the game starting
    let mut flags: Vec<String> = ["-XX:+IgnoreUnrecognizedVMOptions", "-XX:+UnlockExperimentalVMOptions"].map(Into::into).into();
    let mut add = |more: &[&str]| flags.extend(more.iter().map(|f| (*f).to_owned()));
    if zgc {
        add(&["-XX:+UseZGC"]);
        if machine.java < 24 {
            // generational is the only mode from Java 24 on
            add(&["-XX:+ZGenerational"]);
        }
    } else {
        // tuned G1: short, frequent collections; region size scaled to the heap (32M regions on a 4 GB heap turn big
        // chunk/texture buffers into "humongous" objects that trigger long collections)
        let region = match heap_mb {
            ..=4096 => "-XX:G1HeapRegionSize=8M",
            ..=8192 => "-XX:G1HeapRegionSize=16M",
            _ => "-XX:G1HeapRegionSize=32M",
        };
        add(&[
            "-XX:+UseG1GC",
            "-XX:MaxGCPauseMillis=37",
            "-XX:G1NewSizePercent=30",
            "-XX:G1MaxNewSizePercent=40",
            region,
            "-XX:G1ReservePercent=20",
            "-XX:G1HeapWastePercent=5",
            "-XX:G1MixedGCCountTarget=4",
            "-XX:InitiatingHeapOccupancyPercent=15",
            "-XX:G1MixedGCLiveThresholdPercent=90",
            "-XX:G1RSetUpdatingPauseTimePercent=5",
            "-XX:SurvivorRatio=32",
            "-XX:MaxTenuringThreshold=1",
            "-XX:+ParallelRefProcEnabled",
        ]);
        if machine.linux {
            // fewer TLB misses on a big heap; no setup needed with THP in madvise mode
            add(&["-XX:+UseTransparentHugePages"]);
        }
    }
    add(&[
        // a modpack loads tens of thousands of classes: without room up front, every metaspace resize forces a collection
        "-XX:MetaspaceSize=256M",
        "-XX:+DisableExplicitGC",
        "-XX:+PerfDisableSharedMem",
        "-XX:+UseFastUnorderedTimeStamps",
        // JIT: room for all the code a modpack compiles (a full code cache stops compiling and the game crawls), and let
        // it compile the huge methods mixins produce instead of interpreting them forever
        "-XX:ReservedCodeCacheSize=400M",
        "-XX:-DontCompileHugeMethods",
        "-XX:MaxNodeLimit=240000",
        "-XX:NodeLimitFudgeFactor=8000",
    ]);
    // ZGC: claim the whole heap at start-up, so there's no heap resizing or first-touch page faults mid-game (both show
    // up as hitches). Only when the heap is at most half the RAM. Not for G1: a full-size heap makes its young generation
    // (sized as a share of the heap) and so each of its pauses much bigger.
    if zgc && settings.pre_touch && machine.ram_mb > 0 && u64::from(heap_mb) * 2 <= machine.ram_mb {
        flags.push(format!("-Xms{heap_mb}M"));
        flags.push("-XX:+AlwaysPreTouch".into());
    } else {
        flags.extend(start_heap);
    }
    args.splice(0..0, flags);
}

/// Above-normal priority: the game keeps its frame time when browsers, Discord or updaters wake up in the background.
/// Not "high", which can starve the system (audio, input) on small CPUs.
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn raise_priority(pid: u32) {
    // a slightly negative nice value needs permission (GameMode or a raised RLIMIT_NICE); quietly skipped without it
    // SAFETY: setpriority takes plain numbers and has no memory effects
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, -2);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn raise_priority(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_SET_INFORMATION, SetPriorityClass,
    };
    // SAFETY: the handle is checked before use and closed once
    unsafe {
        let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if !handle.is_null() {
            SetPriorityClass(handle, ABOVE_NORMAL_PRIORITY_CLASS);
            CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIG: Machine = Machine { java: 25, threads: 16, ram_mb: 32768, linux: true };

    fn tuned(own: &[&str], heap: u32, settings: &Performance, machine: Machine) -> Vec<String> {
        let own: Vec<String> = own.iter().map(|s| (*s).to_owned()).collect();
        // as OneClient makes them
        let mut args = vec!["-cp".to_owned(), "a.jar".to_owned()];
        args.extend(oneclient_mc::performance_flags(machine.java, "amd64", heap, machine.ram_mb as u32, machine.threads as u32, &own));
        args.push(format!("-Xmx{heap}M"));
        args.extend(own.iter().cloned());
        tune(&mut args, &own, heap, settings, machine);
        args
    }
    fn has(args: &[String], flag: &str) -> bool {
        args.iter().any(|a| a == flag)
    }

    #[test]
    fn never_two_collectors() {
        for java in [8, 17, 21, 24, 25] {
            for threads in [2, 8, 32] {
                for heap in [1024, 4096, 8192, 16384] {
                    for gc in GcMode::ALL {
                        let s = Performance { gc: *gc, ..Performance::default() };
                        let args = tuned(&[], heap, &s, Machine { java, threads, ram_mb: 65536, linux: true });
                        let count = |f: fn(&&String) -> bool| args.iter().filter(f).count();
                        assert_eq!(count(|a| a.starts_with("-XX:+Use") && a.ends_with("GC")), 1, "{args:?}");
                        assert_eq!(count(|a| a.starts_with("-Xms")), 1, "{args:?}");
                        assert_eq!(count(|a| a.starts_with("-XX:MaxGCPauseMillis")) + count(|a| *a == "-XX:+UseZGC"), 1);
                    }
                }
            }
        }
    }

    #[test]
    fn picks_the_collector() {
        let s = Performance::default();
        let args = tuned(&[], 6144, &s, BIG);
        assert!(has(&args, "-XX:+UseZGC") && !has(&args, "-XX:+ZGenerational"));
        assert!(has(&args, "-Xms6144M") && !has(&args, "-Xms512M") && has(&args, "-XX:+AlwaysPreTouch"));
        assert!(has(&tuned(&[], 6144, &s, Machine { java: 21, ..BIG }), "-XX:+ZGenerational"));
        for machine in [Machine { java: 17, ..BIG }, Machine { threads: 4, ..BIG }] {
            let args = tuned(&[], 6144, &s, machine);
            assert!(has(&args, "-XX:+UseG1GC") && has(&args, "-XX:G1HeapRegionSize=16M") && has(&args, "-Xms512M"));
        }
        assert!(has(&tuned(&[], 3072, &s, BIG), "-XX:G1HeapRegionSize=8M"));
        let forced = Performance { gc: GcMode::Zgc, ..s.clone() };
        assert!(has(&tuned(&[], 2048, &forced, Machine { threads: 2, ..BIG }), "-XX:+UseZGC"));
        // more than half the memory isn't claimed up front
        assert!(!has(&tuned(&[], 6144, &s, Machine { ram_mb: 12000, ..BIG }), "-XX:+AlwaysPreTouch"));
    }

    #[test]
    fn the_players_own_flags_win() {
        let s = Performance::default();
        let untouched = |args: Vec<String>| !has(&args, "-XX:+IgnoreUnrecognizedVMOptions");
        assert!(untouched(tuned(&["-XX:+UseShenandoahGC"], 6144, &s, BIG)));
        assert!(untouched(tuned(&[], 6144, &Performance { optimized_flags: false, ..s.clone() }, BIG)));
        // the last one counts
        assert_eq!(tuned(&["-Xms1G"], 6144, &s, BIG).last().unwrap(), "-Xms1G");
        assert!(has(&tuned(&["-XX:SoftMaxHeapSize=3G"], 6144, &s, BIG), "-XX:SoftMaxHeapSize=3G"));
    }
}
