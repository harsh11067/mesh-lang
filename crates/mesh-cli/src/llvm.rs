//! Kernels to machine code by way of LLVM: writes IR, has clang make a library of it, and
//! loads that. Slower to start than the built-in compiler and faster to run, since it uses
//! the widest vectors this processor has. Libraries are kept, so a program compiles once.

use mesh_core::grid::Grid;
use mesh_core::kir::{noise, Kernel};
use mesh_core::{Backend, Code, KernelFn};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

pub struct Llvm;

extern "C" fn m_noise(x: f64, y: f64, z: f64, d: f64, s: f64) -> f64 {
    noise(x, y, z, d, s)
}

fn store() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache"))).unwrap_or_else(std::env::temp_dir);
    base.join("mesh-lang")
}

/// The clang to use and its major version.
fn clang() -> Result<(String, u32), String> {
    let named = std::env::var("MESH_CLANG").ok();
    let names = named.into_iter().chain(["clang".to_string()]).chain((14..=22).rev().map(|v| format!("clang-{v}")));
    for n in names {
        let Ok(o) = Command::new(&n).arg("--version").output() else { continue };
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        if let Some(v) = s.split("version ").nth(1).and_then(|v| v.split('.').next()).and_then(|v| v.trim().parse().ok()) {
            return Ok((n, v));
        }
    }
    Err("I need clang for the llvm backend, and couldn't find it. Install it, name it in MESH_CLANG, or leave out --backend to use the built-in compiler.".into())
}

impl Backend for Llvm {
    fn name(&self) -> &str {
        "LLVM"
    }

    fn compile(&self, kernels: &[Kernel], grid: &Grid) -> Result<Code, String> {
        let (cc, version) = clang()?;
        let text = mesh_core::llvm::module(kernels, grid, version < 15);
        // Windows libraries only show what is marked for showing.
        let text = if cfg!(windows) { text.replace("define void @k", "define dllexport void @k").replace("@mesh_noise = global", "@mesh_noise = dllexport global") } else { text };
        let mut h = DefaultHasher::new();
        (&text, version, mesh_core::VERSION, std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|c| c.lines().find(|l| l.starts_with("flags")).map(str::to_string))).hash(&mut h);
        let dir = store();
        std::fs::create_dir_all(&dir).map_err(|e| format!("I can't make {}: {e}.", dir.display()))?;
        let lib = dir.join(format!("{:016x}.{}", h.finish(), std::env::consts::DLL_EXTENSION));
        if !lib.exists() {
            // Written under another name first, so two runs at once never see half a file.
            let stem = dir.join(format!("{:016x}-{}-{:?}", h.finish(), std::process::id(), std::thread::current().id()));
            let (ll, tmp) = (stem.with_extension("ll"), stem.with_extension("part"));
            std::fs::write(&ll, &text).map_err(|e| e.to_string())?;
            let mut c = Command::new(&cc);
            c.args(["-O3", "-march=native", "-ffp-contract=off", "-shared", "-Wno-override-module"]);
            if !cfg!(windows) {
                c.arg("-fPIC");
            }
            c.args(["-x", "ir"]).arg(&ll).args(["-x", "none"]);
            if !cfg!(windows) {
                c.arg("-lm");
            }
            c.arg("-o").arg(&tmp);
            let o = c.output().map_err(|e| format!("clang: {e}"))?;
            if !o.status.success() {
                return Err(format!("clang could not compile the kernels (kept in {}):\n{}", ll.display(), String::from_utf8_lossy(&o.stderr).lines().take(12).collect::<Vec<_>>().join("\n")));
            }
            let _ = std::fs::remove_file(&ll);
            std::fs::rename(&tmp, &lib).map_err(|e| e.to_string())?;
        }
        // Safe: the library was made just now from kernels with exactly this signature, and it
        // is kept loaded for as long as the functions can be called.
        unsafe {
            let l = libloading::Library::new(&lib).map_err(|e| e.to_string())?;
            let slot = l.get::<*mut *const u8>(b"mesh_noise\0").map_err(|e| e.to_string())?;
            **slot = m_noise as *const u8;
            let fns = (0..kernels.len()).map(|i| l.get::<KernelFn>(format!("k{i}\0").as_bytes()).map(|f| *f).map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()?;
            Ok(Code::Machine { fns, keep: Arc::new(l) })
        }
    }
}
