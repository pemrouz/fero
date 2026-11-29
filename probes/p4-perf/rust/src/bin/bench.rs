//! The native bench: the kernel's step with no Node, to see where the Rust
//! side's time goes and to try a way quickly. Not the reading: the reading
//! runs the addon under Node (rj.mjs), as P4 was read.
//!
//!   bench <rows> <opts> [seconds] [groups]
//!
//! Each group's kernel thread runs flat out, as in a rate run; this thread
//! stands for JavaScript's: it takes each group's notices as fast as it can
//! (it tells no `data`). Prints one JSON line: records a second, the Rust
//! side's nanoseconds a record by part, and each thread's CPU time.

use p4_perf_rust_addon::engine::{self, Kernel, Shared, O_GATE, O_HUGE};
use p4_perf_rust_addon::os::advise_huge;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Each thread's name and CPU time in ns, from the system's own count.
fn threads() -> Vec<(u64, String, u64)> {
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else { return out };
    for e in dir.flatten() {
        let tid: u64 = e.file_name().to_string_lossy().parse().unwrap_or(0);
        let p = e.path();
        let comm = std::fs::read_to_string(p.join("comm")).unwrap_or_default().trim().to_string();
        let ns = std::fs::read_to_string(p.join("schedstat"))
            .ok()
            .and_then(|s| s.split_whitespace().next().and_then(|x| x.parse().ok()))
            .unwrap_or(0);
        out.push((tid, comm, ns));
    }
    out
}

fn take(sh: &Shared, buf: &mut [u8]) -> usize {
    if sh.opts & O_GATE != 0 {
        let out0 = sh.steps_out.load(Ordering::Acquire);
        if out0 == sh.steps_taken.load(Ordering::Acquire) {
            return 0;
        }
        if let Some(mut st) = sh.try_whole() {
            let total = st.counts().1;
            let n = st.take(buf).unwrap_or(0);
            sh.taken.store(total, Ordering::Release);
            sh.steps_taken.store(out0, Ordering::Release);
            return n;
        }
        return 0;
    }
    sh.add(engine::C_TAKES, 1);
    if let Some(mut st) = sh.try_whole() {
        let total = st.counts().1;
        let n = st.take(buf).unwrap_or(0);
        sh.taken.store(total, Ordering::Release);
        return n;
    }
    0
}

fn counters(sh: &Shared) -> Vec<u64> {
    sh.c.iter().map(|x| x.load(Ordering::Relaxed)).collect()
}

#[allow(clippy::cast_precision_loss, clippy::float_arithmetic, clippy::print_stdout)]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rows: u32 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(1_000_000);
    let opts: u32 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
    let secs: u64 = a.get(3).and_then(|x| x.parse().ok()).unwrap_or(5);
    let groups: u32 = a.get(4).and_then(|x| x.parse().ok()).unwrap_or(1).max(1);
    let per = rows / groups;
    let advise = |r: &[(usize, usize)]| {
        if opts & O_HUGE != 0 {
            advise_huge(r);
        }
    };
    let mut shs = Vec::new();
    let mut hs = Vec::new();
    let t_setup = Instant::now();
    for _ in 0..groups {
        let st = engine::make_store(per, opts, &advise);
        let sh = Arc::new(Shared::new(opts, st));
        let k = Kernel::new(&sh, per, 0, 0, opts);
        if opts & O_HUGE != 0 {
            advise_huge(&[
                (k.judge.versions.as_ptr() as usize, k.judge.versions.capacity() * 8),
                (k.feeder.ver.as_ptr() as usize, k.feeder.ver.capacity() * 8),
            ]);
        }
        shs.push(sh.clone());
        hs.push(
            std::thread::Builder::new()
                .name("fero-kernel".into())
                .spawn(move || engine::run(k, sh, 0, 256, Duration::from_millis(5), Duration::ZERO, 0, None))
                .unwrap(),
        );
    }
    let setup_s = t_setup.elapsed().as_secs_f64();
    let mut buf = vec![0u8; 8 << 20];
    let poll = |shs: &[Arc<Shared>], buf: &mut [u8], d: Duration| {
        let t = Instant::now();
        let mut n = 0u64;
        while t.elapsed() < d {
            for sh in shs {
                take(sh, buf);
                n += 1;
            }
        }
        n
    };
    poll(&shs, &mut buf, Duration::from_secs(1));
    let c0: Vec<Vec<u64>> = shs.iter().map(|s| counters(s)).collect();
    let th0 = threads();
    let t0 = Instant::now();
    let polls = poll(&shs, &mut buf, Duration::from_secs(secs));
    let wall = t0.elapsed().as_secs_f64();
    let c1: Vec<Vec<u64>> = shs.iter().map(|s| counters(s)).collect();
    let th1 = threads();
    for sh in &shs {
        sh.stop.store(true, Ordering::Relaxed);
    }
    for h in hs {
        let _ = h.join();
    }
    let d = |i: usize| -> u64 { c0.iter().zip(c1.iter()).map(|(x, y)| y[i] - x[i]).sum() };
    let recs = d(engine::C_RECORDS).max(1) as f64;
    let per_rec = |i: usize| d(i) as f64 / recs;
    let mut cpu = std::collections::BTreeMap::<String, f64>::new();
    for (tid, comm, ns1) in &th1 {
        let ns0 = th0.iter().find(|t| t.0 == *tid).map_or(0, |t| t.2);
        *cpu.entry(comm.clone()).or_default() += (ns1 - ns0) as f64 / 1e9 / wall;
    }
    let cpu_s: Vec<String> = cpu.iter().map(|(k, v)| format!("\"{k}\":{v:.3}")).collect();
    let bytes: usize = shs.iter().map(|s| s.read().bytes_held()).sum();
    let huge_kb: u64 = std::fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("AnonHugePages:"))
        .and_then(|l| l.split_whitespace().nth(1).and_then(|x| x.parse().ok()))
        .unwrap_or(0);
    println!(
        "{{\"rows\":{rows},\"opts\":{opts},\"groups\":{groups},\"setupS\":{setup_s:.2},\"seconds\":{wall:.2},\"recordsPerSecond\":{:.0},\"nsPerRecord\":{{\"jsJudge\":{:.1},\"make\":{:.1},\"linkWait\":{:.1},\"judge\":{:.1},\"parse\":{:.1},\"lookup\":{:.1},\"commit\":{:.1},\"out\":{:.1},\"answer\":{:.1},\"busy\":{:.1},\"apply2\":{:.1},\"linkMake\":{:.1}}},\"kernelBusyShare\":{:.3},\"waitShare\":{:.3},\"polls\":{polls},\"cores\":{{{}}},\"storeBytes\":{bytes},\"hugeMB\":{}}}",
        recs / wall,
        per_rec(engine::C_JS_JUDGE),
        per_rec(engine::C_MAKE),
        per_rec(engine::C_LINK_WAIT),
        per_rec(engine::C_JUDGE),
        per_rec(engine::C_PARSE),
        per_rec(engine::C_LOOKUP),
        per_rec(engine::C_COMMIT),
        per_rec(engine::C_OUT),
        per_rec(engine::C_ANSWER),
        per_rec(engine::C_BUSY),
        per_rec(engine::C_APPLY2),
        per_rec(engine::C_LINK_MAKE),
        d(engine::C_BUSY) as f64 / 1e9 / wall / f64::from(groups),
        d(engine::C_WAIT) as f64 / 1e9 / wall / f64::from(groups),
        cpu_s.join(","),
        huge_kb / 1024
    );
}
