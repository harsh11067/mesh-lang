//! Kernels to LLVM IR, as text.
//!
//! Every kernel is one plain loop. What makes it fast is telling LLVM that no two buffers
//! overlap, after which it can use the widest vectors the processor has.

use crate::grid::Grid;
use crate::kir::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// A number LLVM reads back exactly.
fn hex(v: f64) -> String {
    format!("0x{:016X}", v.to_bits())
}

/// How pointers are written: `ptr` since LLVM 15, and with what they point to before that.
struct Ptrs {
    num: &'static str,
    int: &'static str,
    nums: &'static str,
    ints: &'static str,
    noise: &'static str,
}

/// `typed` writes the old kind of pointers, for LLVM 14.
pub fn module(kernels: &[Kernel], grid: &Grid, typed: bool) -> String {
    let t = if typed { Ptrs { num: "double*", int: "i32*", nums: "double**", ints: "i32**", noise: "double (double, double, double, double, double)*" } } else { Ptrs { num: "ptr", int: "ptr", nums: "ptr", ints: "ptr", noise: "ptr" } };
    let mut out = String::from("; Written by MESH. Each function walks along one row of cells.\n; void k(ptr buffers, ptr neighbours, ptr parameters, ptr totals, i64 first, i64 count)\n\n");
    // Noise lives in the program that loads this, which stores its address here.
    let _ = writeln!(out, "@mesh_noise = global {} null\n", t.noise);
    for f in ["sqrt", "fabs", "floor"] {
        let _ = writeln!(out, "declare double @llvm.{f}.f64(double)");
    }
    for f in ["exp", "log", "sin", "cos", "tan", "tanh"] {
        let _ = writeln!(out, "declare double @{f}(double) #1");
    }
    out += "declare double @pow(double, double) #1\n\n";
    let mut most = 0;
    for (i, k) in kernels.iter().enumerate() {
        most = most.max(kernel(i, k, grid, &t, &mut out));
    }
    out += "attributes #0 = { nounwind }\nattributes #1 = { nounwind readnone willreturn }\n\n!0 = distinct !{!0, !\"buffers\"}\n";
    // One scope per buffer, then for each buffer the list of all the others.
    for b in 0..most {
        let _ = writeln!(out, "!{} = distinct !{{!{}, !0}}", 2 * b + 1, 2 * b + 1);
    }
    out
}

