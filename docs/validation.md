# Validation

Every line here is an `expect` in [validation/](../validation), checked by `mesh test
validation/*.mesh` and by the test suite. "Agrees within" is the tolerance that the test demands.

| Program | Compared with | Quantity | Expected | Agrees within |
| --- | --- | --- | --- | --- |
| [spreading](../validation/spreading.mesh) | exact decay of a cosine | value at the end of the rod | 1.3726 | 0.0005 |
| | | total heat | 1 | 1e-9 |
| [layers](../validation/layers.mesh) | exact, resistances in series | heat through brick and wool | 6.856 W/m² | 0.02 |
| | | temperature where they meet | 17.83 °C | 0.02 |
| [wall1d](../validation/wall1d.mesh) | exact, boundary inside a cell | heat through the wall | 11.8278 W/m² | 0.001 |
| [sound](../validation/sound.mesh) | exact standing wave | pressure in the corner after one period | 1 | 0.003 |
| | | energy | 0.05 | 0.0005 |
| [quantum](../validation/quantum.mesh) | exact free wave packet | position | 0.54 | 0.003 |
| | | width | 0.0850 | 0.001 |
| [channel](../validation/channel.mesh) | exact Poiseuille flow | speed in the middle | 1 | 0.005 |
| | | mean speed | 0.6667 | 0.003 |
| [cavity](../validation/cavity.mesh) | Botella and Peyret, 1998, Re = 100 | lowest u | −0.21404 | 0.002 |
| | | highest v | 0.17957 | 0.002 |
| | | lowest v | −0.25380 | 0.002 |
| [convection](../validation/convection.mesh) | de Vahl Davis, 1983, Ra = 10⁴ | mean Nusselt number | 2.243 | 0.03 |
| | | peak vertical speed | 19.62 | 0.4 |

In the cavity, the error falls about five times when the cells are halved from 32 to 64 a side, a
little better than second order.

## Slopes

[slopes.rs](../crates/mesh-cli/tests/slopes.rs) differentiates twelve small worlds and compares every
slope with a fourth-order finite difference: walls, second-order rules, reactions, flows with
buoyancy, inflow and outflow, three dimensions, a watch that acts back, a tally, layered materials
solved implicitly, a steady state, irregular cells, and curves with vectors. They agree to 1 part in
10,000 or better, most of them to 1 in a billion.

## One result everywhere

The same file runs each of these worlds with the interpreter, Cranelift and LLVM (where `clang` is
installed) and demands the same reading to 1 part in a billion.

The browser is held to **final watched-value parity**: for all sixteen examples,
[agree.ts](../studio/test/agree.ts) runs the WebAssembly build and the command line, and every
watched value at the end of the run must be the same to 1 part in 10¹². That is what is compared,
and all that is compared: not whole fields, and not the moments in between.

| Example | Largest relative difference |
| --- | --- |
| roof | 1.1 × 10⁻¹⁴ |
| tsunami, wildfire, outbreak, slit | 2.7 to 4.3 × 10⁻¹⁶ |
| the other eleven | none |

These were measured on Linux, x86-64. The roof takes 24,627 steps with a
sine and a cosine in each, and those come from different mathematical libraries in the two builds. Continuous integration demands the 10⁻¹² on Linux, Windows and macOS (ARM).

## Damaged programs

[language.rs](../crates/mesh-cli/tests/language.rs) checks that mistakes are reported on the right line,
and feeds the compiler hundreds of randomly damaged programs. It may complain, but it may not crash.

## Sources

- O. Botella and R. Peyret, "Benchmark spectral results on the lid-driven cavity flow", *Computers
  & Fluids* 27 (1998) 421–433. [PDF](http://home.ustc.edu.cn/~zy0910/BENCHMARK%20SPECTRAL%20RESULTS%20ON%20THE%20LID-DRIVEN.pdf)
- G. de Vahl Davis, "Natural convection of air in a square cavity: a bench mark numerical
  solution", *International Journal for Numerical Methods in Fluids* 3 (1983) 249–264. The values are
  also tabulated in [LLNL-TR-403164](https://www.osti.gov/servlets/purl/936989).
