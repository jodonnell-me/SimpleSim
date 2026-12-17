# SimpleSim benchmark scoreboard

_Generated automatically from the benchmark results by `simplesim-bench scoreboard`. Do not edit by hand._

SimpleSim is checked against known answers: textbook formulas and published benchmark results, with the source of each reference shown. A gated quantity must stay inside its pass band (docs/BENCHMARKS.md). A tracked quantity is measured and shown, but not yet held to a band.

## Run information

| Level | Day (UTC) | Commit | Machine | SimpleSim |
|---|---|---|---|---|
| pr | 2026-12-17 | 6cb03f245704 | linux x86_64, 4 processors | 0.1.0 |

## Summary

Gated quantities that pass their bands: 3 of 3.

## Accuracy

Errors are against the reference value, on the high quality (Tet10) mesh. "Default" is the automatic mesh size the app uses.

| Case | Quantity | Reference | Source | Coarse | Medium | Fine | Default | Result |
|---|---|---|---|---|---|---|---|---|
| bar | end stretch (UX) | 0.050000 mm | Gere & Goodno, Mechanics of Materials, 8th ed., section 2.2, delta = F L / (E A) = 0.05 mm | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| bar | stress at middle (SX) | 100.000000 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., section 1.2, sigma = F / A = 100 MPa | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| cantilever | tip deflection (UZ) | -1.007650 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., beam bending term, plus the shear term with the Cowper (1966) shear coefficient, J. Appl. Mech. 33(2), 335-340 | 0.94 % | 0.78 % | 0.75 % | 0.86 % | ✓ |
| cantilever-stress | bending stress at L/2 (SX) | 75.000000 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., flexure formula (eq. 5-13), sigma = M c / I = 75 MPa | 0.65 % | 0.15 % | 0.14 % | 0.12 % | tracked |

## Draft mesh (Tet4): recorded, not gated

The draft mesh is faster and less accurate. Its errors are shown for information only.

| Case | Quantity | Coarse | Medium | Fine | Default |
|---|---|---|---|---|---|
| bar | end stretch (UX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| bar | stress at middle (SX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| cantilever | tip deflection (UZ) | 53.18 % | 21.00 % | 12.48 % | 33.09 % |
| cantilever-stress | bending stress at L/2 (SX) | 71.18 % | 40.91 % | 25.09 % | 52.78 % |

