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
| [melting](../validation/melting.mesh) | exact, Stefan's problem | depth of water after two hours | 2.113 cm | 0.04 cm |
| [radiation](../validation/radiation.mesh) | exact, a plate glowing into space | temperature after a minute | 488.84 K | 0.01 K |
| [pendulum](../validation/pendulum.mesh) | exact, elliptic integral, from 90° | angle after half and a whole swing | ∓1.5708 | 0.0001 |
| [inertia](../validation/inertia.mesh) | exact, the turning of the Earth | speed after a quarter and a whole circle | 0.2 m/s | 0.0001 m/s |
| [light](../validation/light.mesh) | exact, standing wave in glass | electric field after one period | 0.9976 | 0.002 |
| | | energy | 0.5625 | 0.001 |
| [drum](../validation/drum.mesh) | exact, lowest note of a square | height after half and a whole period | ∓1 | 0.005 |
| [wire](../validation/wire.mesh) | exact, two metals in series | heat left by the current | 0.13333 | 0.0005 |
| [seepage](../validation/seepage.mesh) | exact, Darcy | speed of the water | 0.1 mm/s | 0.0001 mm/s |
| [front](../validation/front.mesh) | Ablowitz and Zeppetella, 1979 | ground an invading species has covered | 32.963 | 0.02 |
| [shock](../validation/shock.mesh) | exact, Burgers' equation | distance the shock has gone | 1.2 | 0.003 |
| [laws](../validation/laws.mesh) | worked out by hand | fourteen laws that need no space | | see the file |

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

The browser is held to **final watched-value parity**: for all eighteen examples,
[agree.ts](../studio/test/agree.ts) runs the WebAssembly build and the command line, and every
watched value at the end of the run must be the same to 1 part in 10¹². That is what is compared,
and all that is compared: not whole fields, and not the moments in between.

Measured on Linux (x86-64), Windows (x86-64) and macOS (ARM), the largest difference is **0**: the
readings are the same to the last bit. The test still allows 10⁻¹², and continuous integration runs
it on all three.

It wasn't always so. When the limit was tightened, the vortex street on macOS missed it, at
5.3 × 10⁻¹². Every operating system has its own `sin` and `exp`, which disagree in the last digit, and
a wake that starts to swing amplifies that. MESH now brings its own mathematical functions
([maths.rs](../crates/mesh-core/src/maths.rs)) and uses them everywhere but in the LLVM backend.

One backend is outside this: LLVM calls the maths library of the system it runs on.

## What answers say

[language.rs](../crates/mesh-cli/tests/language.rs) also keeps the mistakes that readers found, so that they can't come back:
a design that lost to straight fins, a fit with a bias of its own, a goal in a small corner called out of reach, a
blind search called a "no", a near miss called "held", advice that failed one level finer, a swing with friction that ran
a quarter off.

## Against reality

These are checks of arithmetic. The one place where we held a model against measurements, [the roof at a
school](roof.md#a-school-where-the-model-disagrees), it fell well short.

## Damaged programs

[language.rs](../crates/mesh-cli/tests/language.rs) checks that mistakes are reported on the right line,
and feeds the compiler hundreds of randomly damaged programs. It may complain, but it may not crash.

## Sources

- O. Botella and R. Peyret, "Benchmark spectral results on the lid-driven cavity flow", *Computers
  & Fluids* 27 (1998) 421–433. [DOI](https://doi.org/10.1016/S0045-7930%2898%2900002-4)
- G. de Vahl Davis, "Natural convection of air in a square cavity: a bench mark numerical
  solution", *International Journal for Numerical Methods in Fluids* 3 (1983) 249–264. The values are
  also tabulated in [LLNL-TR-403164](https://www.osti.gov/servlets/purl/936989).
- M. J. Ablowitz and A. Zeppetella, "Explicit solutions of Fisher's equation for a special wave speed",
  *Bulletin of Mathematical Biology* 41 (1979) 835-840. [DOI](https://doi.org/10.1007/BF02462380)
- O. A. Alduchov and R. E. Eskridge, "Improved Magnus form approximation of saturation vapor pressure",
  *Journal of Applied Meteorology* 35 (1996) 601-609. [Report at OSTI](https://www.osti.gov/biblio/548871)
- The laws and their other sources are listed under [Physics library](physics.md).
