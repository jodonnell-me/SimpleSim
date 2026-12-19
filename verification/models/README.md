# Benchmark models

Geometry for the benchmark suite ([docs/BENCHMARKS.md](../../docs/BENCHMARKS.md)).
Each case has the SolidCraft design (`.sc`), a STEP export (`.step`, millimetres) and a
picture (`.png`). Units below are mm, N, MPa like SimpleSim. Z is up.

Reference values are **provisional** until checked against at least two published
sources (M3). The NAFEMS document itself (*The Standard NAFEMS Benchmarks*, TNSB Rev. 3,
NAFEMS, 1990) is copyrighted and only referenced; dimensions and targets here are as
reproduced in public verification manuals.

**Sources for LE1 and LE10** (cited on the case sheets in
`crates/simplesim-bench/src/cases/nafems_le1.rs` and `nafems_le10.rs`): Abaqus Benchmarks
Manual (LE1 section 4.2.1; LE10 section 4.2.10), COMSOL Application Library ("Elliptic
Membrane", "Thick Plate"), Altair OptiStruct verification problems OS-V 0010 (LE1) and
OS-V 0060 (LE10). The section numbers come from secondary listings; the manuals were not
open when this was written, so each should be checked against the manual itself.
Published LE10 solid-element results for comparison: Abaqus C3D20 fine mesh -5.64 MPa,
COMSOL -5.57 MPa. These are larger in magnitude than the target and than our fine Tet10
result (about -5.35 MPa); the reason is not established.

## NAFEMS LE1 — elliptic membrane

![LE1](nafems_le1.png)

- **Geometry:** quarter of an elliptic ring, x ≥ 0, y ≥ 0, z from 0 to 100.
  Inner edge: ellipse with half-axes 2000 (x) × 1000 (y). Outer edge: ellipse with
  half-axes 3250 (x) × 2750 (y). Thickness 100.
- **Volume:** π/4 × (3250·2750 − 2000·1000) × 100 = 5.44870 × 10⁸ mm³
  (SolidCraft measures 5.44870 × 10⁸).
- **Material:** E = 210 000 MPa, ν = 0.3.
- **Supports:** rollers on the face x = 0 and on the face y = 0 (no movement across the
  face, free sliding in it). Plane stress: a roller on the **bottom face z = 0** also
  stops movement in Z, so the part can't drift. This gives generalised plane stress
  (uniform through the thickness) and avoids a single fixed point (which would cause a
  local stress spike). It replaces the earlier idea of a mid-plane (z = 50) constraint.
- **Load:** outward traction of 10 MPa on the outer curved face.
- **Target:** stress in Y (σyy) at point D = (2000, 0) = **92.7 MPa**.

## NAFEMS LE10 — thick plate under pressure

![LE10](nafems_le10.png)

- **Geometry:** same quarter-ring outline as LE1, z from −300 to +300 (thickness 600,
  mid-plane at z = 0).
- **Volume:** π/4 × (3250·2750 − 2000·1000) × 600 = 3.26922 × 10⁹ mm³
  (SolidCraft measures 3.26922 × 10⁹).
- **Material:** E = 210 000 MPa, ν = 0.3.
- **Supports:** face x = 0: no movement in X (roller). Face y = 0: no movement in Y
  (roller). Outer curved face: no movement in X and Y. The line where the outer face
  meets the mid-plane (z = 0, NAFEMS line EE'): no movement in Z. The outer face has no
  CAD edge at z = 0, so the benchmark uses `nafems_le10_split.step` (below) and holds
  that CAD edge with a support on the edge ("set movement" Z = 0), as the app can since
  file format 5 (before that, a bench-only constraint held the same nodes).
- **Load:** 1 MPa pressure pushing down on the top face (z = +300).
- **Target:** stress in Y (σyy) at point D = (2000, 0, 300) = **−5.38 MPa**.

## nafems_le10_split.step — LE10 with faces split at z = 0

The same part as `nafems_le10.step` with each face that crosses the mid-plane split in
two there (10 faces instead of 6; total face area is identical). It exists only so Gmsh
puts mesh nodes exactly on the line EE'. Made with
`simplesim_mesh::testing::split_step_at_z(&nafems_le10_step, 0.0)`; the test
`crates/simplesim-bench/tests/nafems_le.rs` checks the file against a fresh split. The
original `nafems_le10.step` is unchanged.

## Still to model
- **LE5** (Z-section cantilever) and **LE3** (hemisphere): after their dimensions and
  targets are confirmed from published sources (see docs/OPEN_QUESTIONS.md).
