# Benchmark models

Geometry for the benchmark suite ([docs/BENCHMARKS.md](../../docs/BENCHMARKS.md)).
Each case has the SolidCraft design (`.sc`), a STEP export (`.step`, millimetres) and a
picture (`.png`). Units below are mm, N, MPa like SimpleSim. Z is up.

Reference values are **provisional** until checked against at least two published
sources (M3). The NAFEMS document itself (*The Standard NAFEMS Benchmarks*, 1990) is
copyrighted; dimensions and targets here are as reproduced in public verification manuals.
**Sources still to be cited** (M3): each target will name the manual and section it was
checked against (candidates: Code_Aster validation test documents, the CalculiX test
suite, the Ansys Verification Manual).

## NAFEMS LE1 — elliptic membrane

![LE1](nafems_le1.png)

- **Geometry:** quarter of an elliptic ring, x ≥ 0, y ≥ 0, z from 0 to 100.
  Inner edge: ellipse with half-axes 2000 (x) × 1000 (y). Outer edge: ellipse with
  half-axes 3250 (x) × 2750 (y). Thickness 100.
- **Volume:** π/4 × (3250·2750 − 2000·1000) × 100 = 5.44870 × 10⁸ mm³
  (SolidCraft measures 5.44870 × 10⁸).
- **Material:** E = 210 000 MPa, ν = 0.3.
- **Supports:** face x = 0: no movement in X. Face y = 0: no movement in Y. Plane stress:
  also stop movement in Z on the mid-plane (z = 50) so the part can't drift (a single
  fixed point would cause a local stress spike).
- **Load:** outward traction of 10 MPa on the outer curved face.
- **Target:** stress in Y (σyy) at point D = (2000, 0) = **92.7 MPa**.

## NAFEMS LE10 — thick plate under pressure

![LE10](nafems_le10.png)

- **Geometry:** same quarter-ring outline as LE1, z from −300 to +300 (thickness 600,
  mid-plane at z = 0).
- **Volume:** π/4 × (3250·2750 − 2000·1000) × 600 = 3.26922 × 10⁹ mm³
  (SolidCraft measures 3.26922 × 10⁹).
- **Material:** E = 210 000 MPa, ν = 0.3.
- **Supports:** face x = 0: no movement in X. Face y = 0: no movement in Y. Outer curved
  face: no movement in X and Y. The outer face's mid-plane edge (z = 0): no movement in Z.
- **Load:** 1 MPa pressure pushing down on the top face (z = +300).
- **Target:** stress in Y (σyy) at point D = (2000, 0, 300) = **−5.38 MPa**.

## Still to model
- **LE5** (Z-section cantilever) and **LE3** (hemisphere): after their dimensions and
  targets are confirmed from published sources (see docs/OPEN_QUESTIONS.md).
