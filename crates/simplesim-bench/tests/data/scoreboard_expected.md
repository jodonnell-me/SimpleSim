# SimpleSim benchmark scoreboard

_Generated automatically from the benchmark results by `simplesim-bench scoreboard`. Do not edit by hand._

SimpleSim is checked against known answers: textbook formulas and published benchmark results, with the source of each reference shown. A gated quantity must stay inside its pass band (docs/BENCHMARKS.md). A tracked quantity is measured and shown, but not yet held to a band.

## Run information

| Level | Day (UTC) | Commit | Machine | SimpleSim |
|---|---|---|---|---|
| pr | 2026-12-17 | 0123456789ab | linux x86_64, 4 processors | 0.1.0 |

## Summary

Gated quantities that pass their bands: 2 of 3. The others are marked ✗ below. 1 run did not finish; see below.

## Accuracy

Errors are against the reference value, on the high quality (Tet10) mesh. "Default" is the automatic mesh size the app uses.

| Case | Quantity | Reference | Source | Coarse | Medium | Fine | Default | Result |
|---|---|---|---|---|---|---|---|---|
| cantilever | bending stress at L/2 (SX) | 75.000000 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., flexure formula | 2.10 % | 1.20 % | 0.40 % | 1.90 % | ✓ |
| cantilever | tip deflection (UZ) | -0.500000 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., cantilever tip deflection | 3.00 % | 1.20 % | 0.40 % | 2.20 % | ✓ |
| cantilever-stress | tip stress (SX) | 3.000000 MPa | Test sheet, tracked quantity | 5.00 % | 4.00 % | 3.00 % | 2.00 % | tracked |
| demo | tip (UX) | 2.000000 mm | Demo source, section 1 | 9.00 % | 7.00 % | 2.00 % | 6.00 % | ✗ |

## Draft mesh (Tet4): recorded, not gated

The draft mesh is faster and less accurate. Its errors are shown for information only.

| Case | Quantity | Coarse | Medium | Fine | Default |
|---|---|---|---|---|---|
| cantilever | bending stress at L/2 (SX) | 30.00 % | 22.00 % | 15.00 % | 18.00 % |
| cantilever | tip deflection (UZ) | 21.00 % | 15.00 % | 10.00 % | 12.00 % |
| cantilever-stress | tip stress (SX) | 12.00 % | 10.00 % | 9.00 % | 8.00 % |
| demo | tip (UX) | 20.00 % | 18.00 % | - | 15.00 % |

## Speed

How long each run took on the machine that ran it. Unknowns are the degrees of freedom of the solve. Peak memory is the most the process used ("n/a" outside Linux).

The last column compares the solve time with the previous nightly run. A solve more than 15 % slower is flagged: cloud machines vary by about ±10 %, so this is a warning, not a failure. A "-" means there is nothing to compare with: no run last night, or the mesh size was changed (the unknowns differ by more than 5 %).

A 1 million-unknown thick plate (NAFEMS LE10) does not fit in 16 GB of memory yet; lower-memory solving is planned for the performance pass (M9).

| Model | Element | Mesh size | Unknowns | Mesh (s) | Solve (s) | Peak memory | Versus last night |
|---|---|---|---|---|---|---|---|
| cantilever | Tet10 | fine | 12345 | 0.50 | 1.25 | n/a | - |
| cantilever | Tet4 | coarse | 900 | 0.02 | 0.01 | 45 MB | - |

## Draft mesh against high quality

The same quantity at the default mesh size: the draft mesh (Tet4) against the high quality mesh (Tet10). The difference is the draft value relative to the high quality value.

| Case | Quantity | Draft | High quality | Difference |
|---|---|---|---|---|
| demo | peak von Mises | 108.0 MPa | 205.0 MPa | -47.3 % |

## Runs that did not finish

These runs gave no result, so the values they should have shown are missing ("-").

- demo (Tet4, fine mesh): the solver stopped: out of memory