fn kernel(index: usize, k: &Kernel, grid: &Grid, t: &Ptrs, out: &mut String) -> usize {
    let Ptrs { num, int, nums, ints, noise } = *t;
    let mut bufs: BTreeSet<Buf> = BTreeSet::new();
    let mut nbrs: BTreeSet<u8> = BTreeSet::new();
    let looks = k.ops.iter().filter_map(|o| if let Op::Load(b, a) = o { Some((*b, *a)) } else { None }).chain(k.stores.iter().map(|s| (s.buf, s.at)));
    for (b, a) in looks {
        bufs.insert(b);
        if let At::Nbr(j) = a {
            nbrs.insert(j);
        }
    }
    let _ = writeln!(out, "; {}\ndefine void @k{index}({nums} noalias readonly %bufs, {ints} noalias readonly %nbr, {num} noalias readonly %p, {num} noalias %acc, i64 %start, i64 %n) #0 {{\nentry:", k.name);
    for b in &bufs {
        let _ = writeln!(out, "  %pb{b} = getelementptr inbounds {num}, {nums} %bufs, i64 {b}\n  %b{b} = load {num}, {nums} %pb{b}, align 8, !invariant.load !{{}}");
    }
    for j in &nbrs {
        let _ = writeln!(out, "  %pn{j} = getelementptr inbounds {int}, {ints} %nbr, i64 {j}\n  %n{j} = load {int}, {ints} %pn{j}, align 8, !invariant.load !{{}}");
    }
    if k.ops.iter().any(|o| matches!(o, Op::Noise(_))) {
        let _ = writeln!(out, "  %noise = load {noise}, {} @mesh_noise, align 8", if noise == "ptr" { "ptr".into() } else { format!("{noise}*") });
    }
    let mut val: Vec<String> = vec![String::new(); k.ops.len()];
    for (i, o) in k.ops.iter().enumerate() {
        match o {
            Op::Const(v) => val[i] = hex(*v),
            Op::Param(p) => {
                let _ = writeln!(out, "  %pp{i} = getelementptr inbounds double, {num} %p, i64 {p}\n  %v{i} = load double, {num} %pp{i}, align 8");
                val[i] = format!("%v{i}");
            }
            _ => {}
        }
    }
    for (q, a) in k.accums.iter().enumerate() {
        let _ = writeln!(out, "  %pa{q} = getelementptr inbounds double, {num} %acc, i64 {}\n  %a{q} = load double, {num} %pa{q}, align 8", a.slot);
    }
    let order: BTreeMap<Buf, usize> = bufs.iter().enumerate().map(|(i, b)| (*b, i)).collect();
    // "This touches buffer b, and none of the others."
    let scope = |b: Buf| {
        let me = order[&b];
        let others: Vec<String> = (0..order.len()).filter(|i| *i != me).map(|i| format!("!{}", 2 * i + 1)).collect();
        format!(", !alias.scope !{{!{}}}{}", 2 * me + 1, if others.is_empty() { String::new() } else { format!(", !noalias !{{{}}}", others.join(", ")) })
    };
    out.push_str("  %end = add i64 %start, %n\n  %some = icmp ult i64 %start, %end\n  br i1 %some, label %loop, label %done\nloop:\n  %i = phi i64 [ %start, %entry ], [ %next, %loop ]\n");
    for q in 0..k.accums.len() {
        let _ = writeln!(out, "  %s{q} = phi double [ %a{q}, %entry ], [ %t{q}, %loop ]");
    }
    for j in &nbrs {
        let _ = writeln!(out, "  %qn{j} = getelementptr inbounds i32, {int} %n{j}, i64 %i\n  %wn{j} = load i32, {int} %qn{j}, align 4\n  %j{j} = sext i32 %wn{j} to i64");
    }
    let at = |out: &mut String, id: &str, b: Buf, a: &At| match a {
        At::Off(o) => {
            let s: i64 = (0..3).map(|d| o[d] as i64 * grid.stride[d] as i64).sum();
            let _ = writeln!(out, "  %o{id} = add nsw i64 %i, {s}\n  %q{id} = getelementptr inbounds double, {num} %b{b}, i64 %o{id}");
        }
        At::Nbr(j) => {
            let _ = writeln!(out, "  %q{id} = getelementptr inbounds double, {num} %b{b}, i64 %j{j}");
        }
    };
    for (i, o) in k.ops.iter().enumerate() {
        let v = |i: &Id| val[*i as usize].clone();
        let line = match o {
            Op::Const(_) | Op::Param(_) => continue,
            Op::Load(b, a) => {
                at(out, &format!("l{i}"), *b, a);
                format!("load double, {num} %ql{i}, align 8{}", scope(*b))
            }
            Op::Un(o, a) => {
                let a = v(a);
                match o {
                    Un::Neg => format!("fneg double {a}"),
                    Un::Abs => format!("call double @llvm.fabs.f64(double {a})"),
                    Un::Sqrt => format!("call double @llvm.sqrt.f64(double {a})"),
                    Un::Floor => format!("call double @llvm.floor.f64(double {a})"),
                    o => format!("call double @{}(double {a})", format!("{o:?}").to_lowercase()),
                }
            }
            Op::Bin(o, a, b) => {
                let (a, b) = (v(a), v(b));
                match o {
                    Bi::Add => format!("fadd double {a}, {b}"),
                    Bi::Sub => format!("fsub double {a}, {b}"),
                    Bi::Mul => format!("fmul double {a}, {b}"),
                    Bi::Div => format!("fdiv double {a}, {b}"),
                    Bi::Pow => format!("call double @pow(double {a}, double {b})"),
                    Bi::Gt => {
                        let _ = writeln!(out, "  %c{i} = fcmp ogt double {a}, {b}");
                        format!("select i1 %c{i}, double {}, double {}", hex(1.0), hex(0.0))
                    }
                    Bi::Min | Bi::Max => {
                        let _ = writeln!(out, "  %c{i} = fcmp {} double {a}, {b}", if *o == Bi::Min { "olt" } else { "ogt" });
                        format!("select i1 %c{i}, double {a}, double {b}")
                    }
                }
            }
            Op::Select(c, a, b) => {
                let _ = writeln!(out, "  %c{i} = fcmp une double {}, {}", v(c), hex(0.0));
                format!("select i1 %c{i}, double {}, double {}", v(a), v(b))
            }
            Op::Noise(a) => format!("call double %noise({})", a.iter().map(|a| format!("double {}", v(a))).collect::<Vec<_>>().join(", ")),
        };
        let _ = writeln!(out, "  %v{i} = {line}");
        val[i] = format!("%v{i}");
    }
    for (q, s) in k.stores.iter().enumerate() {
        at(out, &format!("s{q}"), s.buf, &s.at);
        let mut x = val[s.node as usize].clone();
        if s.mode == Mode::Add {
            let _ = writeln!(out, "  %w{q} = load double, {num} %qs{q}, align 8{}\n  %x{q} = fadd double %w{q}, {x}", scope(s.buf));
            x = format!("%x{q}");
        }
        let _ = writeln!(out, "  store double {x}, {num} %qs{q}, align 8{}", scope(s.buf));
    }
    for (q, a) in k.accums.iter().enumerate() {
        let x = &val[a.node as usize];
        if a.max {
            let _ = writeln!(out, "  %u{q} = fcmp ogt double {x}, %s{q}\n  %t{q} = select i1 %u{q}, double {x}, double %s{q}");
        } else {
            let _ = writeln!(out, "  %t{q} = fadd double %s{q}, {x}");
        }
    }
    out.push_str("  %next = add nuw i64 %i, 1\n  %more = icmp ult i64 %next, %end\n  br i1 %more, label %loop, label %leave\nleave:\n");
    for q in 0..k.accums.len() {
        let _ = writeln!(out, "  store double %t{q}, {num} %pa{q}, align 8");
    }
    out.push_str("  br label %done\ndone:\n  ret void\n}\n\n");
    order.len()
}
