# Benchmarks: how accuracy and speed are proven

> **Draft for owner review.** Reference values below are provisional until each is
> checked against at least two published sources (built in M3).

## Rules
- Never loosen a tolerance or edit an expected value to make a test pass.
- Every reference value cites its source (book, page or document section).
- Accuracy gates apply to **Tet10** (high quality). **Tet4** (draft) errors are measured and
  shown on the scoreboard but don't block changes.

## Pass bands (Tet10)
| Mesh | Displacement | Stress |
|---|---|---|
| Fine | within 1 % | within 3 % |
| Default (automatic) | within 5 % | within 5 % |

Every case also runs at three mesh sizes; the error must fall as the mesh gets finer. While an error is above the fine-mesh band (1 % displacement, 3 % stress) this is strict. Once an error is already inside the band, a rise of up to a quarter of the band (0.25 percentage points for displacement, 0.75 for stress) from one size to the next is not a failure, because a point value moves by a few tenths of a percent between meshes even when it is accurate (owner decision 2026-12-17). A result already within 1e-6 relative error counts as exact (round-off) and is exempt from "error must fall"; the bands above are unchanged.

## The suite
1. **Element checks** (round-off accuracy): patch test, rigid-body motion, symmetry.
2. **Textbook answers:** cantilever, axial bar, thick-walled cylinder (Lamé), plate with a
   hole (Kirsch), thick sphere under pressure, shaft in torsion.
3. **NAFEMS standard benchmarks** (modelled with solids):

| Case | Model | Load | Target (provisional) |
|---|---|---|---|
| LE1 | Quarter elliptic membrane, inner ellipse 2 × 1 m, outer 3.25 × 2.75 m, 0.1 m thick | 10 MPa outward on outer edge | σyy at D (2, 0) = 92.7 MPa |
| LE10 | Same outline as a solid plate 0.6 m thick | 1 MPa on top face | σyy at D, top = −5.38 MPa |
| LE5 | Z-section cantilever, 10 m long | Torque 1.2 MN·m by two 0.6 MN flange shear forces at free end | σxx at A = −108 MPa (A 2.5 m from the fixed end; side of the section and mid-surface vs outer sizes to confirm) — **tracked, not gated** |
| LE3 | Hemisphere R 10 m, 0.04 m thick, usually modelled as a quarter (18° polar hole to confirm) | ±2 kN radial point loads at equator | uₓ at load = 0.185 m — **tracked, not gated** |
| LE11 | Solid cylinder/sphere, temperature gradient | Thermal | σzz = −105 MPa (after thermal lands) |

   LE5 and LE3 are thin-shell tests: as solid models they are shown on the scoreboard but
   do not gate a build until shell elements exist (owner decision 2026-12-17).
   Material for LE1/LE10/LE5: E = 210 GPa, ν = 0.3. LE3 has its own: E = 68.25 GPa, ν = 0.3. The NAFEMS document is copyrighted;
   geometry is built from published dimensions (in SolidCraft, exported to STEP in
   `verification/models/`) and targets are taken from public verification manuals
   (e.g. Code_Aster, CalculiX, Ansys verification manual).
4. **2D cases** (M4), same pass bands (Tri6 gated, Tri3 tracked):
   - NAFEMS LE1 as a true plane-stress model: same 100 mm thickness and same 92.7 MPa
     target as the 3D case.
   - Lamé thick cylinder as axisymmetric and as plane strain.
   - Kirsch plate with a hole as plane stress. The textbook factor of 3 is for an infinite
     plate, so the target uses the published finite-width correction (Peterson's *Stress
     Concentration Factors*), or a plate wide enough (≥ 20 hole diameters) that the
     correction is below 0.5 %. The case sheet states which.
5. **MacNeal–Harder** solid variants (beams, twisted beam, thick cylinder) and **Cook's
   membrane**.

## Speed
- Fixed STEP models at about 50 k, 500 k and 1 M degrees of freedom: mesh time, solve time,
  peak memory.
- Goal: **equivalent to FieldCraft** in speed at the same accuracy (time to reach a given
  error); faster is a plus. Never more than 15 % slower than our previous build.
- FieldCraft (github.com/tangency-labs/fieldcraft, Rust, MIT/Apache) runs headless
  (`fieldcraft-cli run script.json`) on the same STEP files in the nightly CI only, built
  from a pinned commit (the nightly workflow's `FIELDCRAFT_COMMIT`). "Same accuracy" = time (mesh + solve) for each tool to reach 5 %
  and 1 % error, Tet10, interpolated between 4–5 mesh sizes, on the cantilever, NAFEMS
  LE10 and bracket.step (reference: a very fine SimpleSim mesh).
- Cloud machines vary by about ±10 %, so speed results are trends, not exact numbers.

## Where it runs
- **Every pull request** (GitHub Actions, Windows + Linux): element checks, textbook cases,
  small NAFEMS meshes.
- **Nightly:** full suite including ~1 M DOF models and FieldCraft; regenerates
  `docs/SCOREBOARD.md`. This generated file is the one thing committed straight to `main`,
  by the nightly workflow (github-actions[bot]); people and agents still use pull requests.

## Background: other standard sets
Ansys Verification Manual, Abaqus Benchmarks, Code_Aster and CalculiX test suites hold
hundreds more cases with reference answers, to draw on as features grow.
