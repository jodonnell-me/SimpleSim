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
| LE5 with shells (`nafems-le5-shell`) | The middles of the walls, 0.1 m thick, high-quality shell elements | The same forces on the end edges of the flanges | the same — **gated** |
| LE3 with shells (`nafems-le3-shell`) | The whole hemisphere, held at a small patch at the top (a symmetry support on an edge of a shell is not possible yet) | The same: ±4 kN at each of the four points | the same — **gated** |
| LE11 | Solid cylinder/sphere, temperature gradient | Thermal | σzz = −105 MPa (after thermal lands) |

   LE5 and LE3 are thin-shell tests: as solid models they are shown on the scoreboard but
   do not gate a build (owner decision 2026-12-17). Since 0.9.6 they are gated with shell elements,
   with the pass bands above:

   | Error | Coarse | Medium | Fine | Default |
   |---|---|---|---|---|
   | LE5, σxx at A | 2.21 % | 2.62 % | 2.83 % | 2.40 % |
   | LE3, uₓ at the load | −1.02 % | −0.98 % | −0.93 % (nightly) | −0.98 % |

   LE5 settles about 2.9 % above its target, inside the band for the fine mesh (3 %) but close to
   its edge. Nothing was adjusted for it. The reason is
   not known: the target comes from a secondary listing and is still to be checked.

   Material for LE1/LE10/LE5: E = 210 GPa, ν = 0.3. LE3 has its own: E = 68.25 GPa, ν = 0.3. The NAFEMS document is copyrighted;
   geometry is built from published dimensions (in SolidCraft, exported to STEP in
   `verification/models/`) and targets are taken from public verification manuals
   (e.g. Code_Aster, CalculiX, Ansys verification manual).
4. **2D cases** (M4, `crates/simplesim-bench/src/cases/`), same pass bands (Tri6 gated, Tri3
   tracked). They run on every pull request and nightly (small meshes), and show in their own
   "2D" sections of the scoreboard. Each is cut from a part (a flat face, or the plane through
   an axis) and uses the same code path as the app: `section_shape`, `NewStudy2d`, fixtures and
   loads on edges found by their geometry, `mesh_section`, `run_study_2d`. Values are read
   at points from the world stress and displacement.

   | Case | Model | Load | Target |
   |---|---|---|---|
   | `nafems-le1-2d` | LE1 as plane stress, thickness 100 mm, flat face of the 3D case's STEP file; rollers on the two straight edges | 10 MPa outward on the outer elliptic edge | σyy at D (2000, 0) = 92.7 MPa (same NAFEMS value and citation as the 3D case) |
   | `lame-axisym` | Wall section of a ring, r 10 to 20 mm, length 10 mm; rollers on both ends (ε_z = 0) | 100 MPa on the bore | hoop stress at the bore p(b²+a²)/(b²−a²) = 166.67 MPa; bore u_r = 0.009533 mm (ε_z = 0) |
   | `lame-plane-strain` | Quarter ring (same radii) as plane strain; rollers on the two straight edges | 100 MPa on the inner arc | same two values |
   | `kirsch-2d` | Quarter of an 80 × 80 mm plate with a 4 mm hole, plane stress; rollers on the cut lines | 100 MPa pull on the end edge | σx at the hole edge across the load = 3σ = 300 MPa |

   - Lamé with ε_z = 0 (axisymmetric with both ends held, and plane strain):
     σ_θ(a) = p(b²+a²)/(b²−a²) (independent of the end condition) and
     u_r(a) = (1+ν)/E · [(1−2ν)·A·a + B/a], A = p a²/(b²−a²), B = A b². This is the
     plane stress formula with E → E/(1−ν²), ν → ν/(1−ν). Source: Timoshenko & Goodier,
     *Theory of Elasticity*, 3rd ed., section 28 (section numbers from memory, to be checked).
   - Kirsch: the plate is 80 mm wide with a 4 mm hole, that is 20 hole diameters (d/W = 0.05),
     so Peterson's finite-width factor is 3.003, 0.1 % from 3 (below the 0.5 % limit); the
     infinite-plate value 3 is the reference. Peterson's polynomial and chart number are from
     memory, to be checked.
   - Plane stress is the exact assumption of Kirsch's problem and of NAFEMS LE1, so the 2D
     models have no through-thickness argument to make (the 3D versions do).
5. **MacNeal–Harder** solid variants (beams, twisted beam, thick cylinder) and **Cook's
   membrane**.

6. **Hinge and elastic supports** (M6, issue #152; `cases/hinge.rs`, `cases/elastic.rs`), every
   pull request, gated (Tet10 / Tri6). The answers are worked out from statics or from the
   closed-form solutions named; the general elasticity solutions are those of Timoshenko &
   Goodier, *Theory of Elasticity*, 3rd ed. (sections to be checked), the constants are
   derived for each case and checked by substitution in the unit tests.

   | Case | Model | Load | Target |
   |---|---|---|---|
   | `elastic-bar` | Bar 100 × 10 × 10 mm on springs k = 2000 N/mm³ over x = 0, rollers on y = 0 and z = 0 | 10 000 N pull on x = 100 | end UX = F/(kA) + FL/(EA) = 0.1 mm (exact: linear field) |
   | `elastic-bar-2d` | Plane stress strip 100 × 10 mm, 2 mm thick, springs 400 N/mm³ on x = 0, roller on y = 0 | 1000 N pull | end UX = 0.15 mm (A = t h) |
   | `elastic-rod-axisym` | Round rod R 5 mm, L 100 mm, axisymmetric, springs 400 N/mm³ on its foot | 10 000 N along the axis | top UZ = 0.38197 mm (A = π R²) |
   | `hinge-torsion` | Ring r 10 to 20 mm, 10 mm long; hinge in the bore, outside fixed, rollers on the ends | torque 100 000 N·mm on the bore | bore turn u_θ(a) = T/(4πμh)(1/a − a/b²) = 7.7588e-4 mm |
   | `hinge-lame` | Quarter of the same ring; hinge in the bore, rollers on the cuts and ends | 100 MPa outside | u_r(b) = −3.5455e-3 mm, hoop at bore −54.545 MPa (plane strain, u_r(a) = 0) |

   `hinge-torsion` runs its fine mesh (1.5 mm) in the nightly benchmarks only
   (`Case::fine_level`), to keep the pull-request run under its 60 s budget; at the
   pull-request level it is gated on the coarse, medium and automatic meshes, and the
   report shows "fine mesh runs nightly only". The `elastic-*` cases are exact on any mesh,
   so they use coarse meshes. No band or reference value changed.
   The pull-request test (`tests/pr_level.rs`) runs up to four cases at a time, each in
   its own `simplesim-bench run --level pr --case NAME --json FILE` process (each with its
   own Gmsh, which is not thread-safe), and joins the reports in case order. The records and
   gates are exactly those of one run of all cases (a test checks this); only the times
   differ, so the command line and the scoreboard still run every case in one process
   (issue #222).

7. **Parts without enough fixtures** (M6, issue #157; `crates/simplesim-solver/tests/free_parts.rs`),
   every pull request, gated (Tet10 / Tri6; Tet4 / Tri3 printed). Answers from statics and
   d'Alembert's principle (the part accelerates as a rigid body, −ρa acts as a load); the
   rigid-body mass properties of a uniform bar (m, J_c = m (L² + h²)/12) are textbook
   dynamics (Meriam & Kraige, *Engineering Mechanics: Dynamics* — table to be checked).

   | Case | Model | Load | Target |
   |---|---|---|---|
   | Free bar, inertia relief | Bar 100 × 10 × 10 mm, no supports, steel ρ = 7.85e-9 t/mm³ | 10 000 N pull on x = 0 (−X) | σxx(x) = (F/A)(1 − x/L) at every node, within 0.5 % of F/A (exact field: measured 3e-13); a = F/(ρV); hold points ≤ 1e-6 of the load |
   | Free bar, both methods | Same bar | 10 000 N at each end, opposite | σxx = F/A = 100 MPa within 0.5 % of the fixed model; soft-spring share < 0.1 % |
   | Off-centre load, inertia relief | Same bar (Tet10 40 × 8 × 8); 2D strip 100 × 10 × 2 mm (Tri6 80 × 16) | 500 N (3D) / 200 N (2D) across the bar at its end | α = M_c / J_c to 1e-9; bending moment within 3 % and shear within 2 % of their largest values (beam statics with the inertia loads); mid-span top fibre within 5 % of M c / I |
   | 2D and axisymmetric free strip / tube | Plane stress strip 100 × 10 × 2 mm; tube r 50–60 mm, 100 mm long | pull at one end (inertia relief) or both ends (soft springs) | σ = (F/A)(1 − x/L) or F/A within 0.5 % |

8. **Orthotropic materials** (M6, issue #158; `cases/orthotropic_hole.rs`), nightly,
   **tracked, not gated** (the reference formula is from memory, to be checked). Exact
   answers (uniaxial bars along each material direction, a turned problem equal to the
   aligned one, isotropic values entered as orthotropic) are round-off tests in
   `crates/simplesim-solver/tests/orthotropic.rs`.

   | Case | Model | Load | Target |
   |---|---|---|---|
   | `orthotropic-hole-2d` | The `kirsch-2d` plate (plane stress) with E1 = 40 000, E2 = 10 000, G12 = 5000 MPa, ν12 = 0.25, direction 1 along the pull | 100 MPa pull | σx at the hole edge = K σ, K = 1 + √(2(√(E1/E2) − ν12) + E1/G12) = 4.391 (Lekhnitskii, *Anisotropic Plates*, 1968 — to be checked); 3 for an isotropic plate |

   When added: Tri6 at uniform sizes 0.4 / 0.2 / 0.1 mm read 6.9 / 3.6 / 0.6 % low, so
   the solver converges to the formula; the automatic mesh is 9 % low.

9. **Remote and bearing loads** (M6, issue #153; `cases/remote.rs`), nightly.

   | Case | Model | Load | Target |
   |---|---|---|---|
   | `torsion-remote` (gated) | The `torsion` shaft, fixed at z = 0 | remote moment 100 000 N·mm about Z at (0, 0, 120), rigid, on the end face | same as `torsion`: rim UY 0.08276 mm, SYZ 63.66 MPa (a circular section stays plane) |
   | `remote-cantilever` (tracked) | The `cantilever` beam | remote 1000 N down at 50 mm beyond the end, rigid | tip F L³/3EI + F d L²/2EI + F L/κGA = 1.3827 mm; σ at L/2 = 112.5 MPa |
   | `bearing-plate` (tracked) | Plate 200 × 40 × 5 mm, hole r 5 at (20, 20), fixed at x = 200 | bearing 10 000 N along −X on the hole | net-section σx = F/(W t) = 50 MPa at (110, 20, 2.5) |

   When added (Tet10): torsion-remote UY 0.0003 %, SYZ 2.2 / 0.10 / 0.40 %; remote-cantilever tip 0.85 / 0.72 / 0.68 % (the clamped-root plateau of `cantilever`), σ 0.10 %; bearing-plate 0.002 %. Exact statics (reaction moment F (L + d), bearing resultant, remote mass) are unit and solver tests.

10. **Error estimate** (0.9.2, issue #302; `crates/simplesim-solver/tests/error_estimate.rs`),
   every pull request, gated. The Zienkiewicz–Zhu estimate (O. C. Zienkiewicz, J. Z. Zhu,
   "A simple error estimator and adaptive procedure for practical engineering analysis",
   IJNME 24 (1987) 337–357) is a guide to where the mesh is too coarse; it changes no
   result. Recovery: averaged nodal stress for Tet4 / Tri3, superconvergent patch recovery
   (Zienkiewicz & Zhu, IJNME 33 (1992) 1331–1364) for Tet10 / Tri6. The effectivity index
   θ = estimated / true energy-norm error, the true error integrated against the exact
   stress. **Band: 0.8 ≤ θ ≤ 1.25** (within a factor 1.25 of 1 either way). Source of the
   idea: Zienkiewicz & Zhu, Part 2, IJNME 33 (1992) 1365–1382, show θ tends to 1 as the mesh
   is refined when the recovered stress converges faster than the element stress; the width
   is SimpleSim's choice for meshes that resolve the stress field (the paper's own tables
   are to be checked). Lamé reference: the formulas of section 4 (Timoshenko & Goodier, §28 —
   to be checked).

   | Case | Model | Check |
   |---|---|---|
   | Patch tests | Distorted box pulled on rollers (Tet4, Tet10); plane stress rectangle (Tri3, Tri6); axisymmetric solid cylinder under end pressure | estimate < 1e-8 (measured ~1e-15 to 3e-14) |
   | Lamé plane strain | Quarter ring r 50–100 mm, 10 MPa on the bore, rollers on the cuts | estimate falls over 3 meshes; θ in band |
   | Lamé axisymmetric | Wall strip r 50–100 mm, 6 mm long, rollers on both ends | same |
   | Lamé 3D | Quarter tube r 50–100 mm, 10 mm long, rollers on the cuts and ends (ε_z = 0); Tet10 with curved faces | same |
   | Element percentages | Lamé 3D quarter tube (Tet10) and axisymmetric strip (Tri3, Tri6) | element % = √(‖e‖²_K/V_K) / √((‖u‖²+‖e‖²)/V) × 100; its volume-weighted RMS equals the overall estimate (1e-10); element volumes add up to the part's (axisymmetric 2πr·A exact to 1e-12, curved Tet10 within 0.1 %) |

   | Gmsh meshes (0.9.3, issue #329; `crates/simplesim-bench/tests/error_estimate_gmsh.rs`) | The `lame-plane-strain`, `lame-axisym`, `lame` and `sphere` cases, Tri6 / Tet10, meshed as in the app | 0.9 ≤ θ ≤ 1.1 at every size |

   When added (estimate / θ per mesh; the quadratic rows are the 0.9.2 numbers, see below
   for the 0.9.3 ones):

   | Case | Mesh 1 | Mesh 2 | Mesh 3 |
   |---|---|---|---|
   | Plane strain Tri3 (48 / 192 / 768) | 19.81 % / 0.961 | 10.55 % / 0.993 | 5.38 % / 1.001 |
   | Plane strain Tri6 (192 / 768 / 3072) | 0.263 % / 1.149 | 0.060 % / 1.030 | 0.015 % / 1.022 |
   | Axisymmetric Tri3 (8 / 32 / 128) | 10.47 % / 1.086 | 5.52 % / 1.109 | 2.70 % / 1.071 |
   | Axisymmetric Tri6 (32 / 128 / 512) | 0.184 % / 0.960 | 0.049 % / 0.992 | 0.013 % / 1.010 |
   | 3D Tet4 (48 / 384 / 3072) | 30.38 % / 0.864 | 18.34 % / 0.968 | 9.80 % / 1.000 |
   | 3D Tet10 (384 / 1296 / 3072) | 0.924 % / 1.138 | 0.377 % / 0.994 | 0.210 % / 0.961 |

   Outside the band, and why the quadratic meshes start finer: very coarse quadratic meshes
   over-estimate (θ about 1.8 at 48 Tri6, 2.1 at 48 Tet10 on the Lamé cases), and a strip
   one element thick, where no patch can be fitted, keeps the averaged stress and
   under-estimates (θ 0.41 at 8 Tri6). With plain averaging the quadratic elements gave θ
   falling from 0.61 to 0.43 (Tri6) and 0.74 to 0.47 (Tet10) as the mesh was refined, which
   is why they use patch recovery.

   **The high reading, examined (0.9.3, issue #329).** Two separate causes, found by giving
   the recovery the exact stress at its sampling points instead of the solved one:

   1. *Regular, very coarse, strongly curved meshes* (each element spanning 15° to 30° of
      the ring): the estimate is the same with the exact stress (θ 4.17 / 3.10 / 1.84 at 16 /
      24 / 48 Tri6 with exact stress, 4.16 / 3.09 / 1.84 with solved stress). So it is not
      solver error: one quadratic in x, y cannot follow a stress that turns with the ring
      over a whole patch, while the curved elements themselves can. The same wall as a
      straight-sided axisymmetric strip reads 1.04 at 8 elements. No cited change removes
      this; it dies out as the mesh is refined and reads too high, not too low. It was not
      seen on the coarsest Gmsh meshes of the same shapes (θ 1.00 to 1.02).
   2. *Gmsh meshes*: a few surface patches have few, one-sided points and extrapolate badly.
      With the exact stress θ was 0.98 to 1.00, with the solved stress up to 1.24 (`sphere`,
      1.4 mm). **Fixed:** the patches that meet at a node are now averaged with
      inverse-variance weights (least-squares prediction variance; source in
      `error_estimate.rs`, to be checked) instead of a plain mean.

   | Case | θ in 0.9.2 | θ in 0.9.3 |
   |---|---|---|
   | `sphere` on Gmsh meshes, 658 / 2591 / 4832 / 7273 / 11 488 Tet10 | 0.95 / 0.96 / 1.11 / 1.24 / 1.11 | 1.00 / 0.96 / 0.96 / 0.96 / 0.96 |
   | `lame` on Gmsh meshes, 697 / 1597 / 5920 / 11 461 Tet10 | 0.95 / 0.95 / 0.98 / 0.97 | 1.00 / 0.97 / 0.97 / 0.97 |
   | Regular ring, 24 / 48 Tri6 | 3.09 / 1.84 | 2.94 / 1.72 |
   | Regular quarter tube 20 mm long, 48 / 96 / 324 / 768 Tet10 | 2.17 / 1.54 / 1.25 / 1.15 | 1.78 / 1.55 / 1.12 / 1.00 |
   | Plane strain Tri6 (192 / 768 / 3072), gated | 1.149 / 1.030 / 1.022 | 1.110 / 1.010 / 0.999 |
   | Axisymmetric Tri6 (32 / 128 / 512), gated | 0.960 / 0.992 / 1.010 | 0.960 / 0.984 / 0.995 |
   | 3D Tet10 (384 / 1296 / 3072), gated | 1.138 / 0.994 / 0.961 | 0.986 / 0.919 / 0.914 |

   The last row moved a little below 1 on the regular mesh; it stays inside the band. On a
   regular thick tube (r 25 to 100 mm) the lowest reading rose from 0.73 to 0.80. Using only
   the patch of the node itself, only patches inside the part (Zienkiewicz & Zhu 1992), or
   mid-side sampling points were tried too; each was worse on some of these meshes.
   Tet4 and Tri3 are unchanged, and no stress or displacement changes.

11. **Load by equation and centrifugal load** (0.9.2, issue #300; `cases/linear_pressure.rs`,
   `cases/spinning_disc.rs`), gated (Tet10 / Tri6; Tet4 / Tri3 recorded), same pass bands.
   Exact statics (closed-form resultant and moment of a linear pressure, centrifugal totals,
   a constant equation equal to the plain value bit for bit) are solver tests in
   `crates/simplesim-solver/tests/field_loads.rs`.

   | Case | Model | Load | Target |
   |---|---|---|---|
   | `linear-pressure-bending` (every PR) | Bar 100 × 10 × 10 mm, section centred on X, ν = 0, clamped at x = 0 | pressure `10*y` MPa (an equation) on the end x = 100: zero force, moment k I = 8333 N·mm | pure bending: σxx = −k y, −50 MPa at (50, 5, 0) and 25 MPa at (50, −2.5, 0); tip UY = k L²/(2E) = 0.25 mm |
   | `linear-pressure-bending-2d` (every PR) | The same bar as plane stress (its face z = 5, 10 mm thick) | the same equation on the end edge | the same three values |
   | `spinning-disc-2d` (every PR) | Quarter disc r ≤ 100 mm, plane stress (thickness 10), rollers on the cuts | 10 000 rpm about Z, steel ρ 7.85e-9 t/mm³ | σr(50) = 26.633 MPa, σθ(50) = 30.399 MPa, rim u = 7.532e-3 mm |
   | `spinning-disc-axisym` (every PR) | Solid cylinder r ≤ 100 mm, 10 mm long, axisymmetric, rollers on both ends (ε_z = 0) | 10 000 rpm about its axis | plane strain disc: σr(50) = 27.670 MPa, σθ(50) = 30.745 MPa, rim u = 5.596e-3 mm |
   | `spinning-disc-3d` (nightly) | Quarter of the same disc in 3D, rollers on the cuts and both faces | 10 000 rpm about Z | the plane strain values |

   - Pure bending: the flexure formula σ = −M y / I and the end-moment deflection
     M x²/(2EI) (Gere & Goodno, *Mechanics of Materials*, 8th ed., sec. 5.5 and ch. 9;
     Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., pure bending of prismatic bars —
     sections to be checked). With ν = 0 the field u = (−kxy/E, kx²/(2E), 0) is the exact
     elasticity solution with the clamp (nothing for it to restrain), quadratic, so the
     quadratic elements are exact on any mesh and the meshes are coarse.
   - Rotating disc of uniform thickness, plane stress: σr = (3+ν)/8 ρω²(b² − r²),
     σθ = (3+ν)/8 ρω²b² − (1+3ν)/8 ρω²r², u = r(σθ − νσr)/E (Timoshenko & Goodier, *Theory
     of Elasticity*, 3rd ed., §32 — section and formulas written from memory, **to be
     checked**). Unit tests check the formulas satisfy radial equilibrium, compatibility and
     the free rim (so they are the exact solution whatever the book's numbering). With
     ε_z = 0 (both ends on rollers) the same formulas hold with E → E/(1−ν²),
     ν → ν/(1−ν) (plane strain substitution); that is the exact solution of the
     axisymmetric and 3D models, whereas a 3D disc with free faces would only approach the
     plane stress answer.

   When added (Tri6 / Tet10, coarse / medium / fine / automatic): bending cases 0.0000 % on
   every mesh (round-off); `spinning-disc-2d` σr 0.38 / 0.27 / 0.07 / 0.08 %, σθ 0.31 / 0.23 /
   0.06 / 0.07 %, u ≤ 0.003 %; `spinning-disc-axisym` σr 0.06 / 0.05 / 0.02 / 0.03 %, σθ
   0.02 / 0.02 / 0.01 / 0.01 %, u ≤ 0.006 %; `spinning-disc-3d` σr 0.22 / 0.11 / 0.01 / 0.04 %,
   σθ 0.25 / 0.14 / 0.05 / 0.03 %, u ≤ 0.004 %. The 3D case is nightly only (about 20 s in a
   debug build), like the 3D `lame` case.
12. **Cylindrical fixture and local coordinate systems** (0.9.2, issue #301;
   `crates/simplesim-solver/tests/cylindrical_lcs.rs`, the 2D test
   `local_system_in_a_tilted_plane` in `tests/solver2d.rs`, and the gated case
   `cylindrical-lame` in `cases/cylindrical.rs`), every pull request. The solver tests turn
   every model by a general rotation, so no direction lines up with a world axis, and read
   the results in the coordinate system that follows the part with
   `result_components::component_in` (the path the app and report use). Lamé: σ_r = A − B/r²,
   σ_θ = A + B/r², u_r = (1+ν)/E ((1−2ν) A r + B/r) with ε_z = 0 (Timoshenko & Goodier,
   *Theory of Elasticity*, 3rd ed., thick cylinder, §33 per the issue; Roark's *Formulas for
   Stress and Strain*, 8th ed., Table 13.5 — section and table to be checked); the tests check
   the formulas by substitution (equilibrium, boundary conditions, compatibility). Ring
   shear: u_θ = C r + D/r (derived in `hinge_elastic.rs`). Bands: Tet10 fine mesh,
   displacement 1 %, stress 3 % (a reaction force is a stress resultant: 3 %); exact relations
   to round-off.

   | Test | Model | Check | When added |
   |---|---|---|---|
   | Lamé tube, cylindrical fixture | Whole tube r 10–20 mm, 10 mm long, turned; 100 MPa on the bore; rollers on the ends; the outside holds only the turn round the axis | σ_θ(a) = 166.667 MPa, σ_r(15) = −25.926 MPa, u_r(a) = 9.5333e-3 mm; outside u_θ = 0 to 1e-12 | 0.099 %, 1.19 %, 0.020 % |
   | Lamé sector, given radial movement | 90° sector of the same tube, turned; bore moved out by δ = 0.01 mm; rollers on the cuts and ends | σ_θ(a) = 174.825 MPa, σ_r(15) = −27.195 MPa (p* = 104.895 MPa), radial reaction p* a (π/2) h = 16 476.9 N; bore u_r = δ to 1e-12 | 0.088 %, 1.19 %, 0.000 % |
   | Given turn | Whole tube, turned; outside fixed, rollers on the ends; bore held radially and axially and turned by 0.005° | bore u_θ = θ a to 1e-12; torque about the axis 4π μ h D = 1.12474e5 N·mm; balanced by the outside to 1e-8 | 0.002 % |
   | Rotated axes | 10 mm cube (Tet10, interior nodes moved), 1000 N pull, set movements of zero on three faces; the same cube turned, with movements and force along a turned local system | R u = u′, R σ Rᵀ = σ′, local-axis stresses = world case, reactions in the system's axes = world case, all to 1e-9 | 4e-15 (u), 1e-14 (σ) |
   | 2D local system | Plane stress square in a tilted plane, set movements and force along a system lying in the plane | exact uniaxial stress and displacement, reaction in the system's axes, to 1e-9 | passes |
   | `cylindrical-lame` (bench, gated) | Quarter tube r 10–20 mm (Gmsh); bore moved out by δ = 0.01 mm by a cylindrical fixture; 50 MPa outside; rollers on the cuts and ends | UX at (20, 0, 5) = u_r(b) = 4.5909e-3 mm; SY at (10, 0, 5) = σ_θ(a) = 147.552 MPa | Tet10 4 / 2 / 1 mm / auto: UX 0.019 / 0.0071 / 0.0005 / 0.0018 %; SY 0.31 / 0.058 / 0.22 / 0.0038 % |

   The cut planes and the ends are rollers and the bore is held only by the given radial
   movement; a study needs a load, so the bench case adds the outside pressure (A and B
   from σ_r(b) = −q and u_r(a) = δ, solved and checked in its unit test). The bore point
   lies on the edge where the fixture meets a cut-plane roller, where the Tet10 nodal
   stress moves by a few tenths of a percent between meshes (as in `hinge-lame`).
13. **Loads on part of a face** (0.9.3, issue #327;
   `crates/simplesim-bench/tests/split_reactions.rs`), every pull request. A pressure
   p = 2.5 MPa on one piece of a split face or edge; the force the supports carry must be
   the pressure times the area. Real CAD parts, meshed by Gmsh (Tet10 / Tri6) and run as a
   study. The areas are elementary geometry, derived in the test file. Straight borders are
   followed exactly by the mesh, so those cases allow 1e-8; the circle is followed by
   parabolas and is allowed 0.05 %.

   | Test | Model | Closed form | When added |
   |---|---|---|---|
   | Circle on a flat face | Plate 40 × 30 × 10 mm, bottom fixed; circle Ø 16 mm on the top | p π d²/4 = 502.655 N | 0.011 % |
   | Plane cut on a flat face | The same plate, top cut at x = 13 mm | p · 13 · 30 = 975 N | < 1e-12 |
   | Plane cut on a cylinder | Rod r = 10, L = 50 mm, one end fixed; side cut by the plane x = a = 6 mm | p · 2√(r² − a²) · L = 2000 N across the rod | < 1e-12 |
   | Whole face, then split | The plate with the whole top loaded and the bottom fixed, before and after a circle and a cut through both | 3000 N both times | < 1e-12 |
   | Edge in 2D | Plane stress, 6 mm thick; the top edge split at 7 mm from one end and at 45 % from the other | p · 15 · 6 = 225 N | < 1e-12 |

   The pieces themselves (areas adding up to the whole face, volume and outer box
   unchanged, ids kept) are checked in `crates/simplesim-mesh/tests/split.rs`.

13. **Adaptive meshing** (0.9.3, issue #328; `crates/simplesim-bench/tests/adaptive.rs`), every
   pull request, on Gmsh meshes. The study runs, each area gets the element size its
   estimated error asks for, and it runs again.

   *Size rule.* Zienkiewicz & Zhu 1987 (Int. J. Numer. Meth. Eng. 24, 337–357 — from memory,
   to be checked): the error of an element falls as h^p (p = 1 draft, 2 high quality) and all
   elements should have the same error. Applied to the new mesh this gives
   r = (c / ‖e‖²)^(1/(2p + d)) for the size ratio of each element (d = 2 or 3), with c from
   the target. SimpleSim's own choices: aim at 0.85 of the target, change a size by 0.3 to
   1.5 times in one pass, let sizes grow by 0.3 of the distance, at most 12 times the nodes in
   one pass.

   *Known answers with a stress peak*: a thick cylinder (ε_z = 0, r 2–40 mm) and a thick ball
   (r 2–20 mm) under inner pressure (Lamé; Timoshenko & Goodier, sections to be checked).
   First mesh 8 mm. "True error" is the exact error in the energy norm; "effectivity" is
   estimated over true error, asked to be in 0.8–1.25 (first draft mesh of the ball: 0.65–1.25,
   it has one or two elements round the bore). The true error must fall in every pass.

   | Case | Pass: nodes, true error, effectivity |
   |---|---|
   | Cylinder, Tri6, target 0.2 % | 1: 348, 7.87 %, 1.16 · 2: 3 826, 0.764 %, 1.03 · 3: 4 153, 0.173 %, 1.00 |
   | Cylinder, Tri3, target 5 % | 1: 96, 40.1 %, 0.87 · 2: 987, 13.2 %, 0.99 · 3: 2 002, 4.29 %, 1.00 |
   | Cylinder as axisymmetric wall, Tri6, target 0.2 % | 1: 59, 24.0 %, 1.07 · 2: 565, 4.21 %, 0.94 · 3: 5 970, 0.451 %, 0.95 · 4: 3 871, 0.172 %, 0.99 |
   | Ball, Tet10, target 1 % | 1: 1 868, 12.7 %, 1.15 · 2: 17 991, 1.40 %, 0.98 · 3: 17 538, 0.872 %, 0.99 |
   | Ball, Tet4, target 10 % | 1: 308, 58.2 %, 0.70 · 2: 2 556, 18.2 %, 0.94 · 3: 6 552, 9.36 %, 0.98 |

   *Against an even mesh* (the test asks: the even mesh has more nodes and still a larger true
   error):

   | Case | Adaptive | Even mesh |
   |---|---|---|
   | Cylinder, Tri6 | 4 153 nodes, 0.173 % | 23 844 nodes (0.5 mm), 0.963 % |
   | Cylinder, Tri3 | 2 002 nodes, 4.29 % | 6 033 nodes (0.5 mm), 15.4 % |
   | Ball, Tet10 | 17 538 nodes, 0.872 % | 30 921 nodes (1 mm), 7.18 % |
   | Ball, Tet4 | 6 552 nodes, 9.36 % | 7 936 nodes (0.8 mm), 39.9 % |

   *Peak stress*: `kirsch-2d` from 8 mm, Tri6: SX at the hole is off by 15.4, 2.03 and 0.11 %
   (432, 4 792 and 2 514 nodes); estimated error at the highest stress 14, 2.3 and 0.6 %.

   *Sharp corners.* An L-shaped part (60 mm legs, 20 mm wide, 10 mm thick, pulled) in plane
   stress and 3D, draft and high quality. Near a sharp 90° inside corner the exact stress
   rises as h^-0.4555 (Williams 1952, to be checked), at a rounding it settles. A place is
   reported when its shape allows such a stress **and** the passes show a rate of at least 0.1
   with an error that does not fall as h^0.5. The shape is the angle between the CAD faces
   (in 2D the CAD edges) themselves, not between mesh facets, so a rounding with one element
   across it is still smooth (`crates/simplesim-mesh/tests/cad_angles.rs`: 90°, 270° and 180°
   at plain, sharp and rounded junctions, ring-shaped and free-form fillets too).

   | Case | Result |
   |---|---|
   | Sharp, 2D / 3D | found in all four; rate 0.46 and 0.26 (Tri6, Tri3), 0.25 and 0.33 (Tet10, Tet4); 0.33–0.47 % of the volume left out |
   | Rounding 0.5 and 3 mm in 2D, 3 mm in 3D | not reported; the stress settles (3 mm: 161, 170 MPa in Tri6) |
   | Rounding 0.5 and 1 mm in 3D (nightly) | not reported |
   | Boss (r 10, 20 mm high) on a 60 x 60 x 10 plate, 1 mm fillet, Tet10, 5 mm | not reported (up to the review of #328 it was, with rate 0.31); 0.5, 1 and 2 mm at 8 and 5 mm, Tet10 and Tet4: nightly, not reported |
   | The same boss without a fillet | reported at the junction, rate 0.35 (Tet10, 8 mm) |
   | Fixed end face, 2D | both ends of the border found; rollers (cuts through symmetry) are not |
   | Fixture on a piece of a split face (3D) or edge (2D) | every new mesh keeps the piece; its border inside the flat side is reported |
   | First mesh already meets 5 % | the corner is named from its shape, nothing is left out |

   *Estimated error at the highest stress*: √(Σ‖e‖² / Σ(‖u‖² + ‖e‖²)) over the elements that
   touch the node with the highest von Mises stress outside the sharp-corner areas, so it is
   relative to the stress at that place.

   *Limits of the method.* The target is the error of the whole part: a small rounding can
   still have a large error at its peak when the target is met (0.5 mm rounding: 11 % at the
   peak, 0.3 % overall), which is why the error at the highest stress is shown and warned
   about. The first draft mesh of a very sharp peak reads too low (0.70 above).

14. **Assemblies** (0.9.4, issues #340 to #345; `crates/simplesim-bench/tests/assembly/`),
   every pull request. Real solids, joints found as in the app, meshed by Gmsh; draft (Tet4)
   and high quality (Tet10) where both are named. Every reference is statics, Hooke's law or an
   exact solution that is derived in the text of the test, or the same shape as one solid.
   "Round-off" is a relative 1e-8. **Every run** of the suite also checks to round-off that
   loads and reactions balance (forces and moments) and that every connector is in balance by
   itself.

   *Joints*

   | Case | Reference | Largest difference | Tolerance |
   |---|---|---|---|
   | Two bonded blocks, one mesh, Tet4 and Tet10: movement, stress | one solid, same mesh | 0 | round-off |
   | The same: error estimate | one solid: 41.59 % (Tet4), 3.776 % (Tet10) | 0 | 1e-6 of it |
   | The same: force and moment in the joint | statics (200, 70, −100) N, (0, 2500, 1750) N·mm | 2e-10 N, 3e-9 N·mm | 1e-5 N, 1e-3 N·mm |
   | Bar bonded in a hole; three parts meeting on a line | one solid, same mesh | 0; 6e-15 | round-off |
   | Patch test: even stress through a tied joint of two meshes, Bonded and Sliding, Tet4 and Tet10 | exact | 2.3e-13 of the stress | round-off |
   | Tied cantilever, Tet10: movement of the end | the same with one mesh | 0.007 % | 1 % |
   | Tied round bar in a hole, twisted: turn | the same with one mesh | 0.14 % (torque: 3e-15) | 1 % |
   | Bar across a gap of 0.005 mm | exact, the gap adds nothing | 2e-14 | 1e-7 |
   | Bar of two materials, one mesh and tied, Tet4 and Tet10 | Hooke's law | 2e-15 | round-off |
   | Beam of steel and aluminium in bending, Tet10, one mesh and tied: all stresses | transformed-section theory (exact here, one Poisson's ratio) | 4e-12; 6e-12 | round-off |
   | The same with Tet4: turn of the ends, size 4 and 2 mm | the same theory | −21.8, −5.5 %; tied −29.5, −6.4 % | falls by 2.5 or more when the size is halved (theory: 4) |
   | Two materials pressed together, Sliding | exact | 6e-15 | round-off |
   | Bar twisted in a sliding hole, Tet10, one mesh and tied | the bar alone; the hole takes no torque | 0.016, 0.010 %; 2e-11 of it | 0.1 %; 1e-3 of it |
   | Sliding joint that is pulled | 10 MPa on 100 mm² reported | 2e-12 | 1e-6 |
   | Own weight, a density for each part | statics | 6e-17 N | 1e-9 N |
   | Plate and bridge on two feet, the small one (3 % of the contact) 0.00005 mm above the plate, Tet10, Bonded and Sliding: joined area; movement | exact area; the same with the foot touching, one mesh | 5e-12 mm²; 0.5, 0.6 % | 1 %; 5 % (coarse mesh at a small sharp foot) |
   | Thick and thin pin in two holes, the thin one (4 %) with 0.00005 mm of play, the same | the same | 0.003 %; 0.6, 0.4 % | 1 %; 5 % |
   | Part of wood (orthotropic), and two bonded ones, turned with the load; direction from axes, an edge or a face | the same part not turned, same mesh turned: u' = R u, same von Mises | 7e-12 | round-off |

   *Connectors*

   | Case | Reference | Largest difference | Tolerance |
   |---|---|---|---|
   | Rigid link, Tet4 and Tet10: force, moment, shape kept | statics; no change of length between any two points | 3e-8 N·mm; 1e-16 | 1e-4 N·mm; round-off |
   | Rigid link in a pulled bar, also with rollers on its faces | F L/(E A) | 5e-14 | round-off |
   | Spring between two parts, starting force | Δ = (F − N₀)/k | 1e-12 | 1e-9 mm |
   | Spring to the ground as the only support | statics, Hooke's law | 5e-9 N·mm; 2e-13 mm | 1e-4 N·mm; 1e-9 mm |
   | Two springs that share a load 1 : 3 | Hooke's law | 6e-6 | 1e-5 |
   | Pin in a fork of stiff parts: shear, bending F S/4, movement, combined stress | beam theory with shear, by hand | 6e-8, 1.1e-4, 1.4e-4, 8e-5 | 1e-3 |
   | The same, "fully stiff": shear; movement over the real pin's | F/2; 0 | 4e-5; 3e-5 | 1e-3 |
   | Pin in a steel fork, Tet4 and Tet10: shear in each half | F/2 by symmetry | 0.05, 0.003 % | 1 % |
   | Pin with "stops turning" and "stops sliding"; part held by pin and spring only | statics | 2e-8 N·mm; 7e-9 N | 1e-3 N·mm; 1e-6 N |
   | Four bolts tightened to 10, 14, 6 and 0 kN, nothing else: force in each (Sliding Tet4 and Tet10, Bonded Tet10) | the typed force | 1e-15 | round-off |
   | Bolt through a sleeve between stiff plates, F₀ = 12 kN, then pulled with P = 9 kN: extra force in the bolt | P k_b/(k_b + k_s) = 3572.7 N | 7e-6 | 1e-3 |
   | The same: force left in the sleeve | bolt force − P | 3e-6 N | 1e-3 N |
   | Bolt without a joint, pushed sideways: movement, bending, combined stress | cantilever with shear | 3.3e-5, 1e-8, 1e-8 | 1e-3 |
   | Bolt in a threaded hole, torque 24 N·m, K = 0.2 | T/(K d) = 15 kN; statics for a sideways load | 3e-15; 5e-10 N | 1e-4 N |

   *Adaptive meshing.* L of two bonded blocks to 5 % against one solid with an even 3 mm mesh:
   work of the load −0.47 % (asked: 1 %; −0.85 % against a 2 mm mesh); the edge of the joint is
   left out and named. Two lugs with a pin and a sliding joint, one mesh and tied: the target is
   met, both parts get finer, the pin's area is left out, the tied joint is not.

   *How the pin and bolt cases reach beam theory.* Their parts are 1 000 to 10 000 times stiffer
   than steel, so that only the pin or bolt gives way. In real parts the hole gives way too, and
   the bolt or pin is a beam on it; without contact that part is not proven here.

   *Sources still to be checked:* Nitsche 1971 and Becker, Hansbo & Stenberg 2003 (tied joints),
   Warburton & Hesthaven 2003 (a constant, also checked by a test), Cowper 1966 (shear in a round
   bar), Shigley chapters 3, 5 and 8 (combined stress, bolted joints).

   *Cost* (2 blocks of 50 × 40 × 40 mm, 2.2 mm Tet10, one cloud machine, one or two runs each,
   ±10 %):

   | | Nodes | Mesh | Solve | Peak memory |
   |---|---|---|---|---|
   | One solid | 104 400 | 2.5 s | 18.0–20.0 s | 3.96 GB |
   | Two bonded parts | 111 579 | 2.9 s | 21.5–22.5 s | 4.21 GB |
   | Two meshes, tied | 111 800 | 2.5 s | 22.1 s | 4.30 GB |
   | Sliding, and a rigid link | 111 579 | 2.8 s | 20.2 s | 4.11 GB |
   | Bonded, and two springs | 111 579 | 2.2 s | 23.8 s | 4.24 GB |

15. **Fine models** (0.9.5, issue #356; `crates/simplesim-bench/tests/fine_benchmarks.rs`),
   every pull request, gated, Tet10. A fine model (submodelling) is a small area of a part with
   its own fine mesh; its cut faces move as a full run with a coarse mesh moved them. Each case
   runs the coarse full run and the fine model through `run_fine_study`, and one **equally fine
   full run**: the coarse full run plus one box mesh control as large as the area, with the
   fine model's element size (growth 1.5), 24 elements round a circle and the same smallest
   element size. Bands: **displacement 1 %, stress 3 %** for the fine model. The boxes, sizes
   and places that are read were chosen before the first run, **except the near cut and the full
   run of the cut-too-near case** (see below).

   *Run them:* `SIMPLESIM_REQUIRE_GMSH=1 cargo test --release -p simplesim-bench --test
   fine_benchmarks -- --nocapture --test-threads 1` (prints every number below). The nightly
   case: add `--ignored`.

   *Cases* (mm, N, MPa; steel E = 200 000, ν = 0.3; "full" and "fine" are element sizes):

   | Case | Model and load | Area (X, Y, Z) | Full / fine | Reference |
   |---|---|---|---|---|
   | Plate with a hole | Strip 120 x 40 x 2, hole r = 5, pulled with 100 MPa; a quarter in half the thickness | −1..15, −1..15, −1..2 | 5 / 0.75 | Stress: finite-width formula, 322.98. Movement: equally fine full run |
   | Shoulder fillet | Flat bar 40 to 30 wide, 5 thick, fillet r = 1, pulled with 100 MPa; half of it, half the thickness | 53..67, 9..21, −1..3.5 | 5 / 0.5 | **A converged full run of SimpleSim (self-comparison, not independent)** |
   | Cantilever, loaded end partly in the area | 100 x 20 x 20, fixed at x = 0, 500 N total force down on x = 100 | 40..101, −1..12, −1..21 | 10 / 4 | Stress: beam theory, 15. Movement: equally fine full run |
   | Cantilever, wall in the area | The same | −1..50, −1..21, −1..21 | 10 / 4 | Stress: beam theory, 26.25. Movement: equally fine full run |
   | Total force on a cut face | Bar 100 x 20 x 20 on three planes of rollers, 40 000 N pull | 70..101, −1..12, −1..12 | 10 / 4 | Hooke's law (exact): 100, 0.05 |
   | Cut too near the hole | The plate | −1..5.25, −1..5.25, −1..2, then the plate's area | **8** / 0.75 | Near: cut check fails **and** the stress is more than 5 % wrong. Larger: passes, within 3 % |

   *Results* (error against the reference; all inside the bands, all cut checks as asked):

   | Case, quantity | Full run | Fine model | Equally fine full | Cut check |
   |---|---|---|---|---|
   | Plate, SX at the hole (0, 5, 0) | −10.08 % | +0.43 % | +0.99 % | 0.39 %, passes |
   | Plate, UX at (5, 0, 0) | +0.44 % | −0.26 % | (reference) | |
   | Fillet, highest von Mises on it (296.3) | −4.11 % | −1.76 % | −1.20 % | 0.66 %, passes |
   | Fillet, UX at (61, 15, 0) | −0.11 % | −0.01 % | −0.01 % | |
   | Loaded end, SX at (60, 4, 20) | −0.43 % | −0.13 % | −0.05 % | 3.42 %, passes |
   | Loaded end, UZ at (80, 4, 10) | −0.10 % | −0.09 % | (reference) | |
   | Wall, SX at (30, 10, 20) | +0.45 % | −0.26 % | +0.11 % | 1.97 %, passes |
   | Wall, UZ at (30, 10, 10) | −0.98 % | −0.88 % | (reference) | |
   | Cut face force, SX and UX | 0.000 % | 0.000 % | 0.000 % | 0.00 %, passes |
   | Cut too near, SX at the hole | −8.65 % | **−7.04 %** | | **9.19 %, fails** (limit 5 %) |
   | The same, larger area | −8.65 % | +0.40 % | | 0.43 %, passes |

   *The inputs of the cut-too-near case were chosen after seeing results*, to get a failure
   with a clear margin (1.8 times the limit, so that another computer's mesh does not turn it)
   on a fine model that really is wrong. The first inputs, chosen before any run, were a full
   run of 5 mm and the area −1..6.5: **the check failed at 5.07 % although the fine model was
   right (+0.01 %). That is a known false alarm of the check.** What was tried (fine size 0.75;
   the area is −1..edge in X and Y; SX at the hole; a full run of 10 mm gave the mesh of 8 mm):

   | Edge | Full 5 mm: fine model, cut check | Full 8 mm: fine model, cut check |
   |---|---|---|
   | 6.5 | +0.01 %, 5.07 % fails | +0.32 %, 3.96 % passes |
   | 6.0 | −0.42 %, 4.91 % passes | −0.02 %, 5.10 % fails |
   | 5.75 | −0.95 %, 7.33 % fails | −0.77 %, 6.39 % fails |
   | 5.5 | −2.13 %, 8.42 % fails | −2.21 %, 8.35 % fails |
   | 5.4 | −3.31 %, 9.05 % fails | −3.45 %, 9.01 % fails |
   | **5.25** | −7.46 %, 7.69 % fails | **−7.04 %, 9.19 % fails (used)** |

   With a fine size of 1.0 the numbers at 5.25 and 5.4 are the same as with 0.75; with 0.5 they
   are −6.5 % and 8.9 % (full 5), −6.5 % and 10.5 % (full 8) at 5.25, and −3.5 % and 9.6 %,
   −3.7 % and 9.4 % at 5.4. The larger area passed in every run tried (0.39 to 0.43 %).

   *Size and time* (release build, one quiet cloud machine with 4 processors, three runs;
   "full + fine" is both runs together, mesh and solve):

   | Case | Nodes: full + fine model | Nodes: equally fine full | Nodes inside the area: fine / equally fine | Time: full + fine model | Time: equally fine full |
   |---|---|---|---|---|---|
   | Plate with a hole | 964 + 6 341 | 7 757 | 6 341 / 5 672 | 0.44–0.50 s | 0.50–0.60 s |
   | Shoulder fillet | 2 552 + 24 887 | 24 548 | 24 887 / 19 050 | 2.3–2.7 s | 2.2–2.7 s |
   | Loaded end | 579 + 2 572 | 3 116 | 2 572 / 1 996 | 0.20–0.23 s | 0.22–0.25 s |
   | Wall | 579 + 3 234 | 3 643 | 3 234 / 2 938 | 0.27–0.29 s | 0.25–0.30 s |
   | Cut face force | 579 + 1 384 | 1 688 | 1 384 / 577 | 0.13 s | 0.12–0.13 s |

   The gated cases take about 13 s together in a test build.

   *Nightly:* the fillet's reference (28 085 nodes: 296.31 MPa, 0.0229657 mm) against a finer
   one (65 628 nodes: 297.42 MPa, 0.0229659 mm) must agree within a third of the bands
   (measured 0.37 % and 0.001 %).

   *Sources.* Finite-width plate: R. E. Peterson, *Stress Concentration Factors*, 1974, chart
   4.1, `Ktn = 3.00 − 3.13 x + 3.66 x² − 1.53 x³`, x = d/W, peak = gross stress · Ktn / (1 − x)
   (as in the `kirsch` case; from memory, **to be checked**). It is for a thin plate; this one
   is 2 mm thick. Beam theory σ = M c / I: Gere & Goodno, *Mechanics of Materials*, 8th ed.,
   section 5.5 (**to be checked**). Hooke's law needs none. There is no independent reference
   for the fillet or for the movements marked "equally fine full run".

   *Time and memory on a larger part* (`time_and_memory_on_a_larger_part`, run by hand; release
   build, the same kind of machine, three runs; inputs chosen before the first run). A block of
   400 x 200 x 40 with three through holes of radius 15 at x = 100, 200, 300, held at one end
   and pulled with 400 kN; full run 8 mm; at each hole a fine model of 70 x 70 mm through the
   thickness, 3 mm. "One full run" has a box mesh control of the same size and 3 mm there.

   | What | Nodes | Time | Most memory |
   |---|---|---|---|
   | Full run + fine model 1 | 49 135 + 47 911 | 11.8–12.7 s | 0.98 GB |
   | Fine model 2, from the same full run | 48 191 | 6.1–6.3 s | 0.99–1.01 GB |
   | Fine model 3, from the same full run | 47 997 | 5.8–6.2 s | 0.98 GB |
   | One full run, fine at hole 1 | 144 327 | 30.1–30.8 s | 4.64 GB |
   | One full run, fine at all three | 222 635 | 57.0–58.7 s | 8.25–8.30 GB |

   Stress along X at the side of each hole, mid-thickness (MPa): full run of 8 mm 147.6, 152.9,
   149.5; fine models 151.5, 145.0, 153.3; one full run fine at all three 151.9, 145.8, 155.2.
   So the fine models are 0.3, 0.5 and 1.2 % below it (cut checks 0.49 to 0.54 %). This is one
   part and a comparison of SimpleSim with itself, not a reference.

   *What these benchmarks do not show.*
   - **No time saving on small parts.** On the gated cases a full run refined with a box mesh
     control takes about as long as the full run and the fine model together. The saving on a
     larger part is measured on one block only (above). A full run with a fine mesh
     everywhere is not measured either.
   - "As fine" is the same typed element size. By node count the fine model is 1.1 to 2.4 times
     finer inside the area (a small piece meshed alone gets smaller elements at its sides).
   - A fine model is only as right as the movement of its cut faces. In the wall case its
     movement is off by 0.88 %, nearly the full run's 0.98 % and close to the 1 % band: a
     coarser full run would probably fail it, and a finer fine mesh would not cure that.
   - The cut-too-near case shows one clear failure, chosen for its margin; it says nothing
     about how often the check is right. The `cut_check` module notes of the solver have the
     measured misses and false alarms.
   - Every full run here is Tet10 and fairly regular. No draft full run, no free-form faces, no
     curved cut, no sharp corner, no orthotropic material, no gravity, no inertia relief and
     no adaptive full run is measured here (several are tested in `tests/fine_study.rs`).
   - Only the listed places are compared, not the whole area.
16. **Shells and frames of beams** (0.9.6, issues #364 and #365;
   `crates/simplesim-bench/tests/thin/`), every pull request. Real studies: CAD files, commands, Gmsh
   and the study run, with high-quality shell elements unless it says draft. References are statics,
   beam and shell theory derived in the text of each test, or a fine solid model. **Every run** also
   checks to a relative 1e-8 that forces and moments balance, and that the reactions of the fixtures
   add up. The elements alone are tested in `simplesim-solver` (`shell_tests.rs`, `beam_tests.rs`,
   `section_tests.rs`).

   *Shells*

   | Case | Reference | Largest difference | Tolerance |
   |---|---|---|---|
   | Square plate on supports under pressure: movement; moment; stress | Navier's series, without shear (which adds about 0.2 % to the movement) | 0.40; 0.19; 0.23 % | 0.5; 1; 1 % |
   | Tube under pressure, CAD face as the middle, the top and the bottom: hoop force; movement | thin-wall theory for the pressure on the real side | 0.13; 0.12 % | 0.2; 0.5 % |
   | The same tube with a fixed edge: moment at the edge; stress there | edge bending of a long tube | −4.2; −3.9 % | 6 % |
   | Tank with flat ends: moment at the rim, on the tube and on the lid; bulge; moment in the middle | tube and plate joined at the rim | −1.6, +0.9; −1.1; −0.7 % | 3; 2; 1 % |
   | Tank with round ends: stress round and along the tube; in the ends; widening | membrane theory | 0.5; 0.02; 0.01 % | 1 % |
   | Hopper: cone under pressure with a fixed rim, stress round and along it, away from the rim | membrane theory | −0.10; 0.003 % | 1.5 % |
   | Bent bracket, three loads, picked from the outside and from the inside: tip; stress along the arm | the same bracket as a solid, 19 033 nodes | 0.65; 0.10 % | 1; 2 % |
   | Strip of two thicknesses, pulled, with flush middles and flush tops: force, stress, moment | statics | 0.8 % | 3; 1 % |
   | Draft elements, strip in bending: tip; stress half-way | beam theory | −0.08; −3.2 % | 1; 6 % |
   | Every load on faces, edges and the whole shell against its total force and moment | statics | 1e-7 of it (weight and spinning: the area of the mesh, 1e-7) | 1e-6 |
   | Fixtures on a strip and a tube; rigid remote load on a flange | statics; torsion; plate theory | 0.006 %; 0.22 % | 0.2; 1 % |

   *Why the edge of a tube reads low.* The moment falls from its peak to nothing within about
   √(R t). It is −5.0, −3.6 and −2.6 % with elements of 6, 4 and 2.5 mm (R = 100, t = 2 mm:
   √(R t) = 14 mm). Elements there must be about 0.2 √(R t) for 3 %. The automatic mesh has 0.3 √(R t) at such
   edges (section 19).

   *Frames*

   | Case | Reference | Largest difference | Tolerance |
   |---|---|---|---|
   | Cantilever with end and line load: forces, stress, factor of safety, tip | statics; Timoshenko | 1e-4 % (tip: the shear factor) | 0.02 % and less |
   | Beam on two supports, one end a hinge | statics; Timoshenko | −0.07 % (middle) | 0.1 % |
   | Portal frame with fixed feet and a sideways load: sway, corner moments | frame theory without shear and stretch | 0.05; −0.01 % | 0.3 % |
   | Truss with hinges: forces, reactions, movement | statics; energy | round-off | 1e-6 % |
   | Two arms of a channel section in space: torque, bending, stress | statics about the shear centre | round-off | 1e-6 % |
   | Every load on beams and points against its total force and moment | statics | 1e-13 of it | 1e-8 |
   | Channel 700 mm long held at one end, 500 N across: estimate of held warping | 11.5 MPa, worked out apart | −0.4 % | 1 % |
   | The same with two points 0.05 mm off the line; a thin channel, straight, as an arc of 0.5° and of 60° | the straight one; one warning each | 0.4; 0.1 % | 0.5; 1 % |
   | 1200 beams in a line, fixed at both ends, F in the middle | F L³/(192 E I) | −0.0001 % | 0.01 % |
   | Very slender or thin: that line, a wire Ø1 × 10⁶, a strip 200 × 50 × 0.01: accuracy of the solution; balance of forces | the limits of the solve checks | 7e-7; 1e-9 | 1e-6 |

   *Side by side.* A block, a plate and an arm in one study give what each gives alone: movements to
   3e-12, von Mises stress to 5e-12. Bonded solids beside a frame give what they give without it.
   Without fixtures (soft springs, inertia relief) a shell and a frame give the forces of statics.

   *Solids are unchanged.* A study without shells and beams goes through the same steps as before.
   For the change that added them, movements, stress, strain, reactions, checks, joints and error
   estimates of 96 runs of the assembly suite were compared bit for bit with the build before: 94 are
   equal, and the other two differ by as much from one run of the old build to the next. The
   one-part studies of `baseline_0_9_3.rs` are bit for bit equal too.

   *Time* (one cloud machine, release build, one run; solving includes the results):

   | | Nodes | Unknowns | Mesh | Solve |
   |---|---|---|---|---|
   | LE5 as a shell, fine | 12 273 | 73 638 | 0.1 s | 2.1 s |
   | LE3 as a shell, fine | 40 648 | 243 888 | 1.0 s | 7.7 s |
   | LE10 as a solid (Tet10), fine, for comparison | 57 801 | 173 403 | 1.5 s | 8.6 s |

   *Sources still to be checked* are marked in the texts of `shell.rs`, `beam.rs` and the tests.

17. **Joints of sheets and beams** (0.9.6, issue #366;
   `crates/simplesim-bench/tests/thin/joints.rs`), every pull request, with the same checks on every run.
   The joints are found by the program. What the search finds is tested by itself in
   `simplesim-mesh/tests/sheet_joints.rs`: lengths, areas and distances of T, corner, butt and lap
   joints, a box of four plates, sheets on solids, beams on sheets, for surfaces and for picked faces.

   | Case | Reference | Difference | Tolerance |
   |---|---|---|---|
   | T of two plates, sideways load on the web: movement, elements of 12 and 4 mm; web twice as fine | beam theory with shear | −0.7, +0.01; −0.7 % | 1, 0.1; 1 % |
   | The same: force and moment of the joint; along the joint | statics; even | round-off; 0.09 % | 1e-8 |
   | The T, sideways and pulled | one solid, Tet10 of 2 mm | −3.0; +3.4 % | 4 % |
   | The T as faces picked on the solid against two surfaces | each other | 0.15; 0.0003 % | 0.2 % |
   | Corner of two plates, sideways; up | one solid, Tet10 of 2.5 mm | +0.3; −0.1 % | 3 % |
   | Lap joint of two strips, pulled: how far it bends, four pairs of meshes | beam theory (known forces) | −0.7 to +0.6 % | 3 % |
   | Square tube of four plates, twisted, elements of 20 and 8 mm | Bredt's formula; the exact section (−0.7 %) | −3.5; −2.3 % | 5 % |
   | Two strips on each other, bent: bonded; sliding | beam of twice the height; two beams | 0.07; 0.006 % | 0.2 % |
   | Two sheets on each other, bonded or sliding, one end **moved** by 1 mm: the work of a load along these movements; the sum of two runs | the force that holds the end still under that load (Betti); one run with both | below 0.0001 %; round-off | 1e-3 %; 1e-8 |
   | The same with a solid as the lower strip | the same | 0.05; 0.03 % | 0.2 % |
   | Plate with a flat bar along it, the bar as a beam; as a second sheet | theory of composite sections, without shear | +1.3; +0.6 % | 1.5; 1 % |
   | Sheet on a thick block, bent; sheared along itself; pulled; elements of 20, 10 and 5 mm | one solid, Tet10 of 3 mm | −4.2 to −1.7; ±1; ±0.6 % | 5 % |
   | Tube Ø 20 × 2 standing on a plate of 4 mm, sideways and pushed; elements of 20 to 2.5 mm | one solid, Tet10 of 2.5 mm | −3.0 to +1.0 % | 5 % |
   | Nine posts on plates, see below | solids, Tet10 of 2 mm | −4.4 to +5.9; channel +8.3 % | 6.5; 9 % |
   | Web of 6 on a base of 2 mm, three loads; elements of 8 and 3 mm | one solid, Tet10 of 1.5 mm | −3.3 to +3.0 % | 5 % |
   | The same with the tube as a sheet, its round edge on the plate; elements of 10 and 5 mm | the same solid | +5.0 to −2.1 % | 6 % |
   | Tube pushed 30 mm into a sleeve, pulled; twisted; elements of 10 and 5 mm, draft ones of 4 mm | thin walls, without bending | +2.4; +0.2 % | 3; 0.5 % |
   | Torque on a post: turn of the plate, elements of 10 and 5 mm | the same with 2 mm | up to 1.8 % | 5 % |
   | Frame of square tubes, alone; with a cover on it | one solid, Tet10 of 6 mm | −15; −12 % | 16; 12 % |
   | The T without fixtures (inertia relief), pulled at the web: force of the joint | the plate's share of the volume | 1e-7 | 1e-6 |
   | Everything turned as one piece; the two sides swapped | no force; the same with the other sign | round-off | 1e-8 |

   *A wall on a plate that is held at its end* (`corner_joints::a_wall_on_a_held_plate`). Plate 200 × 600, wall 100 high on
   its middle, both 5 thick, only the end of the plate held, own weight: how far the free end goes down (mm).
   "Three" and "two" are plates of three faces across and of two faces beside the wall.

   | Elements | One part | Two parts before | Now | Three faces | Two faces |
   |---|---|---|---|---|---|
   | 20 mm | 0.472 | 0.310 | 0.477 | 0.478 | 0.474 |
   | 8 mm | 0.502 | 0.428 | 0.502 | 0.503 | 0.502 |

   Two causes. (1) The end of the wall goes through the end of the plate and touches it over 5 mm; that was found as a joint
   of its own, so the fixture of the plate held the wall too. An edge that goes through a sheet is now no joint where
   others connect the two sheets (`simplesim-mesh`, `sheet_joints.rs`). (2) Without that joint two parts moved 19 % **more** than
   one (0.561 with 20 mm), as the last node of the wall could leave the plate: the last elements of a joined edge now have
   a hat for their middle node too. One part itself is 7 % too stiff with 20 mm (0.509 with 4 mm).
   *Limit:* against 8 mm (0.502) the T is 12 % too stiff as one part with elements of 40 mm (0.441) and 10 % as two (0.451), 6 and 5 %
   with 20 mm, and 8 and 7 % with the automatic mesh (0.461 and 0.464). From about 10 % on a note says so (section 19, "Large
   elements at a T"). The plate is held at one end and the wall
   hangs on it there, so the stress is high in a small place that large elements do not show.

   *A lid that goes on beyond its wall* (`corner_joints::a_lid_that_goes_on_beyond_its_wall`). Tube, middle at 100 from the axis,
   200 long, and a flat lid, both 10 thick, 1 MPa on the inside of the lid. How far its middle moves (mm), for a lid of this
   radius as a second part, against the same thing as one part (%); wall and lid with elements of these sizes:

   | Lid | 12, 12 | 12, 6 | 6, 12 | 24, 3 | draft 6, 6 |
   |---|---|---|---|---|---|
   | 100 | 0.1293 (0.0) | 0.1294 (0.0) | 0.1293 (0.0) | 0.1293 (0.0) | 0.1289 (0.0) |
   | 102 | 0.1284 (−0.5) | 0.1297 (+0.4) | 0.1284 (−0.5) | 0.1291 (−0.1) | 0.1258 (−2.3) |
   | 105 | 0.1300 (+0.8) | 0.1287 (−0.3) | 0.1300 (+0.8) | 0.1290 (−0.1) | 0.1277 (−0.7) |
   | 106 | 0.1294 (+0.4) | 0.1287 (−0.2) | 0.1294 (+0.4) | 0.1289 (−0.1) | 0.1266 (−1.5) |
   | 112 | 0.1271 (−0.3) | 0.1276 (0.0) | 0.1271 (−0.3) | 0.1276 (−0.1) | 0.1251 (−1.7) |

   One solid (Tet10 of 7 mm): 0.1138; one part of sheets is 13.5 % above it, as the corner of the solid is stiffer, and the note
   says about that (section 19). A square pot with sides of 200: 0.186 to 0.188 up to a lid of 105, one solid 0.170.
   Before, the side with the shorter elements was held. If that was the rim of the lid, it spanned from
   outside to outside (0.143 for a lid of 105). If it was the wall, only the outermost ring of elements of the lid
   could hold it (0.141 with 2.3 mm). Now the edge that is nearer to the other sheet is held, on the whole face. The order of the
   parts changes nothing, also with two thicknesses (next table), and adaptive meshing from 30 mm stays within 1.1 % of one part.
   *Less exact:* draft elements of 12 mm, down to −4.9 % for lids of 102 to 106, as the lid bends sharply at a line that
   is not a side of its elements.
   *The pressure:* it counts where the lid is open, inside the wall and beside it, the same as one part or as two
   (28 353 N up to a lid of 105, 29 016 N for 106; section 19, "Lids that go on beyond their wall").

   *A wall that is cast into a block* (`corner_joints::a_wall_that_is_cast_into_a_block`). Block 100 × 100, held at one side; wall 80 long and 60
   high above it, 100 N across its upper edge; the wall as a sheet drawn down to the far side of the block. Movement in 0.01 mm:

   | Block/wall | Joined at its lower edge (before) | At its upright ends only (one version between) | Now, where it comes out | Standing on the block | One solid |
   |---|---|---|---|---|---|
   | 10/5 | 7.17 | 7.72 | 5.13 | 5.12 | 5.25 |
   | 20/5 | 9.70 | 6.08 | 4.18 | 4.18 | 4.30 |
   | 40/5 | 18.4 | 6.24 | 4.00 | 4.05 | 4.16 |
   | 12/3 | 31.9 | 32.8 | 18.5 | 18.6 | 19.1 |
   | 30/10 | 0.95 | refused | 0.63 | 0.64 | 0.63 |

   The first two columns are from a review, with a slightly smaller movement in all cases (4.81 for 10/5 standing on the block). An edge less than
   1.5 thicknesses deep is held between its own place and the surface, and up to half a thickness at its own place
   (`walls_that_go_a_little_into_a_block`): there this wall moves up to 11 % too much, most at one thickness, and shorter or thicker ones up to 27 %, with a note (section 19).

   *A lid that is not centred* (`corner_joints::a_lid_that_is_not_centred`). Its rim lies on the wall in one place and goes beyond it in
   another. The search took such a place for a corner of two edges, with the length where both ends touch. The wall was held all round
   all the same, so the movement was right within 1 %; but the length shown was too short, and the pressure was that of a
   corner. Now the way to see it that joins more counts, here the wall standing on the lid. Load against one part:

   | Lid | Length before | Now | Load before | Now | Movement now |
   |---|---|---|---|---|---|
   | Round, 104, moved by 3 | 388 mm | 628 of 628 | +7.0 % | 0.0 % | +0.1 % |
   | Round, 105, by 0.5 | 350 mm | 628 | −0.4 % | 0.0 % | +0.7 % |
   | Square, 104, by 3 | 798 mm | 798 of 800 | −0.1 % | −0.1 % | +0.1 % |
   | Square, 104, turned by 2° | 503 mm | 800 | +5.6 % | 0.0 % | +0.2 % |
   | Square, 106, by 3° | 300 mm | 800 | +12.2 % | 0.0 % | 0.0 % |
   | Square, 108, by 4 and 3° | 398 mm | 800 | +9.1 % | −0.2 % | −0.1 % |

   Where the edge of the lid goes from inside the wall to beyond it (102, by 1 and 3°) 784 of 800 mm are joined: the lid ends
   there almost at the inner side of the wall. An edge that is joined on clearly less than it touches, by more than a tenth, has a note
   with both lengths (`a_wall_that_is_joined_in_part`), whatever the reason. Both numbers are within 5 % for elements of 8 to 40 mm
   (`how_long_an_edge_touches`).

   *Corners of two thicknesses* (`corner_joints::a_corner_of_two_thicknesses`). The same pots with walls and lids of other
   thicknesses, largest movement (mm) and the difference from one solid (Tet10, `table_unequal_solids`). "One part" has the middles joined;
   "two parts" is the range over elements of 12 and 12, 6 and 12, 12 and 6 mm.

   | Pot, wall/lid, lid out to | Solid | One part | Two parts before | Two parts |
   |---|---|---|---|---|
   | Round 20/10, 100 | 0.0750 | +28 % | +7 or +28 % | +3.8 to +4.8 % |
   | Round 20/10, 105 | 0.0750 | +28 % | +7 % | +2.9 to +3.8 % |
   | Round 16/10, 105 | 0.0849 | +21 % | +8 % | +3.5 to +4.3 % |
   | Round 10/6, 100 | 0.386 | +12 % | +4 or +12 % | +1.7 to +2.2 % |
   | Round 4/12, 100 | 0.1522 | +12 % | +2 or +12 % | +1.9 to +3.4 % |
   | Square 20/10, 100 | 0.0998 | +27 % | +7 or +27 % | +4.9 to +6.0 % |
   | Square 20/4, 100 | 1.198 | +40 % | +5 or +40 % | +4.6 to +5.6 % |
   | Square 10/4, 100 | 1.552 | +14 % | +3 or +14 % | +1.4 to +1.7 % |
   | Square 10/4, 105 | 1.552 | +14 % | +2 % | −0.6 to +1.4 % |

   Before, the thin sheet was held over the thickness of the thick one only if the edge of the thick one was taken, which hung on the
   order of the parts and the size of the elements. Now it always is, by the thickness that the block really keeps stiff. It grows
   evenly from nothing for the same thickness to all of it for 1.2 times (`a_corner_from_equal_to_unequal`), as two
   parts of the same thickness stay the same as one part (+13.5 %, with a note). Where the lid goes on beyond the outside of the wall it is a T:
   lid 112 with 20/10 +8 %, a step of 5 %.

   *Elements of the wall larger than those of its plate* (`corner_joints::a_wall_with_larger_elements_than_its_plate`). The wall on a held plate above,
   the plate as a sheet (one part 0.502) and as a solid (one solid: 0.411 with Tet10 of
   7 mm, 0.422 with 5, 0.433 with 3.5; still rising, the errors at half the size give 0.455 at the end; 0.452 is taken), free end in mm:

   | Wall, plate (mm) | Sheet before | Now | Solid before | Now |
   |---|---|---|---|---|
   | 20, 20 | 0.477 | 0.477 | 0.464 | 0.464 |
   | 20, 8 | 0.520 | 0.518 | 0.522 | 0.463 |
   | 40, 8 | 0.579 | 0.525 | 0.655 | 0.461 |
   | 8, 8 | 0.502 | 0.502 | 0.474 | 0.474 |
   | 8, 20 | 0.490 | 0.490 | 0.425 | 0.425 |
   | 40, 40 | 0.451 | 0.451 | 0.480 | 0.480 |

   The hat for the node halfway in the last elements is for sheets only: on the solid it made 40, 40 far too stiff (0.256).
   A wall that is drawn from the middle of a solid plate was joined to its top and its bottom. Now it is joined to the side that it comes out
   of; before, a note said that only half of its length could be connected.

   *What sheets and beams cannot show.* Where two plates meet the material gives way a little, and
   where they overlap it is stiffer; neither is in a model of middles. That is the 3 % of the T, whose
   web is only 13 times as high as it is thick; it falls with longer plates. The corners of the frame
   of thin tubes give way far more than beams that meet in a point: 15 % with no sheet at all.

   *The end of a beam on a sheet.* The top of a post, 100 mm high, on a plate of 120 × 120 mm that is fixed
   all round, against solids (Tet10 of 2 mm; 3 mm gives up to 1.2 % less). Load along x, along y and
   down; elements of 20 mm, automatic (8 mm) and 3 mm. The mesh is finer at the foot by itself.

   | Post (mm) | 20 mm | automatic | 3 mm |
   |---|---|---|---|
   | Tube 20 × 1.5 on 2 | −1.2, −1.8, −2.5 | −1.1, −0.7, −2.0 | −1.3, −1.6, −2.4 % |
   | Bar 10 on 2 | +3.7, +3.8, +1.8 | +3.7, +3.8, +1.8 | +3.7, +3.7, +1.8 % |
   | Bar 20 on 2 | +5.5, +5.5, +3.5 | +5.9, +5.8, +3.7 | +5.5, +5.8, +3.6 % |
   | Tube 40 × 2 on 2, 130 mm high | +0.2, −0.6, −0.8 | −0.2, −0.6, −0.9 | −2.7, −2.9, −3.1 % |
   | Tube 20 × 1.5 on 4 | +0.3, +0.1, −2.9 | +0.1, +0.1, −3.0 | 0.0, 0.0, −3.1 % |
   | I section 30 × 20 × 3 on 3 | −2.6, +0.3, −2.7 | −2.7, +1.1, −2.5 | −2.8, +0.3, −2.8 % |
   | Channel 30 × 20 × 3 on 3 | +8.3, −1.6, −3.7 | +8.2, −1.6, −3.9 | +8.0, −0.2, −3.1 % |
   | Tube 20 × 1.5 on 3, 15 mm from a free side | −3.3, −1.8, −4.2 | −3.4, −2.0, −4.4 | −3.1, −1.9, −4.2 % |
   | The same leaning 30° | −2.1, −1.4, 0.0 | −1.4, −0.9, +0.9 | −1.5, −1.5, +0.8 % |

   The channel is twisted by the load along x, and beams do not know that their ends cannot warp; its
   other two loads are as good as the rest. To repeat it:
   `cargo test -p simplesim-bench --test thin -- --ignored --nocapture foot::table`.

   The form before held only the mean movement and turn of the sheet below the section: +5 to +54 %
   on the same posts. Without the finer mesh (one element across the section) the present form gives
   −9 to +27 %; a note says when the elements are larger than a third of the section.

   *Where a post is less exact.* A thick bar on a thin plate, with the plate held close to it, moves too much:
   bar Ø 60 on 3 mm +12, +10 % (sideways, down; automatic mesh), +10, +8 % with 4 mm and +8, +7 % with 2 mm
   elements, against a solid with elements of half the thickness in the plate, settled to 2 %
   (`foot::table_thick_bars`). From the review: bar Ø 30 on 1 mm +6, +4 %; bar Ø 20 on 0.8 mm +9, +6 %; a foot
   that is partly beside a free edge, down to −11 % (a note tells the share on the sheet); **draft
   elements**, tube Ø 40 on 2 mm −7 to −14 %, tube Ø 20 −5 to −8 %, with a note.

   *Forces along a beam that lies along a joint* (`joints::the_forces_along_a_stiffener`). The joint acts on the nodes of
   the beam, so between two nodes the pull and shear stay and the bending moment is a straight line, and at each node they go
   in a step. The results have the values on both sides. The steps add up to the force of the joint (1e-6), and at a free
   end the forces are zero. The error at a node is half a step, so a graph has teeth, and the theory runs through their middle.
   **Such a beam has 96 elements**, all others 12 as before. The plate with the flat bar above (600 long, 100 N at its
   end) against the theory of composite sections, in % of the highest value, away from the ends (sheet with elements of
   20 mm, six nodes; three nodes):

   | Elements of the bar | At a node: pull, moment | Pull at the fixture (theory 2 317 N) | Movement (mm) |
   |---|---|---|---|
   | 12 (before) | 4.3, 9.6; 4.3, 9.7 | 2 241; 2 231 | 0.8093; 0.8087 |
   | 24 | 2.1, 4.6; 2.2, 4.9 | 2 270; 2 290 | 0.8053; 0.8052 |
   | 48 | 1.1, 2.3; 1.5, 3.6 | 2 288; 2 315 | 0.8045; 0.8053 |
   | **96** | **0.6, 1.3; 0.8, 2.1** | **2 302; 2 318** | **0.8038; 0.8038** |
   | 192 | 0.3, 0.6; 0.5, 1.0 | 2 303; 2 319 | 0.8043; 0.8043 |

   (The rows but that of 96 were measured before the hats were laid out as below.)

   At the fixture itself the bending moment is up to 2 % above the theory with 96 elements (2.6 % with three nodes and
   40 mm). On six of the twelve meshes of the test every node is within 1.5 % for the moment; the worst is 3.1 %, with
   three nodes.

   *Beam elements that are shorter than those of the sheet.* The joint had one hat for every node of the beam. Where these are
   nearer to each other than the nodes of the sheet (half an element with six nodes, a whole one with three), that
   asks the sheet for a shape that it does not have, and the joint pulled and pushed from node to node. A bar drawn as four beams had
   that before too:

   | The bar as 4 beams of 12 elements, plate with | Pull at the fixture | Highest moment (theory 18 868) | Highest stress of the bar |
   |---|---|---|---|
   | three nodes, 40 mm: before | 115 N | 57 245 | 215 MPa |
   | now | 2 320 N | 19 592 | 34.5 MPa |
   | six nodes, 40 mm: before | 2 343 N | 19 253 | 34.1 MPa |
   | now | 2 312 N | 19 240 | 34.1 MPa |

   Now a hat is at least 1.5 distances between the nodes of the sheet long, counted with the elements at each place, over several elements of the beam
   if need be. Where the elements of the beam are longer than that nothing changed. With 2 distances the
   moment is up to 3.5 % off instead of 2.8. Bars of 100 mm on elements of 40 mm, beyond the edge of the sheet, on a
   curved sheet and over elements of 2 to 40 mm (`joints::a_bar_along_other_sheets`): drawn as one beam or as four they move
   the same within 0.2 % and have the same pull within 1 %, the same moment within 3 %.

   *However it is drawn* (`thin/bars.rs`, `crates/simplesim-solver/src/thin/hats.rs`). The hats used to be put together from
   the first end of each beam, in the order of the list, and a line was cut where the next beam was drawn the other way. The
   turn about the beam was also summed with opposite signs there. Now their places follow from the
   geometry alone: equal lengths along the whole line of beams that is on the sheet, seen the same from both
   ends, and at corners and crossings one hat. The same bars with all, some or every second beam drawn from its other
   end and another order of the list, largest difference in movement, force and moment, in shares of the largest:

   | Bars (six and three nodes, 13 to 40 mm) | Before | Now |
   |---|---|---|
   | 600 mm on the sheet, twisted, as 1, 2, 4 beams | 5e-5, 1e-2, 2e-2 | below 1e-8 |
   | beyond one or both ends of the sheet | 2e-2, 1e-1, 4e-1 | below 1e-8 |
   | an arc of 16 beams, a ring of 48 | 3e-1, 4e-1, 8e-1 | below 1e-8 |
   | a corner and a crossing | 1e-2, 5e-2, 1e-1 | below 1e-8 |

   Drawn as one, two or four beams they move the same within 0.01 %, and the highest pull is the same within 1.2 %.
   The highest moment is the same within 1.4 %, and within 4.3 % where the bar begins before the sheet does: it is
   then a peak between two nodes. If the list has the beams so that one does not go on from any before it, the search
   for joints makes two joints of one line; with those the moment differs by up to 1.2 %.

   *Cost:* a plate of 600 × 2000 mm with 50 bars along it, automatic mesh, highest use of memory of the whole run, one
   thread: 12 elements a bar 0.8 s and 104 MB (1 547 nodes), 48 1.6 s and 172 MB, 96 2.4 s and 297 MB (5 747 nodes). All
   beams of a study together get at most about 24 000 elements, so above 250 such beams each has fewer.

   *Memory.* No condition of a joint joins more than about 150 nodes, with elements on one side 15 to 20
   times as fine as on the other (edges, faces, a beam, a solid) and with bar Ø 80 on elements of 2.5 mm:
   where one side is much finer, the hats are divided. A joint with a condition of more than 1000 nodes
   is refused. The mean movement and turn below a section are held besides its hats only where the hats
   resist a turn less than half as well as the section; leaving them out changes posts by up to 0.7 % with
   coarse elements, and by less than 0.1 % with fine ones.

   *Joints of two faces.* Their conditions lie over each other in two directions, so as matrices they make
   every node a neighbour of about a hundred others. All but a few have an unknown of their own instead
   (`solve::Opening`), which gives the same equations when it is taken out again. Two plates of 2 mm, the
   upper one on 60 × 60 % of the lower one of 300 × 200 mm, highest use of memory and time of the whole run:

   | Elements | Nodes | without a joint | before | now |
   |---|---|---|---|---|
   | 4 mm | 24 138 | 0.43 GB, 7 s | 2.9 GB, 41 s | 0.9 GB, 14 s |
   | 2.5 mm | 61 298 | | not enough memory | 2.4 GB, 50 s |

   The largest movement (0.06219946226424 mm) and the highest stress (7.700594451336 MPa) of the first are the
   same to all 13 digits printed. A model that is too big for the memory is refused with a message before
   the matrix is made and before it is factorised. *Known limit:* on Linux with a limit on the memory of a program
   (`ulimit -v`) a run can still end with "memory allocation failed" instead of that message, and a small model can be
   refused where the processor reports a very large cache, as the matrix library asks for memory by that size.

   *A web that is thicker than its base.* Held along a line only, the base can bend below the web: the
   movement is up to +16 % (6 on 3 mm), +23 % (6 on 2) and +11 % (4 on 2) with fine elements. The joint
   therefore holds the base at both sides of the web too, if the web is more than 1.2 times as thick and
   the elements of the base are up to 1.5 times its thickness: then −3.3 to +3.0 % is left. Larger
   elements would be held as a whole and make the base up to 21 % too stiff, so they get the line, with up
   to +11 % (elements of 20 mm) and +8 % (8 mm, 4 on 2) and a note.

   *Where the hats are divided.* An edge whose elements are more than 2 times as long as those of the sheet or solid
   below gets more hats, 2 elements apart (before: 8 times and 4 elements, with a step of 1.6 % there). A strip of 120 × 40 × 2 mm on a web of
   the same thickness (`corner_joints::table_divided_hats`) bends by 6.44 µm with 3 mm in both and 6.43 with 6 mm. With a web of 24 mm it
   is 6.39 with 12.5 and 11.5 mm in the strip, on both sides of the limit, 6.43 with 6.5, 6.41 with 2.8 and 6.42 with 1.2 mm.
   For joints of two faces, and for the pads below corners, the rules did not change.

   *How stiff the joints are:* 1000 times an element of the softer side. 100 and 10 000 times change the
   T by 0.2 and 0.02 %.

18. **Error estimate and adaptive meshing of shells** (0.9.6, issue #369;
   `crates/simplesim-bench/tests/thin/estimate.rs` and `adaptive.rs`), every pull request. The estimate of
   section 10, taken over the thickness. The true error is against the exact answer of the shell
   model itself, derived in the text of each test, on Gmsh's meshes. **For the cases of the two tables below
   estimated over true error is 0.8 to 1.25**, the band of section 10. It does not hold everywhere; see "Outside
   the band".

   | Case | Nodes per element | Size (mm): true error, estimate, ratio |
   |---|---|---|
   | Flat ring r 10–50, spinning (pull in the plane) | 6 | 12: 1.43, 1.51 %, 1.05 · 6: 0.89, 0.95 %, 1.07 · 3: 0.46, 0.47 %, 1.01 |
   | | 3 | 6: 12.6, 12.1 %, 0.97 · 3: 7.71, 7.53 %, 0.98 · 1.5: 3.95, 3.91 %, 0.99 |
   | The same under pressure (bending), 5 thick | 6 | 12: 1.05, 1.16 %, 1.10 · 6: 0.61, 0.76 %, 1.24 · 3: 0.31, 0.35 %, 1.13 |
   | | 3 | 6: 10.3, 10.1 %, 0.98 · 3: 6.42, 6.28 %, 0.98 · 1.5: 3.30, 3.27 %, 0.99 |
   | The same, 1 thick | 6 | 12: 1.18, 1.29 %, 1.10 · 6: 0.70, 0.84 %, 1.20 · 3: 0.34, 0.38 %, 1.12 |
   | | 3 | 6: 10.7, 10.4 %, 0.97 · 3: 6.66, 6.48 %, 0.97 · 1.5: 3.40, 3.37 %, 0.99 |
   | Both loads together, 3 thick | 6 | 12: 1.09, 1.20 %, 1.10 · 6: 0.63, 0.78 %, 1.23 · 3: 0.32, 0.36 %, 1.13 |
   | | 3 | 6: 10.5, 10.3 %, 0.97 · 3: 6.55, 6.40 %, 0.98 · 1.5: 3.36, 3.33 %, 0.99 |
   | Quarter of a circle R 50, loaded at its end (pull, shear and bending), 1 thick | 6 | 20: 0.93, 0.90 %, 0.97 · 12: 0.60, 0.60 %, 1.00 · 6: 0.29, 0.29 %, 1.00 |
   | | 3 | 6: 7.49, 7.67 %, 1.02 · 3: 3.98, 4.17 %, 1.05 · 1.5: 2.00, 2.12 %, 1.06 |
   | The same, 5 thick | 6 | 20: 0.70, 0.70 %, 1.00 · 12: 0.37, 0.37 %, 1.00 · 6: 0.21, 0.21 %, 1.00 |
   | | 3 | 6: 7.12, 7.41 %, 1.04 · 3: 3.84, 4.06 %, 1.06 · 1.5: 1.95, 2.08 %, 1.07 |
   | Tube R 50, 0.5 thick, pressure inside and a fixed edge | 6 | 6: 3.44, 3.58 %, 1.04 · 4: 1.73, 1.79 %, 1.03 · 2.5: 0.77, 0.73 %, 0.95 |
   | | 3 | 2.5: 7.33, 6.91 %, 0.94 · 1.5: 4.62, 4.48 %, 0.97 · 1: 2.91, 2.85 %, 0.98 |

   *The layer at edges.* Where a sheet can turn freely at its edge, also along the edge, and at folds, the twisting moment goes
   to zero in a layer about a third of the thickness wide. Elements larger than the thickness cannot
   follow it, and patch recovery alone sees nothing. The estimate adds the energy of that layer, from
   the twisting moment that the elements have at the edge (`thin/rims.rs`, derived there). The true error is
   from the energies here (loads only: that of the exact solution less that of the mesh), against a mesh with
   0.3 to 1 mm at the edges. "Before" is without the layer. Plate 100 × 100 with pressure, held up at all
   edges; fold: 50 × 40 with a leg of 40, 1 thick.

   | Case | Nodes per element | Size (mm): true error, before, estimate, ratio |
   |---|---|---|
   | Plate held up, 1 thick | 6 | 25: 10.4, 4.6, 9.9 %, 0.96 · 12: 8.3, 4.0, 8.9 %, 1.08 · automatic: 6.7, 4.6, 7.7 %, 1.14 · 3: 4.9, 4.2, 5.7 %, 1.18 |
   | | 3 | 12: 19.5, 14.0, 15.9 %, 0.82 · 6: 11.9, 8.8, 11.4 %, 0.96 · automatic: 11.5, 8.5, 11.2 %, 0.97 · 3: 8.3, 6.2, 9.1 %, 1.09 |
   | The same, 5 thick | 6 | 25: 14.8, 11.0, 16.4 %, 1.11 · 12: 8.5, 8.3, 10.0 %, 1.19 · automatic: 3.8, 4.0, 4.5 %, 1.18 · 3: 1.4, 1.4, 1.6 %, 1.12 |
   | | 3 | 12: 23.6, 16.0, 20.4 %, 0.86 · 6: 15.0, 11.6, 15.1 %, 1.00 · automatic: 14.5, 11.4, 14.8 %, 1.02 · 3: 8.9, 8.0, 10.0 %, 1.12 |
   | Fold | 6 | 12: 4.8, –, 4.2 %, 0.88 · automatic: 2.0, 1.8, 2.3 %, 1.14 |
   | | 3 | 12: 8.8, –, 9.9 %, 1.12 · automatic: 4.1, 4.1, 4.8 %, 1.16 |

   Two numbers in it are measured and not derived: how much of the layer patch recovery sees too.

   *Outside the band* (measured in the review of #369 and after it; the first number is what the estimate says over
   what is true):

   | Case | Nodes per element | Ratio |
   |---|---|---|
   | Curved sheets with elements clearly larger than √(R t) at held or pushed edges (tube R 50, 0.1 thick, even meshes of 5 to 20 mm) | 6 | 0.47 at 20, 0.73 at 10, 1.31 at 5 |
   | | 3 | 0.40 to 0.58; 1 thick: 0.67 to 0.86 |
   | Very tight bends (R 5, 4 thick) | 6 | 0.60, at an error of 0.12 % |
   | | 3 | 1.4 to 2.6 |
   | Ratio of radius to thickness 2500 | 6; 3 | 0.80; 0.78 |
   | Hole in a pulled plate | 3 | 0.75 to 0.82 |
   | Plate 100 × 100, 2 thick, pressure, edges held up; clamped (meshes that become finer towards the edges) | 3 | 0.64 (says 4.58 %, true 7.19 %); 0.68 to 0.72 |
   | Rectangle 100 × 40, 2 thick, the same, held up | 3 | 0.55 (says 4.41 %, true 7.98 %) to 0.77 |
   | Triangle, side 100, 0.5 to 10 thick, the same, held up; clamped | 3 | 0.60 to 0.86; 0.74 to 0.77 |
   | Round plate R 50, 1 and 5 thick, the same, held up: the straight sides of the elements cut off a part of the plate, which no estimate from stresses sees | 3 | 0.32 to 0.34 (says 3.50 %, true 10.27 %) |
   | Tubes R 60, 0.15 thick, pushed sideways; R 30, 0.5 thick, pressure | 3 | 0.43 to 0.78, automatic 0.94; 0.65 to 0.90 |
   | Tube R 60, 0.15 thick, first size 20 mm | 6 | 0.57 (says 30.6 %, true 54.1 %) |
   | Fold of 135°, 0.5 thick, ν 0.45, pressure: even meshes of 12 and 6 mm; adaptive from 25 mm | 6 | 0.78 and 0.84; 0.76 (says 6.38 %, true 8.42 %) |
   | Clamped plate, 5 thick; a load on a spot of 2 × 2 mm; near joints | 6 | 1.4 to 1.9; up to 6; up to 2 |

   *Draft elements (three nodes).* The estimate is too low also where nothing at the edge can turn (clamped
   plates) and without any bending (the pulled hole), so the factors of the layer at edges are not the cause. Patch
   recovery itself sees too little of the error of these elements in uneven meshes: the even meshes of the tables above are
   in the band. No factor would be right for all, so the number stays, and the text beside it says that the
   real error can be 2 times as large or more. **Adaptive meshing refuses draft elements for shells.**

   *Highest stress at a fold with draft elements* (`corner_joints::table_draft_box`). A closed box of 200 × 150 × 100, 4 thick,
   with 1 MPa inside. The highest stress is at the folds, 424 MPa:

   | Elements | 24 mm | 12 mm | 6 mm | 4 mm | 3 mm |
   |---|---|---|---|---|---|
   | High quality | 419 | 423 | 425 | 425 | 424 |
   | Draft | 283 (−33 %) | 333 (−22 %) | 377 (−11 %) | 395 (−7 %) | 400 (−6 %) |
   | Estimated error, draft | 25 % | 14 % | 8 % | 6 % | 5 % |

   The bending moment falls steeply towards a fold, and a draft element has only one value of it. The movement is within 5 %. The user is told:
   the estimate says beside its number that the real error can be 2 times as large or more, which covers all of these, and
   Simple mode says "Draft mesh – approximate".

   *The fold of 135°.* No single cause was found: the layer at edges, the ν of 0.45 and the coarse mesh all play a part.
   The estimate there is up to 1.32 times too low.

   Too low matters most in the first line. The automatic mesh is fine enough at such edges (section 19).
   For a size typed by the user there is the note of section 19, and adaptive meshing looks again (below).

   Also: strips with a fold or a step in the thickness, whose exact stress jumps there, have an estimate below
   1e-9 % (limit 1e-3 %); a sheet given by its middle, top or bottom has the same estimate (1e-8); solids
   and shells in one study have the energies that they have alone (1e-6).

   *Adaptive meshing*, from a first mesh that is too coarse, up to 5 passes. The true error falls in
   every pass and ends below the target. Time: test build, one cloud machine, all passes up to this one. The rows
   with three nodes (*) were measured before draft elements were refused here. The tests run these models once each
   now, without adaptive meshing, at the first size and at half of it, with the same band for the ratio.

   | Case | Nodes per element, target | Pass: nodes, true error, estimate, ratio, time |
   |---|---|---|
   | Flat ring r 3–60, first size 12 mm, spinning | 6, 0.3 % | 1: 1 304, 0.86, 0.90 %, 1.04, 0.5 s · 2: 3 062, 0.22, 0.23 %, 1.01, 1.3 s |
   |  | 3 (*), 5 % | 1: 338, 17.16, 15.99 %, 0.93, 0.2 s · 2: 3 635, 4.81, 4.73 %, 0.99, 2.6 s |
   | The same under pressure | 6, 0.3 % | 1: 1 304, 0.68, 0.71 %, 1.04, 0.4 s · 2: 2 688, 0.21, 0.22 %, 1.02, 1.5 s |
   |  | 3 (*), 5 % | 1: 338, 13.29, 12.86 %, 0.97, 0.1 s · 2: 1 720, 4.06, 4.04 %, 0.99, 1.0 s |
   | The same with both | 6, 0.3 % | 1: 1 304, 0.66, 0.69 %, 1.04, 0.4 s · 2: 2 665, 0.21, 0.22 %, 1.02, 1.4 s |
   |  | 3 (*), 5 % | 1: 338, 13.25, 12.82 %, 0.97, 0.1 s · 2: 1 713, 4.06, 4.04 %, 0.99, 0.8 s |
   | Tube with a fixed edge, first size 15 mm | 6, 1 % | 1: 400, 12.09, 10.51 %, 0.87, 0.1 s · 2: 4 095, 2.08, 2.15 %, 1.03, 1.0 s · 3: 3 744, 0.86, 0.80 %, 0.93, 3.5 s |
   |  | 3 (*), 5 % | 1: 111, 30.87, 26.17 %, 0.84, 0.0 s · 2: 1 061, 12.59, 11.40 %, 0.90, 0.7 s · 3: 2 497, 4.56, 4.51 %, 0.99, 2.0 s |

   The even mesh of 2.5 mm above gives the tube 0.77 % with 9 796 nodes; three passes give 0.86 %
   with 3 744.

   *"Target reached" is true.* Until the review of #369 the first two rows stopped after one pass, with 4.6 % told.

   | Case | Target | Pass: nodes, told; at the end true (from the energies) |
   |---|---|---|
   | Plate held up, 1 thick, automatic first mesh | 5 % | 1 617, 7.7 % · 3 300, 3.2 %; 2.6 % |
   | The same, first size 25 mm | 5 % | 105, 9.9 % · 917, 6.8 % · 2 981, 3.4 %; 2.8 % |
   | The same, automatic | 3 % | 1 617, 7.7 % · 11 678, 1.2 %; 1.0 % |
   | Tube R 50, 0.1 thick, pushed sideways, first size 20 mm | 30 % | 652, 26 % · 732, 50 % · 894, 47 % · 1 143, 26 %; 21 % |
   | | 10 % | 652, 26 % · 826, 58 % · 2 075, 21 % · 3 389, 6.0 %; 1.9 % |

   In the layer at an edge the error does not fall until the elements are about as small as the sheet is thick,
   so their size is chosen by the measured fall there and not by the size rule. In the last case the first estimate is half of the
   truth. **Where a curved sheet has elements larger than √(R t) at a held or pushed edge, there is always a second
   pass, and its energy shows what the first estimate missed**: for loads ‖e₁‖² = U₂ − U₁ + ‖e₂‖². If that is more than 1.25
   times the first estimate, the second one is raised as much. With one pass, or without room for a finer mesh in the
   node limit, there is no such look. Then the run never says that the target is reached, but that it stopped at the
   limit and that the estimate is not certain. A run that stops one step above the target chooses its sizes again
   (it used to say that no area was left that a finer mesh would improve).

   *Cost of the estimate:* 3.4 s of a run of about 40 s with 41 599 elements of six nodes (83 779 nodes).

   | Study | What is checked |
   |---|---|
   | L-shaped sheet, loaded in its plane and across it | the inside corner is found from the passes (rate above 0.1), left out and told; with a rounding of 5 mm it is not |
   | Folded bracket | target of 1 % in 4 passes; the fold is not reported, as its stress settles; two runs are the same to the last bit |
   | Plate with a pressure on, or a fixture under, a piece inside it | the edge of the load is not reported; the four corners of the held piece are |
   | Plate joined to a block, with a beam beside them | one target for both; the area of the joint left out and named; the beams told |
   | Node limit; Cancel during and after the first, second and third mesh | no mesh above the limit is solved; the run stops there |

   *Solids only:* the numbers of 0.9.3 are the same to the last bit (`SIMPLESIM_BASELINE_BITS=1`), and so are eight
   adaptive runs before and after this change (plane strain, axisymmetric, tube and ball, draft and high
   quality: nodes, movements, stresses, estimates).
19. **How thin a sheet and how long a beam must be** (0.9.6, issue #367;
   `crates/simplesim-bench/tests/thin/limits.rs`). Shells and beams with fine meshes against solids (Tet10),
   movement of the loaded end and highest stress in the middle, away from supports, loads and corners:
   how much more or less they show than the solid, in %. The solids are settled: the next coarser mesh
   differs by up to 1.6 % in movement and up to 2 % in stress (sheets of ratio 2 and 3: 5 %; I section and
   channel below 10: 7 %). All sheets are 10 mm thick, all beams 20 mm high. A few cases run on every pull
   request; the whole table, about 20 minutes, with

   `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 limits::table`

   *Sheets: movement; stress*, by the ratio of length (or what is named) to thickness

   | Case | 2 | 3 | 5 | 7 | 10 | 15 | 20 | 30 |
   |---|---|---|---|---|---|---|---|---|
   | Square plate as a cantilever, bent | +1.9; −1.2 | +1.4; −0.7 | +0.8; −0.6 | +0.7; −1.0 | +0.5; −0.5 | +0.5; −0.3 | +0.4; −0.6 | +0.2; 0.0 |
   | The same pushed in its plane | +1.4; −11.9 | +0.9; −13.7 | +0.5; −1.2 | +0.6; −1.2 | +0.4; −0.8 | +0.2; −0.2 | +0.1; −0.1 | +0.1; −0.1 |
   | Square plate held all round, pressure | +7.6; −14.8 | +4.2; −7.2 | +2.8; −1.3 | +2.4; +0.8 | +1.7; +1.0 | +1.5; +0.8 | +0.9; +0.6 | +0.6; +0.4 |
   | L of two sheets, each leg | +18.6; −5.0 | +10.8; −2.3 | +5.8; −0.3 | +4.2; −0.4 | +2.8; −0.3 | +1.9; −0.2 | +1.4; −0.2 | +0.9; −0.1 |
   | T of three sheets with one line in common, each leg | +62.6; −3.1 | +35.0; +0.1 | +17.3; −0.4 | +11.7; −0.5 | +7.5; −0.5 | +5.1; −0.6 | +3.7; −0.5 | +2.4; −0.2 |
   | Tube, pressure inside, middle diameter (Lamé's formula) | | −4.5; −7.7 | −4.2; −3.7 | −3.4; −2.3 | −2.6; −1.4 | −1.8; −0.8 | −1.4; −0.5 | −1.0; −0.3 |
   | The same, pressure outside | | +12.5; +5.9 | +7.2; +1.4 | +4.9; +0.5 | +3.3; 0.0 | +2.2; −0.1 | +1.6; −0.2 | +1.0; −0.1 |
   | The same, pressure inside, drawn as the middle of the wall | | −4.5; −7.7 | −4.2; −3.7 | −3.4; −2.3 | −2.6; −1.4 | −1.8; −0.8 | −1.4; −0.5 | −1.0; −0.3 |
   | Short tube Ø 200, its length, pushed sideways | +2.6; −1.8 | +1.3; 0.0 | +0.4; −0.3 | | +0.3; +0.6 | | +0.3; +0.1 | |
   | Quarter ring, middle radius, bent (1: −0.7; −0.8) | 0.0; −1.5 | +0.1; −0.9 | +0.1; −0.4 | | +0.1; −0.4 | | +0.1; −0.1 | |
   | Strip 300 mm long, its **width**, bent (1: +0.1; −0.1) | +0.1; −0.1 | +0.1; −0.1 | +0.1; +0.1 | | +0.2; 0.0 | | | |
   | Strip 200 mm long, its **width**, twisted: turn (1: +1.1) | +0.4 | +0.1 | 0.0 | | −0.5 | | | |

   *The stress of a pressure through the thickness.* On the side where a pressure p acts, the stress along the
   normal is −p (balance of forces on the surface; S. P. Timoshenko, J. N. Goodier, *Theory of Elasticity*, to be
   checked). Shell theory leaves it out. The program adds it to the stresses of the sheet (`thin/push.rs`): −p at
   the pushed side, 0 or its own pressure at the other, linear in between. For the highest stress of tubes with
   pressure inside, against Lamé's formula (Timoshenko, Goodier, 3rd ed., §28, section to be checked):

   | Diameter/thickness | 3 | 5 | 7 | 10 | 15 | 20 | 30 |
   |---|---|---|---|---|---|---|---|
   | Without it | −39.5 % | −24.4 % | −17.3 % | −11.9 % | −7.7 % | −5.7 % | −3.7 % |
   | With it | −7.7 % | −3.7 % | −2.3 % | −1.4 % | −0.8 % | −0.5 % | −0.3 % |

   With pressure outside nothing changes, as the highest stress is at the inside.

   *The real side that is pushed.* The force of a pressure is the pressure times the area of the side that it
   pushes on, with the thickness of the sheet (owner decision 2026-12-24: "Pressure on a curved sheet should
   interact with the real surface"; `thin/sides.rs`, `tests/thin/real_side.rs`). So it does not matter which surface
   is drawn. Movement; highest stress against Lamé's formulas for thick tubes and balls, in % (Timoshenko, Goodier,
   3rd ed., §28 and §136, sections to be checked), by diameter over thickness. In brackets the stress by the rule
   before, for which the drawn area counted:

   | Shape, drawn at | Pressure | 5 | 10 | 20 | 40 |
   |---|---|---|---|---|---|
   | Tube, inside | inside | −4.3; −3.7 | −2.6; −1.3 | −1.4; −0.5 | −0.7; −0.2 |
   | Tube, middle | inside | −4.3; −3.7 (+14.6) | −2.6; −1.3 (+8.3) | −1.4; −0.5 (+4.4) | −0.7; −0.2 (+2.3) |
   | Tube, outside | inside | −4.3; −3.7 (+33.1) | −2.6; −1.3 (+18.0) | −1.4; −0.5 (+9.4) | −0.7; −0.2 (+4.8) |
   | Tube, inside | outside | +7.2; +1.4 (−32.4) | +3.3; 0.0 (−18.2) | +1.6; −0.2 (−9.7) | +0.8; −0.1 (−5.0) |
   | Tube, middle | outside | +7.2; +1.4 (−15.5) | +3.3; 0.0 (−9.1) | +1.6; −0.2 (−4.9) | +0.8; −0.1 (−2.6) |
   | Tube, outside | outside | +7.2; +1.4 | +3.3; 0.0 | +1.6; −0.2 | +0.8; −0.1 |
   | Ball, inside | inside | −12.7; −6.2 | −7.5; −2.0 | −4.0; −0.6 | −2.1; −0.2 |
   | Ball, middle | inside | −12.7; −6.2 (+20.2) | −7.5; −2.0 (+13.9) | −4.0; −0.6 (+8.3) | −2.1; −0.2 (+4.6) |
   | Ball, outside | inside | −12.7; −6.2 (+52.5) | −7.5; −2.0 (+31.5) | −4.0; −0.6 (+17.6) | −2.1; −0.2 (+9.4) |
   | Ball, inside | outside | +21.0; +5.6 (−53.1) | +9.6; +1.3 (−32.2) | +4.5; +0.3 (−17.9) | +2.2; +0.1 (−9.4) |
   | Ball, middle | outside | +21.0; +5.6 (−26.7) | +9.6; +1.3 (−16.2) | +4.5; +0.3 (−9.0) | +2.2; +0.1 (−4.7) |
   | Ball, outside | outside | +21.0; +5.6 | +9.6; +1.3 | +4.5; +0.3 | +2.2; +0.1 |

   (`real_side::table_of_the_pushed_side`, about 5 minutes; 20 and 40 run on every pull request.) Also on every pull
   request, for every drawn surface and pressure from both sides:

   | Case | Reference | Off by | Limit |
   |---|---|---|---|
   | Reaction of half a tube (thickness a tenth of the radius) | p × width × length of the real side | below 0.001 % | 0.05 % |
   | Quarter of a tube, cone, quarter of a bent pipe: force and moment | the edges of the real side (theorem of Stokes) | below 0.001 % | 0.1 % |
   | Closed drum and box, no fixtures, even pressure: force and moment left over | zero | 3e-16 | 1e-9 |
   | Closed tank with one round and one flat end, the same | zero | 5e-7 (the mesh, also where the drawn side is pushed) | 1e-6 |
   | The three in water, by an equation of the height | weight of the water that the outside displaces (Archimedes) | 0.001 % | 0.1 % |
   | Only the floor of a box; a plate with a wall on it | area up to the real walls | round-off | 1e-6 % |
   | Bracket 5 mm thick with a rounding of 6 mm outside, drawn there, pressure inside | the ends of its legs | below 0.1 % | 0.1 % |
   | Half a ring, radius 10 times the thickness, held at one end, pressure inside, against the solid: movement; stress | Tet10 | +0.1; −0.4 to +0.4 % (before: up to +10.6; +10.2 %) | 2 % |

   At folds the sides end where they meet. So the pressure on the walls of a box counts up to the real inside
   or outside corners too. A flat sheet, and one whose drawn surface is the pushed side, have the same results as
   before to the last bit. A note tells by how much the area differs when that is more than 1 %; Simple mode does
   not have it.

   *A force per area with a direction* d is that on the drawn surface times f = 1 + (real area/drawn area − 1) |n·d|,
   with the normal n: square to the sheet the rule for a pressure, along the sheet the drawn surface. The share |n·d|
   acts at the real side, the rest at the drawn surface. (Chosen here; not from a book.) Tested: a quarter of a
   tube with d along X, drawn at each surface, against the integral (force and moment within 0.1 %, below 1e-10 across
   it); any direction on a cone and a box (below 1e-12 across it); square to the floor of a box the same as a pressure
   (1e-8 in movement); no jump where d turns through the direction along a wall.

   *Steps and draft elements.* A tube of two thicknesses, drawn at the middle: the pressure pushes on the ring of the
   step, π (r₁² − r₂²) (0.0002 % off, limit 0.2 %), and with lids the whole is in balance. Elements with three nodes:
   a quarter of a tube, a drum and a box, exact to round-off.

   *Two parts with a joint.* A dome or a tube of radius 100 (middle) with a flat lid as another part, pressure
   inside, the lid with smaller elements than the wall (`real_side::two_parts_with_a_joint`). "Before": without the
   rule for joints, with meshes that match.

   | Thickness | Force left over or too much, before | now | Stress along the wall of the tube against p a²/(b² − a²), before | now |
   |---|---|---|---|---|
   | 10 | 10.8 % of p π a² | below 0.0001 % | +10.9 % | +0.1 % |
   | 5 | 5.2 % | below 0.0001 % | +5.2 % | +0.1 % |

   *Lids that go on beyond their wall.* 1 MPa on the inside of a flat lid of a tube (radius 100 at its middle) or a square
   box (half as wide as 100 mm), elements of 12 mm. The reference is the area of the lid that is open, from the drawing:
   inside the wall, and beside it if the lid goes on farther than the wall is thick
   (`thin/cover.rs`, `tests/thin/covered_area.rs`). "Before": in the first builds of 0.9.6.

   | Wall | Lid, half width | Open area × 1 MPa | One part, before | now | Two parts, before | now |
   |---|---|---|---|---|---|---|
   | Tube, 10 | 101 | 28 353 N | 25 764 (−9.1 %) | 28 353 | 28 353 | 28 353 |
   | Tube, 10 | 102 | 28 353 N | 26 402 (−6.9 %) | 28 353 | 28 353 | 28 353 |
   | Tube, 10 | 104 | 28 353 N | 27 696 (−2.3 %) | 28 353 | 28 353 | 28 353 |
   | Tube, 10 | 105 | 28 353 N | 28 353 | 28 353 | 28 353 | 28 353 |
   | Tube, 10 | 106 | 29 016 N | 29 016 | 29 016 | 35 299 (+21.7 %) | 29 016 |
   | Tube, 10 | 110 | 31 730 N | 31 730 | 31 730 | 38 013 (+19.8 %) | 31 730 |
   | Tube, 20 | 105 | 25 447 N | 22 070 (−13.3 %) | 25 447 | 25 447 | 25 447 |
   | Tube, 20 | 111 | 26 141 N | 26 141 | 26 141 | 38 708 (+48.1 %) | 26 141 |
   | Tube, 4 | 103 | 30 816 N | 30 816 | 30 816 | 33 329 (+8.2 %) | 30 816 |
   | Box, 10 | 106 | 36 944 N | 36 944 | 36 944 | 44 944 (+21.7 %) | 36 944 |

   All are within 0.001 % now (limit 0.05 %). The strip beyond the wall alone, all of it below the wall, has no load
   (before: 2589 N the other way). Also on every pull request, against the areas from the drawing: a face that the wall
   covers in part; the floor of a channel between walls that are thicker than half of it, a short leg in a corner of
   40°, webs on a plate at 90° and 45° and drawn up to its middle or its surface (round-off, limit 1e-6 %); a lid that
   is not in the middle of its wall (0.0002 %, limit 0.05 %); a cone with two wide lids and a pipe on a ball, all in
   balance but for the open strips (limits 0.02 % and 0.01 % of the cross-section); a pressure that grows with x (force and
   moment, limits 0.1 and 0.2 %); forces per area at 0, 45 and 90° to the lid (limit 0.02 %).

   What is left: only a sheet with a joint covers something. Where the program finds a joint along a part of the wall only (a
   round lid of 104 mm that is 3 mm beside the middle of the wall: 62 % of the length), the pressure counts below the rest
   of the wall. At a fold the other sheet is taken as long enough: in a corner of 40° a leg shorter than the place where the inner sides meet covers
   as much as a longer one. The edge of a sheet on a **solid** covers nothing of a pressure on the solid. A note
   tells how much joined parts cover when it is more than 1 % of the pressure times the whole drawn area, one for each
   pressed part, in Simple mode too from 10 % on.

   *Theories for thin sheets* put the pressure on the middle surface. Tests against them
   (`sheets::a_tube_with_a_fixed_edge`, the tanks, the tube of the error estimate) give the load as a force of p times the
   drawn area square to the face, which is that, so their references hold as they are.

   The highest stress of the flat plate under pressure is the same with and without it for every ratio of the table
   above: it is at the side away from the pressure. At the pressed side in the middle of a plate of ratio 5 the
   sheet shows 14 % too little (19 % too much without it).

   Also tested on every pull request (`tests/thin/pressure.rs`): which side a pressure is on, by its sign, on part
   of a sheet, from both sides, by an equation; that a force spread over the face counts like the same pressure;
   and that a support on the same face takes it.

   *Beams: movement; stress*, by length to height, held at one end

   | Section | 2 | 3 | 5 | 7 | 10 | 15 | 20 |
   |---|---|---|---|---|---|---|---|
   | Round bar | +3.3; −0.6 | +2.3; −0.9 | +1.4; −0.6 | +1.0; −0.7 | +0.7; −0.9 | +0.5; −0.7 | +0.3; −0.7 |
   | Square bar | +3.4; −1.0 | +2.4; −0.4 | +1.5; −0.3 | +1.1; −0.2 | +0.8; −0.1 | +0.5; −0.1 | +0.4; −0.1 |
   | Round tube, wall 2 | −0.5; −0.6 | +0.8; −0.5 | +0.8; −0.5 | +0.7; −0.5 | +0.5; −0.5 | +0.3; −0.6 | +0.3; −0.6 |
   | Square tube, wall 2 | −10.2; +18.4 | −3.1; +16.2 | −0.1; −1.3 | +0.4; −1.0 | +0.4; −0.7 | +0.3; −0.8 | +0.3; −0.5 |
   | I section, walls 2 | +3.6; +18.5 | +2.1; +34.1 | +1.1; +13.6 | +0.7; −1.1 | +0.5; −1.0 | +0.3; −0.6 | +0.2; −0.5 |
   | Channel, walls 2, load through the centre of its area | +166; +222 | +74; +140 | +24; +81 | +11; +59 | +4.6; +48 | +1.7; +34 | +0.9; +18 |

   The channel is twisted, and the beam does not know that its end cannot warp: it shows too much movement
   and too much stress in the middle, and too little at the held end (the held-warping warning).

   *What it says about the limits 10 and 3.* At 10 a plain sheet or beam is within 2 %, and corners of
   sheets within 8 % in movement. At 3 it is 4 % in movement and 14 % in stress, corners 11 to 35 %; thin-walled beams show up
   to 34 % too much stress. A round tube
   that is drawn at its inside shows 1.4 % too little stress at 10 under a pressure from inside, 3.7 % at 5 and
   7.7 % at 3, and the same drawn elsewhere (see above). The width of a long strip does not matter.

   *Corners of frames.* Two equal members, 20 mm high and `L` long, at a right angle, one end held, the
   other loaded: how much less the beams move than the solid (%), in the plane; out of it. "Cut": both cut
   at 45°. "On top": one stands on the wall of the other. No stiffening plates.

   | Section, height/wall | Corner | L/height 3 | 10 | 20 |
   |---|---|---|---|---|
   | Square tube, 5 | cut | −0.2; +6.1 | −1.2; +1.8 | −0.7; +1.2 |
   | | on top | +0.3; +7.0 | −1.2; +1.2 | −0.8; +0.8 |
   | Square tube, 10 | cut | −12.8; −18.7 | −5.8; −7.1 | −3.2; −3.5 |
   | | on top | −10.8; −15.2 | −5.6; −11.1 | −3.2; −6.5 |
   | Square tube, 20 | cut | −23.0; −49.3 | −8.8; −25.6 | −4.8; −14.6 |
   | | on top | −20.2; −46.7 | −8.6; −36.6 | −4.8; −24.4 |
   | Round tube, 5 | cut | −0.3; +4.6 | −0.9; +0.8 | −0.6; +0.3 |
   | | on top | +2.2; +5.9 | −0.2; +0.9 | −0.2; +0.3 |
   | Round tube, 10 | cut | −23.5; −11.6 | −10.1; −4.6 | −5.5; −2.5 |
   | | on top | −12.5; −5.8 | −6.0; −4.4 | −3.3; −2.6 |
   | Round tube, 20 | cut | −50.3; −36.4 | −25.7; −15.8 | −15.0; −8.7 |
   | | on top | −27.4; −25.5 | −13.3; −15.5 | −7.4; −9.2 |
   | I section, 10 | cut | −16.7; +201 | −7.8; +39 | |
   | | on top | −16.9; +156 | −8.8; +39 | |
   | I section, 20 | cut | −25.0; +500 | −10.7; +100 | |
   | | on top | −24.6; +326 | −11.8; +96 | |
   | Square bar | on top | +10.7; +11.8 | +2.5; +3.2 | +1.2 |

   The solids are settled to 1 %, those with walls of 1 mm to 5 %. A corner gives way like some more length
   of the member: `k` times its height, the same for all lengths. From that the program works out the share
   of the movement that is missing (`thin/limits.rs`), with the softer of the two corners. For seven of
   these cases it says 6.2 to 62 % where the solids have 6.1 to 58 % (`soft_corners`).

   *Only what one member hands to another* bends the walls. Beams that go straight on past others are one
   member: a cantilever of tube 20 × 1 moves 3.778 mm with one, five or no side arms, and has no note.

   *Other angles.* Two equal tubes of 20 mm, both cut in the plane that halves the angle, 200 mm to the held
   end and 200 mm to the load. How much more the solid moves than the beams (%), in the plane; out of it.
   0° goes straight on. Elements of 3.5 or 3 mm; with 2.4 or 2.2 mm the three cases tried change by up to
   1.4 (90°, wall 1):

   | Tube | 0° | 20° | 45° | 70° | 90° | 110° | 135° |
   |---|---|---|---|---|---|---|---|
   | Round, wall 2 | −0.3; −0.3 | +0.5; +0.4 | +3.5; +2.5 | +7.6; +4.3 | +11.1; +4.8 | +12.7; +3.6 | +4.5; −4.1 |
   | Round, wall 1 | −0.2; −0.2 | +2.6; +2.4 | +12.1; +9.7 | +24.3; +15.9 | +34.4; +18.8 | +41.7; +19.0 | +35.2; +10.7 |
   | Square, wall 2 | | | +2.7; +4.2 | +4.7; +7.0 | +6.1; +7.5 | +6.1; +5.3 | −1.8; −4.7 |
   | Square, wall 1 | | | +5.1; +16.1 | +7.5; +27.8 | +9.5; +32.8 | +10.5; +31.7 | +4.0; +17.5 |

   So k goes with the square of the sine of the angle, up to 110°. The program gives a number up to 115° for
   round and square tubes, and for I sections about a right angle only.

   *The moment beside the corner.* The walls get the moment at the face of the other member, and the beams already
   bend on the way through the corner. With both taken into account six of the seven cases above are within 0.5 %, and the seventh is 62 % for 58 %.
   It matters where the moment falls off fast. A table of square tube 40 × 3 with
   legs of 400 mm and rails of 600 mm that carry 400 N each, spread evenly: movement of a rail in its middle, a
   quarter of it as a solid (elements of 4 mm; 6 mm differs by 0.3) against the beams:

   | | Rails stand on the walls of the legs | All hollows open to each other |
   |---|---|---|
   | Only the loaded rails | +2.7 % | +7.3 % |
   | With short rails of 350 mm without a load | +1.8 % | +22 % |

   The program says about 9 %, with the short rails too: a member that hands over less than 5 % of the moment at a
   point does not count there.

   *Other joints* have no number. A T of tubes: the lower one 400 mm long and held at both ends, the other one,
   150 mm, on its middle and pushed at its end, along the lower one; across both. How much more the solid
   moves than the beams (%):

   | On | Lower tube | Along | Across |
   |---|---|---|---|
   | Round 20 × 2 | 20 × 2 | +24.5 | +10.2 |
   | Round 20 × 1 | 20 × 1 | +71 | +34 |
   | Round 40 × 2 | 40 × 2 | +104 | +49 |
   | Round 20 × 2 | 40 × 2 | +49 | +144 |
   | Round 20 × 2 | 60 × 2 | +58 | +223 |
   | Bar 12 | 40 × 2 | +15 | +65 |
   | Round 20 × 2 | 40 × 4 | −5 | +13 |
   | Round 20 × 2 | 40 × 8 or bar 40 | −22, −27 | −18, −23 |
   | Round 20 × 4 | 20 × 4 | +0.5 | +0.3 |
   | Square 20 × 2 | 20 × 2 | +17 | +14 |
   | Square 20 × 2 | 40 × 2 | +274 | +189 |
   | Square 20 × 2 | 40 × 4 | +30 | +25 |

   (Settled to 1 for the cases with two meshes, wall 1 to 4.) The results name the points of such joints and
   say that there is no number, if a rough estimate says that they add more than 5 %. The same goes for
   members that turn back by more than 115°. Not measured, and without any word: channels, angles and T
   sections.

   *Rows of beams.* Bars with steps, held at one end and pushed at the other, beams against solids:

   | Diameter × length (mm) | Movement |
   |---|---|
   | 20 × 200 | +0.7 % |
   | 20 × 40, 30 × 300, 20 × 40 | −2.3 % |
   | 20 and 25, six pieces of 50 | −1.5 % |
   | 20 × 40, 30 × 100, 20 × 40 | −2.4 % |
   | 20 × 200, 100 × 20, 20 × 200 | −1.0 % |
   | 60 × 100, 20 × 200 | −5.4 % |
   | 20 and 40, ten pieces of 20 | −17 % |

   The stress in the middle of the longest piece is that of a beam within 0.3 % (1.4 % in the last). What is
   missing is that the thicker piece is not stiff right behind a step. Curved bars of 10 mm as rows of
   straight beams: R 100 over 270° with 16 beams −1.5 %, R 60 over 180° with 8 beams −1.8 %, R 60 over 90°
   with 4 beams −2.1 %; with four times as many beams all within 1 %. So beams that go on in a line or a
   smooth curve (up to 30° from one to the next) count as one member with the length of all, whatever their
   cross-sections. A piece shorter than its own height between others does not (the last row).
   *A length between two supports counts by itself* (`limits_solids::table_spans`). A rectangle 20 mm high and 10
   wide, both ends fixed, 100 N in the middle; the solid (Tet10 of 2.5 mm) is the span alone, pushed on a strip of
   5 mm on its top and measured on its axis. How much more the beams move:

   | Span (mm) | 30 | 40 | 50 | 100 | 200 |
   |---|---|---|---|---|---|
   | Span/height | 1.5 | 2 | 2.5 | 5 | 10 |
   | Movement | +31.5 | +21.7 | +15.7 | +5.6 | +1.9 |
   | The program | stops | stops | stops | warns | nothing |

   With a free end of 400 mm behind the second support the program used to rate the span by the length of
   both and said nothing. Now it says the same as for the span alone. The rest of the member still has the length
   of all, so a pipe with supports a usual distance apart has no note. A span with less than 10 % of the
   length **and** of the work of its frame is a detail with one note, as two clamps side by side on a long pipe. (An earlier
   text here said that short spans were no worse than long ones. That came from supports 4 mm wide in the solid
   against points in the beams, where the kind of support hid the rest: up to 80 % more or 30 % less, at every
   span. How a real support holds a beam is still not in any note.) Only fixtures count as supports here;
   for lengths between other beams see the next table.

   *Short lengths between other beams* (`limits_solids::table_between_beams`). Where solid bars meet, the material is a
   block that hardly bends, but each beam bends in the calculation up to the point. Two rails 100 mm above each
   other, held at one end and pushed down at the other, with rungs every 40, 100 and 200 mm; solids of Tet10, 3 or
   4 mm. How much **more the beams move** than the solid (%), in brackets what the note says before it is rounded to 10:

   | Rails, rungs | 40 | 100 | 200 |
   |---|---|---|---|
   | 20 high × 10, rungs 20 high × 10 | +41 (39) | +27 (29) | +12 (14) |
   | 20 high × 10, rungs 10 high × 10 | +41 (39) | +30 (26) | +19 (16) |
   | Ø20, rungs Ø20 | +41 (46) | +27 (31) | +11 (15) |
   | Ø20, rungs Ø10 | +37 (35) | +25 (20) | +16 (13) |
   | 10 high × 20, rungs 10 high × 20 | +23 (23) | +14 (16) | +7 (–) |
   | tube 20 × 2, rungs tube 20 × 2 | +13 (no number) | −2 (no number) | −4 (no number) |
   | tube 20 × 4, rungs tube 20 × 4 | +29 (17) | +13 (13) | +5 (–) |

   A rail on two posts, 100 mm high and 40 or 100 mm apart, pushed down at its end 100 mm beside them, or in
   the middle between them through a stub of 10 × 10:

   | Rail, posts | end, 40 | end, 100 | middle, 40 | middle, 100 |
   |---|---|---|---|---|
   | 20 high × 10, posts 10 high × 10 | +6 (–) | +5 (–) | +20 (16) | +15 (19) |
   | 20 high × 10, posts 20 high × 10 | +14 (25) | +12 (23) | +30 (24) | +26 (27) |
   | tube 20 × 2, posts tube 20 × 2 | −5 (no number) | −8 (no number) | −38 (–) | −14 (no number) |

   The estimate is that for corners of sheets with the same numbers, so nothing was fitted to the bars; one more
   number, for tubes with a wall of a fifth of their height or more, is from the tubes of 4 mm here. A span that is
   pushed between two joints also has the difference of the spans between fixtures above. It is rough: twice too much
   for the rail that is pushed at its end. Thinner tubes give way at their joints about as much as this, so
   they have at most the note without a number; the example "Small tube frame" and a stand of long solid bars
   have none.

   *A step to a much thicker beam* (`limits_solids::table_steps`). The beams have the whole thicker section right from the
   step; the material of the thick one gives way round the end of the thin one. In a line, held at one end, 100 N down,
   sideways or along or 1 N·m at the other, sizes in mm. How much more the solid moves (Tet10, 1.5 or 2 mm
   at the thin piece), and what the note says before it is rounded to 5:

   | Pieces, load | Solid | Note |
   |---|---|---|
   | Ø60×300, Ø10×10, Ø60×300, down | +42.1 | 42 % |
   | Ø60×300, Ø10×20, Ø60×300, down | +21.6 | 22 % |
   | Ø60×300, Ø10×30, Ø60×300, down | +14.6 | 15 % |
   | Ø30×200, Ø10×10, Ø30×200, down | +24.9 | 24 % |
   | Ø30×200, Ø10×20, Ø30×200, down | +15.6 | 15 % |
   | Ø30×200, Ø10×30, Ø30×200, down | +11.3 | 11 % |
   | Ø20×100, Ø10×10, Ø20×100, down | +12.4 | 12 % |
   | Ø20×100, Ø10×20, Ø20×100, down | +9.0 | – |
   | Ø20×100, Ø10×30, Ø20×100, down | +7.1 | – |
   | Ø15×100, Ø10×10, Ø15×100, down | +3.1 | – |
   | Ø15×100, Ø10×20, Ø15×100, down | +2.6 | – |
   | Ø15×100, Ø10×30, Ø15×100, down | +2.3 | – |
   | Ø10×10, Ø60×600, down | +19.2 | 22 % |
   | Ø10×10, Ø30×300, down | +16.0 | 17 % |
   | Ø10×10, Ø20×200, down | +10.0 | 11 % |
   | Ø40×200, Ø10×30, down | +7.0 | – |
   | Ø40×200, Ø10×60, down | +8.0 | – |
   | Ø40×200, Ø10×100, down | +5.8 | – |
   | Ø40×100, Ø10×10, Ø40×100, pulled | +38.5 | 38 % |
   | Ø40×100, Ø10×30, Ø40×100, pulled | +20.4 | 20 % |
   | Ø20×100, Ø10×10, Ø20×100, pulled | +7.5 | – |
   | Ø20×100, Ø10×30, Ø20×100, pulled | +5.6 | – |
   | Ø40×100, Ø10×10, Ø40×100, twisted | +27.2 | 27 % |
   | Ø40×100, Ø10×30, Ø40×100, twisted | +9.5 | – |
   | Ø20×100, Ø10×10, Ø20×100, twisted | +10.4 | – |
   | Ø20×100, Ø10×30, Ø20×100, twisted | +5.5 | – |
   | 40 high × 40, 15 of 20 × 10, 40 × 40, down | +27.1 | 28 % |
   | 40 high × 10, 15 of 10 × 10, 40 × 10, down | +31.7 | 31 % |
   | 40 high × 40, 15 of 20 × 10, 40 × 40, sideways | +28.3 | 30 % |
   | 40 high × 10, 15 of 10 × 10, 40 × 10, sideways | +5.9 | – |
   | 30 × 10 high and wide, 15 of 20 × 10, 30 × 10, down | +3.9 | – |
   | 40 × 15 high and wide, 15 of 10 × 10, 40 × 15, down | +26.7 | 23 % |
   | Ø40×150, tube Ø20×2, 20 long, Ø40×150, down | +12.1 | 11 % |
   | Ø40×150, tube Ø20×5, 20 long, Ø40×150, down | +15.4 | 14 % |

   The estimate takes the end of the thin beam as a stiff round stamp on a large block (formulas in `thin/limits.rs`,
   from K. L. Johnson, *Contact Mechanics*, to be checked). The numbers for how much less a block gives way that is not
   much larger were fitted to these solids, so they agree partly by construction; the last four rows were
   not used for it. The note comes from 10 % on, so a little more can be without one (10.4 % in the table).
   Where the thick beam is a tube there is the note without a number, if a solid one would matter.

   *A narrow beam on a thin wall* (`limits_solids::table_pressed_walls`). A beam with both ends fixed, and a stub that presses on
   its middle with 100 N; solids of Tet10, 1.6 to 3 mm. How much more the solid moves at the end of the stub (%), and whether there is
   the note, which has no number:

   | Beam (mm), length | Stub | Solid | Note |
   |---|---|---|---|
   | Tube 20 × 2, 100 | 5; 10; 15; tube 20 × 2 | +99; +38; −3.5; −13 | yes; yes; –; – |
   | Tube 20 × 2, 240 | 10 | +3.4 | – |
   | Tube 20 × 1; 20 × 4, 100 | 10 | +214; −7.0 | yes; – |
   | Tube 40 × 2, 160 | 10; tube 20 × 2 | +801; +285 | yes; yes |
   | Round tube Ø20 × 2; × 1, 100 | Ø10 | +17; +88 | yes; yes |
   | I 40 × 4; × 2, 160, on the flange | 10 | −15; −9.6 | –; – |
   | I 40 × 4; × 2, 160, on the web | 10 | +139; +689 | yes; yes |
   | Channel 40 × 2, 160, on the web | 10 | +790 | yes |

   The wall bends in below the stub by about 0.12 (1 − b/W)^2.7 W² N/(E t³) for a wall W wide and t thick and a beam b wide, half
   as much on a round tube. That is fitted to the tubes, and agrees with the webs. It decides only
   whether there is a note: where the wall does more than 10 % of the work of the frame. The movement and the stress of the
   wall are higher than shown then, so Simple mode shows it too. A channel that is pushed along its web twists, which is another matter
   (above). Not measured: legs of angles and webs of T sections, and force and moment together (a moment on a
   thin wall has the note of the other joints).

   *Steps with open sections* (`limits_solids::table_open_steps`). 120 mm, a neck of 20 mm (the last two: 30 mm), 120 mm; height =
   width × walls in mm. How much more the solid moves (%), pushed down; sideways:

   | Thick, neck | Down | Sideways |
   |---|---|---|
   | Block 60, I 20 × 2 | +22.9 | +17.0 |
   | Block 60, T 20 × 3 | +25.3 | +20.1 |
   | Block 60, channel 20 × 3 | −13.8 | +24.9 |
   | Block 60, angle 20 × 3 | +21.8 | +21.8 |
   | I 40 × 4, bar 10 | +107 | +778 |
   | T 40 × 4, bar 10 | +89 | +524 |
   | I 60 × 4, I 20 × 2 | +227 | +3 180 |
   | I 40 × 4, I 30 × 4 | +67 | +1 220 |
   | T 40 × 4, T 30 × 4 | +6.6 | +15.5 |

   The estimate for bars does not fit them (13 for 25 %, and far too little on a web), so all of these have the note
   without a number. There is none if the thin section is more than 0.9 times as large as the other one, or if a rough
   limit says that it matters little.

   *Known limits of the notes on movement.* More than 10 % off without a note: a T picked on a solid and pushed down along its web
   (+10 to +11 %); a bar of Ø20 with a neck Ø10 × 10 that is twisted (10.4 %). Not measured: a load spread along a
   short rail between two posts; tubes with walls between a fifth and a tenth of their height at joints that are close to each
   other; short beams between joints on sheets.

   *Long profiles with short sides.* Sheets in the middle of the walls against solids, movement in %. 120 mm
   long, sides of 30 mm, the flat ones held at their outer edge, the standing one pushed sideways at its top,
   by the width of a side over its thickness:

   | | 3 | 4 | 5 | 7 | 10 |
   |---|---|---|---|---|---|
   | Angle | +11 | +8 | +7 | +6 | +5 |
   | T | +37 | +26 | +20 | +17 | +12 |

   300 mm long, held at one end and pushed at the other, down; sideways:

   | Profile | Side/thickness | Movement |
   |---|---|---|
   | Angle 30 × 30 | 3; 5; 7.5 | +12, +12; +5, +5; +3, +3 |
   | T 60 × 30 | 3 | +0.1, +0.5 |
   | Channel 100 × 12, × 20, × 30, 4 mm | 3, 5, 7.5 | +1.1, +3.4; +1.1, +3.3; +1.1, +4.1 |
   | Plate 100 × 4 with a rib of 20, 40 | 5, 10 | +0.3, +0.6; +0.6, +1.0 |
   | Square tube 40 × 5 | 8 | +1.9, +1.9 |

   So a sheet with a fold or a joint along it gets the warning below 5 times as **wide** as thick, but never
   stops the run. The width goes to where the middles meet, whichever side of a solid was picked. Ribs that carry
   along their length are within 1 % and must have no more notes.

   *Short sides that are pushed sideways* (`sheet_corners::table`). The calculation bends each sheet up to the middle of the
   other one; the real corner is a block. Profiles 20 mm long, 100 N across the upper end, solids of Tet10 with 0.8 times the thinnest
   sheet. How much more the sheets move than the solid, and in brackets what the note says before it is
   rounded to 5. "–": no note. Free height by 4 mm thickness:

   | Sheets of 4 mm | 3 | 5 | 7 | 9 | 12 |
   |---|---|---|---|---|---|
   | T, 30 mm to each side, middles | +27.2 (24) | +19.5 (19) | +15.2 (15) | +12.4 (12) | +9.7 (–) |
   | The same picked on the solid | +2.3 (–) | +0.5 (–) | −0.0 (–) | −0.2 (–) | −0.3 (–) |
   | Angle, foot 30 mm, middles or picked on either side | +6.6 (–) | +5.9 (–) | +5.4 (–) | +5.1 (–) | +4.5 (–) |
   | Channel 60 mm wide on its base, middles or picked | +7.7 (–) | +4.6 (–) | +3.4 (–) | +2.5 (–) | +2.0 (–) |
   | Square tube 32 mm wide inside on its base, middles | +15.6 (16) | +13.3 (14) | +11.4 (12) | +10.1 (11) | +8.4 (–) |
   | The same picked outside | +16.7 (15) | +14.1 (14) | +11.9 (12) | +10.5 (11) | +8.7 (–) |

   Other sizes, sheets in the middles, 20 and 32 mm high (thickness of the upright on that of the flat sheets):

   | | 20 high | 32 high |
   |---|---|---|
   | T, 20 and 60 mm to each side | +22.8 (21), +13.8 (13) | +15.4 (14), +10.6 (11) |
   | Angle, foot 20 and 60 mm | +8.1 (–), +3.1 (–) | +6.8 (–), +2.9 (–) |
   | Z, 20 and 60 mm to each side | +7.8 (–), +3.1 (–) | +6.7 (–), +2.8 (–) |
   | Tube, 20 and 60 mm wide | +15.8 (17), +9.5 (–) | +12.2 (13), +8.0 (–) |
   | T 2 on 4, 3 on 4, 4 on 3, 4 on 2, 6 on 6 | +22.8 (21), +19.8 (19), +14.8 (17), +17.2 (19), +30.2 (27) | +14.4 (14), +13.4 (13), +11.8 (13), +15.1 (17), +20.6 (19) |
   | Angle, the same | +12.4 (12), +7.2 (–), +4.7 (–), +4.7 (–), +9.0 (–) | +9.0 (–), +6.0 (–), +4.3 (–), +4.6 (–), +7.8 (–) |
   | Channel, the same | +15.5 (18), +9.3 (11), −0.2 (–), −3.3 (–), +5.8 (–) | +9.7 (11), +5.8 (–), −0.3 (–), −2.3 (–), +3.8 (–) |
   | Tube, the same | +30.6 (33), +19.7 (21), +7.1 (–), +1.5 (–), +17.5 (18) | +20.1 (22), +13.9 (16), +7.1 (–), +3.8 (–), +14.8 (16) |
   | T, angle, Z pushed down along the upright | +11.1 (12), +1.3 (–), +4.2 (–) | +11.0 (12), +1.3 (–), +3.8 (–) |

   The T of 20 mm as two parts in a joint, 120 mm long: −1.0 (–) if the upright is drawn to the side of the flat
   sheet, as the real one is, and +12.7 (15) if it goes on to 0.5 mm from its middle. 30 mm long: +15.5 (15) at 0.5 mm and
   +20.7 (21) up to the middle.

   *One and two parts* (`corner_joints::the_corner_of_one_and_of_two_parts`). The round pot of section 17: solid +13.5 %, one part and
   two parts say 12 % for lids up to the outside of the wall and any mesh. Before, two parts said 40 to 100 %, as
   the work was counted on both edges.

   *Two thicknesses, one part.* The pots of section 17 (`corner_joints::the_note_on_corners_of_two_thicknesses`), and other profiles, 30 mm high,
   that no number of the estimate was fitted to (`sheet_corners::table_two_thicknesses`). The solid, what the note says, and what it said before:

   | Wall on lid | Solid | Now | Before |
   |---|---|---|---|
   | Round 20/10; lid to 105 | +28; +28 | 30; 33 | 39; 49 |
   | Round 16/10, lid to 105 | +20 | 24 | 31 |
   | Round 10/6 | +12 | 16 | 17 |
   | Round 4/12 | +12 | 9 ("about 10") | no note |
   | Square 20/10 | +27 | 26 | 36 |
   | Square 20/4 | +40 | 43 | 68 |
   | Square 10/4; lid to 105 | +14; +14 | 18; 20 | 20; 24 |

   | Upright on flat | 8 on 3 | 3 on 8 | 3 on 6 |
   |---|---|---|---|
   | T; pushed down | +42 (46); +33 (31) | +35 (31) | |
   | Angle; pushed down | +10.6 (–); +1 (–) | +24 (23) | |
   | Channel on its base | −5 (–) | +26 (31) | |
   | Tube on its base | 0 (–) | +51 (56) | +31 (34) |

   The moment was taken as even all the way through the block. In a lid under pressure it falls quickly: in the 20/10 pot from 1 197 N·mm/mm at
   the middle of the wall to 698 at its side. Now it changes by the shear force, and what turns the block is the moment at its
   side.

   *Thin round walls.* The table is from before this point, but for the round 4/12. The estimate gave 6 to 7 % for that pot, and nothing was
   told. It took the moments as they were calculated. That is right if the block is small against the way over which the bending
   changes, as in a square pot, whose walls bend over their whole width. In a round wall the bending is over within a few times
   1/β, β⁴ = 3 (1 − ν²)/(R t)²: 16 mm for R = 100 and 4 mm, where the block takes 4 to 6. Held there, the wall is 1.7 times as
   stiff against a turn, takes over more of the moment, and the lid bends less. That has a closed form (long tube, held a little farther up; see
   `thin/sheet_corners.rs`), with no new number and no second solution. The estimate is still a little low: over these 20 round shapes (the last one of the second table left out) the sheets
   move 0.8 to 1.7 times as much too far as it says, 1.2 in the middle. So where most comes from round walls it is told from 8.3 % on.

   Pots as above (`corner_joints::the_note_on_thin_round_walls`), one part, elements of 12 mm. Solids: Tet10 as large as the wall is
   thick or less (3 mm against 3.6 in the pot 3/9: 0.2 %). "Says" is not rounded; the note rounds to 5. "–": no note.

   | Wall/lid | Round: solid (mm) | Sheets | Says; before | Square: solid (mm) | Sheets | Says |
   |---|---|---|---|---|---|---|
   | 4/12 | 0.1522 | +12.0 % | 9.0; – | 0.2014 | +4.3 % | – |
   | 5/12 | 0.1330 | +13.7 % | 10.7; – | 0.1867 | +5.6 % | – |
   | 6/12 | 0.1174 | +14.1 % | 11.5; 10.1 | 0.1713 | +6.9 % | – |
   | 4/8 | 0.3602 | +11.9 % | 10.9; 10.0 | 0.5617 | +4.4 % | – |
   | 3/9 | 0.3395 | +11.2 % | 9.2; – | 0.4608 | +3.1 % | – |
   | 8/12 | 0.0943 | +13.8 % | 11.7 | | | |
   | 10/12 | 0.0788 | +14.4 % | 11.7 | | | |
   | 10/20 | 0.0302 | +16.9 % | 10.6 | | | |
   | 6/9 | 0.2083 | +11.6 % | 10.9 | | | |
   | 5/7 | 0.3970 | +10.1 % | 9.8 | | | |
   | 4/16 | 0.0799 | +9.6 % | – (5.6) | | | |
   | 3/12 | 0.1742 | +9.3 % | – (6.2) | | | |
   | 4/5 | 0.9528 | +7.3 % | – (8.0) | | | |

   Other shapes, not used for any number (`corner_joints::the_note_on_tubes_with_a_ring`): a tube or cone, held at its far end, with a
   ring of the outside radius R and a hole, pushed along the axis at the hole. Solids of Tet10 with 0.8 times the thinner one:

   | R, length, hole; wall/ring | Solid (µm, 100 N) | Sheets | Says |
   |---|---|---|---|
   | 60, 100, 20; 3/8 | 1.592 | +16.1 % | 13.3 |
   | 150, 150, 40; 6/14 | 1.720 | +12.3 % | 10.5 |
   | 80, 100, 50; 4/10 | 0.624 | +29.9 % | 28.4 |
   | 100, 100, 30; 4/10, 50 wider at the held end | 2.281 | +9.7 % | 12.3 |
   | The same, 40 narrower | 2.073 | +18.1 % | 12.8 |
   | 60, 25, 20; 3/8 | 1.517 | +18.2 % | 14.9 |
   | 300, 200, 100; 5/12 | 9.101 | +9.5 % | 8.5 |
   | 100, 100, 30; 12/6 | 4.050 | +11.8 % | 10.6 |

   *Two parts* (`corner_joints::the_note_on_two_parts`), a wall and a lid that goes beyond it, or ends at the wall. The closed form is used here too.
   With draft elements the moment is first taken to the fold (see "Draft elements at a fold" below); without that they said about half.
   Real difference from the solid, and in brackets what the note says; "–": no note:

   | Wall/lid, lid out to | Solid (mm) | High quality, 12 mm | Draft, 6 mm | Draft, 12 mm |
   |---|---|---|---|---|
   | Round 4/12, 106 | 0.1486 | +12.4 % (9) | +11.9 (10) | +10.4 (10) |
   | 4/12, 115 | 0.1416 | +11.1 (–) | +10.7 (–) | +9.3 (–) |
   | 5/12, 106 | 0.1298 | +14.6 (11) | +14.0 (12) | +12.1 (12) |
   | 6/12, 106; 115 | 0.1148; 0.1108 | +15.2 (12); +13.8 (10) | +14.4 (13); +13.1 (10) | +12.3 (13); +11.2 (10) |
   | 4/8, 106 | 0.3506 | +13.5 (12) | +12.4 (12) | +9.8 (13) |
   | 3/9, 106 | 0.3288 | +12.3 (10) | +11.7 (10) | +9.9 (10) |
   | 8/12, 110 | 0.0917 | +14.6 (12) | +13.9 (12) | +12.4 (12) |
   | 10/10, 112 | 0.1122 | +13.3 (13) | +11.5 (14) | +8.9 (14) |
   | 4/16, 106 | 0.0790 | +8.9 (–) | +8.6 (–) | +7.4 (–) |
   | 4/5, 106 | 0.9382 | +8.8 (9) | +6.5 (10) | +1.6 (10) |
   | 20/10, 112 | 0.0751 | +6.3 (–) | +4.4 (–) | −1.7 (–) |
   | Square 4/12, 5/12, 6/12, 4/8, 106 | 0.193 to 0.537 | +2.7 to +5.1 (–) | +2.3 to +4.7 (–) | +1.2 to +3.4 (–) |
   | Square 10/10, 112 | 0.1639 | +10.0 (–) | +8.9 (–) | +7.3 (–) |
   | *Lid ends at the wall:* round, eight of two thicknesses | | +1.1 to +4.9 (–) | −5.2 to +0.7 (–) | −8.3 to −4.3 (–) |
   | Round 10/10 | 0.1142 | +13.8 (12) | +11.8 (12) | +6.0 (13) |
   | Square, three of two thicknesses | | +0.6 to +1.8 (–) | −0.6 to +0.4 (–) | −2.5 to −1.8 (–) |
   | Square 10/10 | 0.1701 | +9.6 (–) | +8.2 (–) | +4.7 (–) |

   One part with draft elements of 6 mm (`the_note_on_thin_round_walls_with_draft_elements`): the first 13 round pots of the table above +6.9 to +16.7 %, with
   the same notes within 0.3 points and none for 4/16, 3/12 and 4/5; the square ones none.

   Missed above 10 %: the lid 115 on the wall 4/12 (two of three meshes). Told below 10 %: 4/5 (three), 4/8 and 3/9 (9.8, 9.9 %) and 10/10 (two)
   with draft elements of 12 mm. Those are stiffer than the sheet, which hides a part of the error of the corner.

   So of the 26 shapes of one part none that is more than 10 % off is without a note, and two have one at 9.5 and 9.7 %. The pot 4/5 is near the limit: a finer
   mesh can bring its note, at 7.3 %. Lids and rings under loads only.

   *A sheet that goes a little way into a solid* (`thin/sunk.rs`, `sunk_sheets::walls_at_every_depth`). It is held at its edge up to half a
   thickness deep, and at the surface from 1.5 on (section 17). The strip between bends in the calculation and not in the real part. The joint has the
   force and the couple there, so its work is known from balance, without any fitted number: bending, pull, and shear in and across the sheet.
   Block 100 × 100 × 40, held below; wall 80 long, 100 N across its upper edge, sheets with elements of 8 mm; solids Tet10 of 4 mm (3 for the
   3 mm wall). Real difference in %, and what the note says:

   | Wall, high × thick | Solid (0.01 mm) | 0 deep | 0.25 | 0.5 | 0.75 | 1 | 1.25 | 1.5 | 2 | 3 thicknesses |
   |---|---|---|---|---|---|---|---|---|---|---|
   | 30 × 5 | 0.551 | −4.8 (–) | 6.6 (12) | 18.9 (24) | 18.9 (29) | 20.9 (24) | 10.4 (15) | −6.3 (–) | −5.4 (–) | −4.4 (–) |
   | 60 × 10 | 0.579 | 1.5 (–) | 12.5 (10) | 24.4 (22) | 27.2 (25) | 24.6 (22) | 16.1 (13) | 0.4 (–) | 1.4 (–) | 0.5 (–) |
   | 100 × 10 | 2.521 | 0.9 (–) | 7.8 (–) | 15.1 (13) | 16.8 (15) | 15.0 (13) | 9.8 (–) | 0.0 (–) | 1.1 (–) | 0.1 (–) |
   | 60 × 5 | 4.130 | −2.6 (–) | 3.4 (–) | 9.7 (12) | 9.5 (14) | 11.0 (12) | 5.5 (–) | −3.7 (–) | −2.2 (–) | −3.8 (–) |
   | 100 × 5 | 18.86 | −1.7 (–) | 1.9 (–) | 5.7 (–) | 5.6 (–) | 6.2 (–) | 3.1 (–) | −2.6 (–) | −1.1 (–) | −2.6 (–) |
   | 60 × 3 | 18.53 | −2.9 (–) | 0.8 (–) | 4.5 (–) | 3.9 (–) | 3.4 (–) | 2.9 (–) | −2.2 (–) | −4.5 (–) | −3.4 (–) |

   The note tells what the strip adds, against the wall that ends at the surface: that is within 30 % of it in all cases. Told below 10 %: 30 × 5 at 0.25
   (6.6 %, draft 5.6 %) and 60 × 5 at 0.5 and 0.75 (9.1 to 9.7 %), walls that are 3 to 6 % too stiff at the surface. None missed above 10 % with high-quality elements.
   With the block held at one side (60 × 5) it is the same within 0.1. So the advice of the note holds for an upright wall: at the surface, or at least 1.5
   thicknesses deep, it is within 7 % of the solid. *Draft elements:* the same up to half a thickness (18.0 (23), 23.9 (20), 14.8 (12), 9.2 (12) % for the
   first four), but deeper the element that lies across the place where the sheet is held hardly bends. At 0.75 to 1.25 thicknesses they are −7 to
   +20 % off and at 1.5 to 3 **−2 to −17 %**, also for a sheet that is cast far in. There is no note on that, and the note up to half a thickness
   advises only the surface (−6 to +1 %).

   *A wall of several faces* (`a_wall_of_several_faces`). The 60 × 10 wall drawn as 1, 2, 3, 4, 6, 8 and 12 faces side by side is one smooth sheet: the strip
   adds 23.1 to 24.5 %, and the note says 23 to 24 % at 0.5 and 1 (high quality), 22 at 0.5 (draft), for any number.

   *A U with round corners* (`a_round_u_that_is_cast_in`), 80 wide, 60 high, cast in and pushed at its end, 8 mm elements, 0.5 and 1 deep. The edge
   counts by pieces: what one solid holds and is flat, or turns alike all along. What the strip adds, and in brackets the note:

   | R, thick, long | Pushed sideways | Down | Draft, 0.5: sideways; down |
   |---|---|---|---|
   | 10, 8, 25 | 32.4 (29), 33.2 (28) | 22.4 (19), 22.1 (18) | 31.3 (32); 19.7 (27) |
   | 10, 6, 30 | 20.0 (18), 21.5 (18) | 13.0 (11), 13.6 (11) | 20.0 (19); 12.2 (14) |
   | 25, 6, 30 | 18.2 (16), 19.3 (16) | 8.4 (–), 8.3 (–) | 18.3 (17); 7.8 (–) |
   | 39, 6, 30 | 15.4 (14), 16.0 (14) | 6.5 (–), 5.8 (–) | 15.2 (16); 5.2 (–) |

   *Known misses of this note* (tables of the review, 8 mm elements, not in the tests): nothing is said if another edge of the sheet is
   held below the surface. A plate 6 thick on a floor with a step of 10 or 30: 14 to 31 %; a rib 60 × 60 with two or three edges
   inside: 34 to 38 %. Nor for an S-shaped wall (two quarter circles of R 20): 14 to 21 %.

   *Walls with more than one edge inside* (`buried_ends`). The wall 60 × 10 of above, 80 long, in blocks 40 deep (80 at 4 thicknesses), 100 N on its upper edge
   (across, or up), or across its upright end beyond the block. Compared with one solid of the same shape, Tet10 of 5 mm (`buried_ends::table`; those of 8 mm move
   1 to 4 % less). Before and after the correction, in %, with elements of 8 mm; 5 mm; 8 mm draft:

   | Shape, load | Deep | Solid (0.001 mm) | Before | After |
   |---|---|---|---|---|
   | One block | 1 | 5.750 | +18; +18; +10 | the same |
   | One block | 2 | 5.750 | −5; −5; −11 | the same |
   | Two that touch, across | 1 | 5.757 | −21; −18; −41 | +16; +18; +8 |
   | | 2 | 5.757 | −30; −29; −42 | −8; −4; −13 |
   | | 4 | 5.788 | −34; −32; −48 | −8; −4; −12 |
   | Two 20 apart, across | 1 | 6.155 | −21; −14; −42 | +5; +11; −10 |
   | | 2 | 6.048 | −26; −25; −43 | −7; −5; −14 |
   | | 4 | 6.102 | −33; −31; −49 | −8; −6; −12 |
   | One, ends at mid-length, across | 1 | 8.652 | −13; −7; −34 | +2; +10; −11 |
   | | 2 | 7.741 | −19; −17; −28 | −9; −5; −16 |
   | | 4 | 7.347 | −22; −19; −32 | −8; −5; −11 |
   | The same, up | 2 | 0.1031 | −15; −12; −23 | −11; −6; −14 |
   | The same, at the end | 2 | 4.700 | −18; −16; −30 | −9; −5; −18 |

   Pushed along itself, the wall whose block ends at mid-length (`leaving_walls`, `Along`): before −18; −13; −28 at 2, after −13; −8; −19.

   There were two faults. (1) The solver looked for the solid as far from the edge as the edge is deep. So places of the edge beyond the end of the block
   were held too, by an arm as long as the wall is deep, or by the border of the block, though the joint of the upright end holds the line through which the wall
   leaves there. Now such a place is left out if another joint of the sheet holds it, or holds that line. (2) The search took the face where two blocks touch
   for one through which the wall comes out. Now it follows the sheet through the solids that touch. Where the wall does come out of the end of its block, the joint of
   the upright end is real and stays: without it the wall is right for a load across it, but moves 15 to 27 % too much at 2 thicknesses for loads up or along
   it, and more than 6 times as far as the solid at 10 (load at the lower end).
   Up to 0.75 thicknesses the upright ends have no joint, and all is as before. A wall in the side of a block (one upright edge inside) and ribs with two and three
   edges inside keep their joints and their movements. A plate on a block with the wall through both is now as one block (+19 at 0.5, before +15; −5 at 1.5, before 0).

   *Ribs in a corner* (60 × 60, 10 thick, 100 N across the free upright edge; as before the correction), 0, 0.5, 1, 1.5 and 2 thicknesses deep, elements of 8 mm; 5 mm; 8 mm draft. Two edges inside
   (solid 1.52): −6; −5; −6, +10; +13; +3, 0; +4; −6, **−24; −23; −29, −29; −28; −39**. Three (solid 0.300): 0; 0; +2, +21; +24; +14, +4; +9; −2, **−31; −30; −33,
   −39; −37; −49**. So from 1.5 thicknesses on they are far too stiff. The cause is not known yet.

   *Walls that leave the solid elsewhere* (`leaving_walls`), 60 high, 10 thick and 80 long, or 8 thick and round; block 40 deep, 100 N on the upper edge. In % against
   one solid (Tet10 of 5 mm): elements of 8 mm; 5 mm; 8 mm draft. Before the correction, where it was different, and now:

   | Wall | 0 | half a thickness deep (quarter circle, slanting: 5 mm) | 1 (10 mm) | 2 (20 mm) |
   |---|---|---|---|---|
   | Middle 0.5 outside the side of the block | −55; −40; −55 | −21; −12; −24 | −4; +1; −10 | +9; +10; +4 |
   | Middle 2 outside | −76; −67; −76 | −36; −27; −38 | −12; −7; −17 | +4; +5; −1 |
   | Tube R 30 on a boss of R 29 | −9; −7; −13 | −18; −10; −21 | −13; −9; −16 | −8; −6; −10 |
   | Tube R 30 on a boss of R 27 | −15; −12; −31 | −19; −13; −25 | −12; −10; −19 | −7; −6; −10 |
   | Quarter circle R 60, leaves through the end of the block | −23; −18; −30 | +2; +5; −9 | +1; +3; −13 | −3; +2; −19 |
   | Slanting 25° to the side through which it leaves | −23; −17; −26 | −13; −5; −20 | −6; −1; −14 | −11; −8; −20 |
   | Slanting 45° | −25; −18; −33 | −2; +7; −16 | before −46; −39; −57, now +7; +17; −13 | before −40; −36; −51, now −4; +1; −14 |
   | Block of 40 below the middle | −16; −12; −18 | +11; +17; +2 | +16; +22; +6 | −2; +4; −11 |
   | Pocket of 40 × 20 below the middle | −12; −8; −16 | +13; +16; +11 | before −21; −14; −43, now +5; +12; −11 | before −26; −25; −44, now −8; −5; −15 |
   | Hole of 20 below the middle | −14; −11; −17 | +10; +12; +9 | before +6; +1; −5, now +11; +8; +2 | before −5; −10; −13, now −4; −3; −13 |

   Over a step of 10 in the block (from the upper side 10, 15, 20, 30 deep): −5; −3; −14, −8; −6; −17, −7; −6; −17 and −1; +1; −5, as before. The hole at 1 is the only one that got
   farther from its solid; one block has +18 there (the strip), so it was nearer by chance.

   Where the sheet has no edge or joint on the face through which it leaves, nothing holds that line; the foot, held beside the solid, stands for it. A hold along the line where the sheet
   crosses the face would be right, but needs a new kind of joint. Leaving the places beside the solid out in all cases was tried: the quarter circle then moved 27 to 40 % too
   far at 5 to 20 mm.

   Drawn as two faces, split near where the wall leaves the block, the same walls are softer (8 mm elements, own solids of 4 mm, not a test): flat wall on a half block +29 at 1 and
   +6 at 2 (one face +1; −10); quarter circle +33; +24; +33 at 0.5, 1 and 2 (one face −15; −12; −17); slanting +22; +31; +16 (one face +3; +11; +6), up to +43 with 5 mm. As before the correction.

   *The note on these walls* (`a_wall_in_two_blocks`). Two blocks that touch are as one: at 0.5 and 1 the strip adds 24.9 % and the note says 21. With elements of 25 mm there is
   no note, as each block has too few conditions. At 0.5 it says 19 with blocks 20 apart (22 real; draft 22, 26) and 20 with the end at mid-length (17; draft 21, 19).

   *Known limits of this note.* The U with R 25, 6 thick, draft elements, pushed down: the strip adds 7.8 %, and the estimate is 10.07 % on Windows (a
   note) and 9.81 % on Linux (none); accepted by the owner, 2026-12-26. A short U with sharp corners, 6 thick and 30 long, pushed down: the strip adds 12 %, no note with elements of 6 mm (10 % with 12).
   Ribs of 10 mm in a T or U pushed sideways along their free edge: it says 10 to 14 % where the strip adds −1 to 6 %.

   *Walls that lean* (`walls_that_lean`), the same block and load, as they lean from the upright; height along the wall. "Strip" is the difference to the same
   wall that ends at the surface:

   | Lean, high × thick | Solid (0.01 mm) | At the surface | 0.5 deep; of that the strip | 1 deep; strip | Note (0.5; 1) |
   |---|---|---|---|---|---|
   | 30°, 60 × 5 | 3.025 | +1.9 % | +14.7; 12.5 | +15.6; 13.4 | 12; 12 |
   | 45°, 60 × 5 | 1.940 | +9 % | +23.0; 12.7 | +23.8; 13.5 | 11; 11 |
   | −45°, 60 × 5 | 1.938 | +10 % | +24.3; 13.4 | +25.2; 14.2 | 11; 11 |
   | 59°, 60 × 5 | 0.958 | +26 % | +42.1; 12.4 | +42.9; 13.1 | 11; 11 |
   | 45°, 40 × 8 | 0.150 | +37 % | +70.7; 24.7 | +72.6; 26.1 | 22; 21 |
   | −30°, 40 × 8 | 0.244 | +12 % | +40.8; 26.1 | +42.4; 27.5 | 25; 24 |

   The strip is right. **But a wall that leans by more than about 30° moves 9 to 37 % too much at the surface too**, as its corner is thicker than
   that of an upright one. From 20° on the note says that the difference can be larger. A leaning wall that ends at the surface has no note.

   *Round and crossing sheets.* A quarter of a round wall, R 60, 8 thick, 60 high, pushed at its upper edge along its axis of symmetry and across that
   (`a_quarter_of_a_round_wall`): +13.8 and +9.6 % at 0.5, +13.3 and +10.2 % at 1, told 13 and – at both, drawn as 1, 3 or 6 faces. With the bending alone it was 3 %. T, U, box, a floor
   with three ribs and a plate, 6 thick, 100 long, cast into a block (`profiles_that_are_cast_in`), elements of 8, 12, 25 and 50 mm, draft of 12 and 50: the strip adds
   1 to 9 % and no note is there. (Before, with 50 mm, some said 17 to 100 %.) With draft elements of 50 mm it adds up to 19 %, without a note:
   a sheet with fewer than four conditions of the joint tells nothing. *Not of the strip:* the U and the ribbed floor move 17 to 27 % more than the
   solid already at the surface with 12 mm, pushed down.

   *Draft elements at a fold* (`thin/draft_folds.rs`, `draft_folds::the_note_at_folds`). An element with three nodes has one value of the moment, that of
   its middle, so at a fold the moment some way away from it is shown. The shear force says how much the moment changes on that way (balance, no
   fitted number); at a fold of two sheets both have the same moment, and the smaller result counts. Highest von Mises stress (MPa); "true" is high quality
   with 3 mm (6 mm: the same within 0.2 %, 1 % for the angle that is held at both ends):

   | Shape; true | Automatic: shown, note | 24 mm | 12 mm | 6 mm | 3 mm |
   |---|---|---|---|---|---|
   | Box 200 × 150 × 100 with a partition, 4 thick, on its lower face, pressure on the top; 301 | 219 (−27 %), 295 | 149 (−51), 279 | 213 (−29), 293 | 254 (−16), 298 | 279 (−7), – |
   | The box without it, pressure inside; 424 | 339 (−20 %), 416 | 283 (−33), 399 | 333 (−22), 414 | 377 (−11), 420 | 400 (−6), – |
   | 10 thick; 71.7 | 58.5 (−18), 70.5 | 47.9 (−33), 67.2 | 57.4 (−20), 70.2 | 64.4 (−10), 71.1 | 68.0 (−5), – |
   | 2 thick; 1667 | 1325 (−21), 1642 | 1109 (−33), 1572 | 1304 (−22), 1630 | 1473 (−12), 1654 | 1568 (−6), – |
   | Angle 60, 80, 3 thick, pushed aside; 28.6 | 27.5 (−4), – | 25.5 (−11), 28.6 | 26.6 (−7), – | 27.2 (−5), – | 27.7 (−3), – |
   | Angle, pressure on the upright; 45.9 | 44.1 (−4), – | 40.7 (−11), – | 42.9 (−7), – | 43.7 (−5), – | 44.6 (−3), – |
   | Pot R 100, 4 thick, pressure on the lid; 395 | 367 (−7), 409 | 344 (−13), 389 | 359 (−9), 402 | 373 (−6), – | 385 (−3), – |
   | 10 thick; 63.3 | 61.6 (−3), – | 59.8 (−6), – | 62.1 (−2), – | 63.0 (−1), – | 63.2 (0), – |
   | T 120, 50 high, 4 thick, web pushed aside; 17.6 | 16.4 (−7), – | 14.6 (−17), 17.4 | 15.6 (−11), 17.5 | 16.5 (−6), – | 17.0 (−3), – |

   The note is there from 10 % on, measured from the stress that is shown. The stress that it names is within 8 % of the true one. One missed (12.7 %), one where only
   7.6 % is missing. *The estimate of the error does not tell this:* it is a mean over the part. It was 13 % for the box with 25 % missing, and 12 % for the
   angle with 12 % and for the pot with 8 %. **The same happens where a sheet is held, and there is no note:** angle held at both ends with pressure
   on its foot 10.3 instead of 12.1 (automatic) and 5.7 (24 mm); T with pressure on its plate 33.5 instead of 39.5 and 24.9.

   *Large elements at a T* (`thin/coarse_tees.rs`, `tests/thin/coarse_tees.rs`). A plate that is held at one end, and a wall along its middle that
   is not: all that the wall carries goes into the plate at one point, where the stress in a sheet has no limit. For given loads the
   movement at the load is too small by the energy of the error, so its estimate (section 18) says how much. That estimate is too low where the
   stress has a peak. How much was measured without a T: a plate of 4 mm, 100 × 100, 100 × 200 or 200 × 100, clamped along 50, 25
   or 100 mm of one side, elements of 2.5 to 35 mm (`table_of_what_the_estimate_misses`). True error over the estimated one in the elements that
   touch the end of the clamp:

   | | In the plane | Across | Taken |
   |---|---|---|---|
   | High quality | 1.25 to 1.55 | 1.3 to 2.2 | 1.4 |
   | Draft | 2.1 to 3.5 | 1.1 to 2.1 | 2.3 |

   Ts under their own weight, high quality: how much more they move with 0.12 mm at the end of the wall (0.5 mm: 0.2 % less), by the work of the
   load, and what the note says, not rounded:

   | Plate wide × long, wall high; thick | Automatic | 8 mm | 15 | 20 | 30 | 40 | 60 | 80 |
   |---|---|---|---|---|---|---|---|---|
   | 200 × 600, 100; 5/5 | 11.9 (–) | 2.8 (–) | 6.2 (–) | 9.2 (–) | 12.5 (–) | 16.9 (16) | 27.7 (33) | 33.8 (45) |
   | 100 × 300, 50; 3/3 | 10.1 (–) | 5.2 (–) | 10.9 (–) | 14.8 (12) | 23.6 (27) | 29.1 (38) | 39.5 (46) | 42.8 (51) |
   | 300 × 500, 60; 4/8 | 10.8 (–) | 4.2 (–) | 8.1 (–) | 10.3 (–) | 13.8 (16) | 18.4 (25) | 25.1 (37) | 31.7 (46) |
   | 120 × 400, 150; 8/4 | 3.6 (–) | 1.2 (–) | 2.9 (–) | 4.7 (–) | 8.2 (–) | 12.6 (–) | 18.2 (14) | 27.0 (24) |
   | *Two parts:* the first | 11.1 (–) | 2.8 (–) | 5.1 (–) | 8.3 (–) | 5.1 (–) | 14.4 (13) | −5.9 (11) | −1.5 (11) |
   | the second | 7.0 (–) | 4.8 (–) | 5.0 (–) | 13.9 (11) | −2.9 (10) | 2.1 (11) | −5.8 (13) | −22.6 (12) |
   | the third | 11.4 (–) | 9.8 (–) | 7.7 (–) | 10.9 (–) | 9.1 (11) | 1.4 (14) | 11.3 (24) | 1.1 (22) |
   | the fourth | 3.0 (–) | 1.3 (–) | 3.0 (–) | 4.8 (–) | 7.5 (–) | 13.8 (–) | 4.3 (12) | 10.9 (14) |

   One part: 14 notes, all where it is more than 10 %; 7 cases of 10 to 12.6 % have none. (Two parts are measured against one part with small
   elements.) With two parts and elements of 30 mm or more the joint gives way too, which can
   cancel the error or go beyond it; so the note there says "too small or too large", and in 9 of the 13 cases with such elements the movement
   was within 10 % (one more note is with 20 mm, at 13.9 %).
   Draft, 10 mm: 12.5 (14), 18.5 (27), 12.2 (17), 8.9 (–); two parts 12.6 (13), 24.7 (29), 26.1 (19), 9.0 (11). No note if the wall is held too or
   is pushed sideways (below 1.5 %).

   *Where a fixture gives the movement* the movement does not change, but the forces do. The first T with its wall moved down by 1 mm:
   12.3 % less force with 8 mm than with 40 (22 % if its weight acts too). The ring 80, 100, 50; 4/10 above moved at its hole by 1 µm: 123.3 N
   as sheets, 160.3 N as a solid (−23 %, where the movement by a force is +30 %). So both notes then speak of the forces, without a number
   (`large_elements_at_a_tee_that_is_moved`, `a_corner_with_a_given_movement`).

   **Against a solid the large elements are not worse.** How far the free end goes down (mm; `table_of_small_elements`), as a solid with Tet10 of 0.6
   to 0.8 mm at the end of the wall, and as one part of sheets with 0.12 mm there and with the automatic mesh:

   | | Solid | Sheets, small elements | Sheets, automatic |
   |---|---|---|---|
   | First | 0.442 | 0.516 (+17 %) | 0.461 (+4 %) |
   | Second | 0.0813 | 0.0963 (+18 %) | |
   | Third (elements of 6.4 mm elsewhere, not settled) | 0.385 | 0.478 (+24 %) | |
   | Fourth (the same) | 0.0581 | 0.0673 (+16 %) | |

   The real plate and wall meet in a block of their thickness and not in a point. So shells that are refined there leave the solid, and the note
   says to calculate the parts as one solid. *No note says that shells with small elements move 16 to 24 % too much here.*

   The estimate (`thin/sheet_corners.rs`) is worked out from the results: the work of bending over the length that is too
   much, by the moment that each sheet really hands over at a fold, against the work of all sheets and beams that
   are joined. How much the block gives way was fitted with three numbers to the solids of the first table and those with other
   thicknesses; the other widths, 6 mm and the loads along the upright were not used for it. It is told from 10 % on, and was
   within a quarter of the difference (and 2 %) in all cases of the first tables. It is an estimate of the movement at the load, for one
   load; with several loads it is a mean of them. **Without a note though a little above 10 %:** a T picked on a solid and pushed
   down along its upright, +10.4 and +10.3 %.

   *Held warping of solid bars.* Bars of 120 mm, held at one end and twisted with 5 N·m: highest von Mises stress
   (MPa) in solids with elements of 1 mm at the wall, in the middle and at some distances from the wall, and
   what the held-warping warning gives as the most. Right at the wall it grows with a finer mesh.

   | Section | Middle | 0.5 mm | 1 mm | 2 mm | Warning |
   |---|---|---|---|---|---|
   | 12 × 10 | 33.1 | 28.0 | 26.8 | 28.6 | (58.9) |
   | 20 × 10 | 17.6 | 18.1 | 16.1 | 13.5 | (24.6) |
   | 25 × 10 | 13.5 | 14.9 | 13.8 | 10.5 | (none) |
   | 30 × 10 | 10.8 | 13.2 | 11.8 | 9.0 | 15.0 |
   | 40 × 10 | 7.7 | 10.7 | 9.6 | 7.2 | 11.0 |
   | 40 × 5 | 28.1 | 40.1 | 36.9 | 30.9 | 44.9 |

   The stress along the beam is highest at the corners, where the twist gives none, and in a solid bar it is
   gone within a tenth of the height. So a solid bar has the warning only if it is at least 3 times as wide as
   thick; the numbers in brackets are what it said before.

   *Curved sheets at a held edge.* A tube of radius R = 100 mm under pressure with a fixed edge: moment at the
   edge against theory, by the side of the elements over √(R t), 200 mm long:

   | t (mm) | automatic (14 mm) | about 1 | 0.5 | 0.3 | 0.2 |
   |---|---|---|---|---|---|
   | 0.5 | 2.0: −11 % | −5 % | −1 % | −1 % | |
   | 1 | 1.4: −6 % | −6 % | −1 % | −1 % | −1 % |
   | 2 | 1.0: −4 % | −4 % | −2 % | −2 % | −2 % |
   | 5 | 0.6: −4 % | | −4 % | −4 % | −4 % |
   | 10 | 0.4: −8 % | | −8 % | −8 % | −8 % |

   For thicker sheets the rest is the difference of the theory, which is for thin ones. The column "automatic" is that
   of before the change below.

   *The automatic mesh at held edges* (owner decision 2026-12-23). It used to go by the size of the part only: the
   tube 1000 mm long got 38 mm, and lost most of the moment at the edge. Now it has 0.3 √(R t) at the edge,
   and the size grows by 0.3 of the distance from there. Moment at the edge against theory (nodes); in
   brackets against a mesh with 0.1 √(R t) over a band of 2 √(R t):

   | t (mm) | before (2 032 nodes) | 0.5 √(R t) over a band 0.5 √(R t) wide | **0.3 √(R t) at the edge** | 0.3 over 0.5 | 0.2 at the edge | 0.2 over 1 |
   |---|---|---|---|---|---|---|
   | 0.2 | −84 % | −2.1 % (8 231) | **−0.8 % (10 787)** | −0.6 % (14 195) | −0.3 % (15 390) | −0.2 % (31 873) |
   | 0.5 | −66 % [−65] | −2.4 % (5 746) [−2.0] | **−1.1 % (7 311) [−0.7]** | −0.6 % (9 531) [−0.2] | −0.5 % (10 294) [−0.1] | −0.4 % (20 659) [0.0] |
   | 1 | −47 % [−46] | −1.6 % (4 490) [−0.7] | **−1.0 % (5 591) [−0.1]** | −0.9 % (7 110) [0.0] | −0.9 % (7 645) [0.0] | −0.9 % (14 969) [0.0] |
   | 2 | −28 % [−27] | −2.4 % (3 599) [−0.6] | **−1.8 % (4 363) [0.0]** | −1.8 % (5 463) [0.0] | −1.7 % (5 847) [+0.1] | −1.8 % (11 021) [0.0] |

   A band of even size costs more than it gives, as the bending is highest at the edge itself. The estimated error
   of the whole tube falls from 4 % to 0.2 %.

   The same is done at the ends of a sheet that a joint holds, at folds of curved sheets, at edges that a force
   pushes across the sheet, and in a sheet on which the round edge of another one stands. Tube 300 mm long, 1 thick: on a
   plate of 20 mm the moment at
   its end is 0.4 % above the theory for a fixed edge (9 325 nodes); beside a ring 6 mm thick it is 0.1 % below that with
   elements of 1.5 mm there (11 835 against 57 556 nodes). Free-form edges on a face are not covered.
   The bands of a part have at most about 20 000 elements; with more all get larger.

   A typed element size and a smallest size win, and so does a mesh control that is finer than the overall size: one on the
   face, and a sphere or a box inside it. Then a note says so when the elements at
   such an edge are larger than √(R t), and gives half of that as the size to use. It looks at the bend along the
   edge: beside the straight edge of a half tube the sheet bends over a longer way.

20. **Bolts, pins and other connectors on sheets** (0.9.6, issue #368;
   `crates/simplesim-bench/tests/thin/holes.rs` and `connectors.rs`), every pull request, with the checks of
   section 16 on every run and every connector in balance by itself to a relative 1e-8.

   *Against the same model in solids* with the connectors of 0.9.4. All of steel, 40 mm wide, bolts of 8 mm with
   a head of 14 mm in holes of 9 mm, a pin of 10 mm; the drawings are the functions of `holes.rs`. The
   solids are Tet10 of 4 mm, 1 mm at the holes. Against 5 and 1.8 mm their movements change by up to 1 % (1.4 %
   for the lap joint of 1.5 mm and the crossed strips with a Sliding joint, 2.1 % for the hole of the crossed strips
   with the bolt alone), their forces by up to 0.1 % (1.2 % for the bending in the lap joint of 1.5 mm, 1.1 % for
   the pull in the crossed strips with a Sliding joint). Differences in %, elements of 10, 5 and 2.5 mm:

   | Case: movement | Solid | 6 nodes: 10 | 5 | 2.5 | 3 nodes: 5 | 2.5 |
   |---|---|---|---|---|---|---|
   | Lap joint 3 + 3, one bolt: loaded end, along | 0.01875 mm | +0.6 | +0.5 | +0.4 | −2.5 | −1.7 |
   | Lap joint 3 + 3, one bolt: hole against hole | 0.01018 mm | +2.0 | +1.7 | +1.6 | −3.5 | −2.2 |
   | Lap joint 3 + 3, two bolts: loaded end, along | 0.0133 mm | +0.5 | +0.3 | +0.3 | −1.9 | −1.3 |
   | Lap joint 3 + 3, two bolts: hole against hole | 0.005497 mm | +2.2 | +1.8 | +1.7 | −3.0 | −1.7 |
   | Lap joint 3 + 3, two bolts: hole against hole, bolt 2 | 0.005423 mm | +2.1 | +1.6 | +1.6 | −3.2 | −1.9 |
   | Lap joint 2 + 5, one bolt: loaded end, along | 0.01931 mm | +0.4 | +0.7 | +0.3 | −1.7 | −1.3 |
   | Lap joint 2 + 5, one bolt: hole against hole | 0.01038 mm | +1.0 | +1.5 | +0.9 | −2.5 | −2.0 |
   | Lap joint 1.5 + 1.5, one bolt: loaded end, along | 0.03204 mm | +0.9 | +0.7 | +0.7 | −3.0 | −1.8 |
   | Lap joint 1.5 + 1.5, one bolt: hole against hole | 0.0149 mm | +3.4 | +2.8 | +2.6 | −4.7 | −2.4 |
   | Lap joint 6 + 6, one bolt: loaded end, along | 0.01696 mm | −1.6 | −1.6 | −1.6 | −3.5 | −3.1 |
   | Lap joint 6 + 6, one bolt: hole against hole | 0.01269 mm | −1.8 | −1.8 | −1.9 | −4.2 | −3.8 |
   | Lap joint 3 + 3, tightened, free to bend: loaded end, along | 0.05595 mm | −0.1 | +0.1 | 0.0 | −0.9 | −0.8 |
   | Lap joint 3 + 3, tightened, free to bend: loaded end, up | −2.185 mm | +0.3 | +0.5 | +0.3 | 0.0 | +0.1 |
   | 2 on a block, the bolt alone, pulled up: loaded end, up | 3.084 mm | +0.4 | +0.5 | +0.5 | −1.4 | −1.0 |
   | 8 on a block, the bolt alone, pulled up: loaded end, up | 0.5527 mm | −0.5 | −0.5 | −0.5 | −0.8 | −0.7 |
   | 4 on a block, the bolt alone, pulled along: loaded end, along | 0.2052 mm | −0.3 | −0.2 | −0.1 | −0.3 | −0.2 |
   | 4 on a block, the bolt alone, pulled along: loaded end, up | −0.7135 mm | −0.3 | −0.2 | −0.1 | +0.1 | +0.1 |
   | 4 on a block, Sliding, tightened, pulled up: loaded end, up | 0.02788 mm | +0.3 | +1.3 | +1.8 | −4.8 | +0.3 |
   | 4 on a block, Sliding, tightened, pulled along: loaded end, along | 0.08691 mm | −2.9 | −2.8 | −2.7 | −2.9 | −2.8 |
   | 4 on a threaded block, pulled up and along: loaded end, up | 0.5096 mm | +0.4 | +0.4 | +0.4 | −1.4 | −1.1 |
   | Crossed strips of 2, Sliding, tightened: loaded end, up | 0.2373 mm | +1.5 | +3.4 | +2.3 | −4.9 | −1.2 |
   | Crossed strips of 2, the bolt alone: loaded end, up | 0.5772 mm | +0.5 | +0.6 | +0.6 | −1.5 | −0.7 |
   | Crossed strips of 2, the bolt alone: hole against hole | −0.01473 mm | −1.9 | −1.8 | −1.9 | −5.2 | −5.2 |
   | Strips of 2 with a gap, tightened: hole against hole | −0.9412 mm | +1.1 | +1.2 | +1.2 | 0.0 | +0.4 |
   | Strips of 4 with a gap, tightened: hole against hole | −0.1196 mm | +1.3 | +1.4 | +1.4 | +0.2 | +0.6 |
   | Lug 5 in a fork 3 + 3, pin: loaded end, along | 0.01915 mm | +0.1 | +0.2 | +0.3 | −1.0 | −0.6 |
   | Lug 5 in a fork 3 + 3, pin: hole against hole | −0.004109 mm | +0.3 | +0.3 | +0.3 | −2.2 | −2.1 |
   | Lug 2 in a fork 2 + 2, pin: loaded end, along | 0.03393 mm | −0.1 | 0.0 | +0.1 | −1.3 | −0.9 |
   | Lug 2 in a fork 2 + 2, pin: hole against hole | −0.003124 mm | −0.1 | 0.0 | 0.0 | −6.6 | −6.5 |
   | Lap joint 3 + 3, one pin: loaded end, along | 0.01626 mm | +0.4 | +0.2 | +0.2 | −2.3 | −1.5 |
   | Lap joint 3 + 3, one pin: hole against hole | −0.007492 mm | +1.8 | +1.3 | +1.1 | −3.8 | −2.3 |

   "Hole against hole" is the mean movement of the edge of one hole against the other one, so the give of
   the joint alone. Tolerances, with elements of 5 mm: 4 %, with 3 nodes 8 %; 10 against 5 mm: 2 %.

   Pull, shear and bending of the bolts and pins in all these cases are within 0.4 % (3 nodes: 0.7 %), but for
   the pull in the tightened lap joint that is free to bend (+1.0 %) and the bending in the lap joints of 2 + 5 (−1.4 %) and
   1.5 + 1.5 mm (−1.5 %). Tolerance: 1.5 %. Where there is no joint they follow from statics.

   | Case | Reference | Difference | Tolerance |
   |---|---|---|---|
   | Bracket 40 × 40 × 3 mm, its foot bolted to a block and its upright pulled up, 18.5 mm beside the bolt, the bolt alone: movement up; sideways; two surfaces, elements of 10 and 5 mm, and picked faces | solid, Tet10 of 3.5 mm, 1.2 mm at the hole (against 4 and 1.8 mm: 0.4 %) | +0.9 to +1.2; +0.1 to +0.4 % | 2 % |
   | The same: pull; bending | statics | round-off | 2 % |
   | Sheets given by their top or bottom surface instead of the middle (4 of the cases) | each other | the same mesh, the same numbers | 0.01 % |
   | The same 4 cases turned in space | not turned (another mesh) | −0.48 to +0.02 % | 0.5 % |
   | Four bolts tightened to 10, 14, 6 and 0 kN: force in each; between the sheets (Sliding, 6 and 3 nodes; Bonded) | the typed force; their sum | round-off | 1e-6 % of 14 kN |
   | Fork of two sheets in one part and a lug on a pin; bolt through two sheets of one part | the same as separate parts; statics | 1e-6; round-off | 0.5 %; 1e-7 |
   | Lever held by a pin and a spring to the ground only | statics | round-off | 1e-8 |
   | Spring on the top of a sheet as its only support: force, moment about the picked face | statics | round-off | 1e-8 |
   | Rigid link, sheet to sheet and to a block: force, moment, distances kept | statics | round-off | 1e-8 |
   | Lap joint without fixtures: shear in the bolt with inertia relief, pulled at both ends and at one; with soft springs | statics | 0.002 %; round-off | 0.01; 0.5 % |
   | A post of beams on a sheet that hangs on a bolt | statics | 5e-8 | 1e-6 |
   | Foils of 0.5 and 0.1 mm, 100 mm long, joined by a bolt: accuracy of the solution; balance of forces | the limits of the solve checks | 5e-14; 1e-7 | 1e-6 |

   *What sheets do not show here:*
   * **A sideways load also changes the pull of a bolt.** In solids that lie on each other (Sliding), a
     load across the bolt presses it together with 11 to 85 N for every 1000 N: 25 to 85 N in the lap joints,
     11 to 13 N in the sheets on a block. Sheets give 0 and 5 N, so they show **more clamping force than there is**.
     For a well tightened bolt that is little (+1.0 % in the lap joint, +1.5 % for M16 with 30 kN and 5 kN
     across), but not if the load across is far above the tightening: with 1000 N of tightening and 5000 N
     across, solids keep 755 N and sheets 997 N, +32 %. A bolt that is not tightened gets up to 2 MPa less
     than in solids by that.
   * **The corner of a folded sheet.** See "Folded sheets" below: the bracket on its block is 1 to 6 % too soft.
     Pulled up at its foot edge its top goes sideways by 3.9e-3 to 4.0e-3 mm in place of 4.5e-3 (−12 to −14 %; with
     a Bonded joint −15 to −16 %), while it moves up by 3.65e-3 (−1 to 0 %). In reality the edge would open; a
     Sliding joint tells that it pulls.
   * **The peak of the pull at the border of a Sliding joint.** Solids show the highest value at one point there,
     which grows with a finer mesh; sheets show the mean over half a thickness. Lap joints of 4 and 3 mm:
     solids (Tet10 of 4 mm, 1.2 mm at the hole) 38 and 15 MPa on 19 and 30 % of the area, sheets with elements of 8 to
     3 mm 15 to 43 and 10 to 12 MPa on 20 to 41 %. A sheet pulled off a block evenly with 5 MPa: 5.00 MPa.
   * **Contact.** A pin pushes on the wall of a hole on one side and pulls on the other, for sheets as for solids
     since 0.9.4. Contact is not calculated; the results say so, and the area within one hole diameter is marked
     and left out of adaptive meshing.

   *Tried and left out:* half the thickness under the head as an elastic layer, against pull, tilting and shear.
   It made the slip of the lap joints worse: up to +7 % instead of −1.9 to +3.4 %.

   *Holes a little off one line*, up to the accepted 0.01 mm, on sheets of 2, 0.5 and 0.1 mm: pull, bending and
   movement within 0.01 % of holes on one line. Before, a run with holes 0.008 mm apart was refused.

   *A pin in a part of a circle* (a notch of half a circle, a corner of a quarter) has the same shear and bending in
   sheets and solids. Both note that the pin also holds where a real one would come out.

   *A spring marks nothing on a sheet as not reliable:* the stress is that of the same force as a load, to 1e-5.

   *Folded sheets* (`crates/simplesim-bench/tests/thin/folds.rs`). An angle, foot 40 mm (outside), 40 mm wide, pushed at the
   end of its upright square to it. How much more it moves than the solid (Tet10 of 1.5 mm, of 1 mm or less for
   1 mm sheets), with elements of 2.5 mm. **Made of its middles, or of the faces on the outside or on the inside of
   the fold, it is the same to 0.3 %** in this table, whose legs make 60 to 150°. For gentle folds between two
   thicknesses it is not: see below.

   | Upright × thickness (mm), angle | Foot held at its end | Its lower face fixed | Bonded on a steel block |
   |---|---|---|---|
   | 20 × 3, 90° | +2.9 | +2.3 | +7.1 % |
   | 40 × 3 | +2.4 | +1.0 | +3.2 % |
   | 80 × 3 | +1.9 | +0.5 | +1.6 % |
   | 40 × 1, foot 1 | +0.9 | +0.6 | not calculated |
   | 40 × 6, foot 6 | +5.3 | +2.0 | +8.4 % |
   | 40 × 5, foot 3 | +3.7 | −2.5 | +2.5 % |
   | 40 × 3, foot 5 | +6.8 | +7.7 | +9.6 % |
   | 40 × 3, 60° | +8.6 | +9.8 | +10.8 % |
   | 40 × 3, 120° | +0.9 | −3.1 | +1.8 % |
   | 40 × 3, 150° | +0.4 | −5.7 | +1.6 % |
   | 20, 40, 80 × 3 with a Sliding joint | | | +6.8, +3.2, +1.5 % |
   | 40 × 3 on the block, pulled along the upright | | | −1.9 % |

   (60° is made of its middles only.)

   With elements of 10 and 5 mm the first three rows are 0 to 5 % lower. Tolerances on every pull request: 5 % against
   the solid; 0.5 % between the three ways (on a block 1 %).

   *What was wrong.* The picked faces run on to the outer corner, so each leg was half a thickness too long: the 40 mm
   angle moved 9 to 15 % too much, the 20 mm one up to 32 %. And the joint of the foot ended at the middle
   of the upright, half a thickness before the material does, with a foot that could bend below the upright: 15 to
   22 % more on a block with both ways of making the sheet. Now the sheets end where their middles meet, and the joint holds
   a pad as wide as the upright below the corner, which moves as one with the fold (`thin/middles.rs`, `thin/joints.rs`).
   Nothing in either is fitted to these numbers.

   *Worse shapes on a block* (`folds::table_worse`; upright 40 × 3 mm, elements of 2.5 mm, the solid of 1.5 mm; the
   three ways of making the sheet within 0.1 %). The owner accepted about 10 % for a thicker foot and for acute angles
   on 2026-12-24. The rows below 60° and above 5 mm are worse than that; the note at the joint gives the figure of
   the shape.

   | Foot of 4, 5, 6, 8 mm, 90° | +6.2, +9.5, +13.7, +23.5 % |
   |---|---|
   | Foot of 3 mm, 80, 75, 60, 45, 30° | +5.1, +6.1, +10.8, +20.8, +47.4 % |

   *Pushed another way* (40 × 3, elements of 2.5 mm, solids of 2 mm with 0.6 mm at the corners): across to the other
   side +1.2 %, pulled along the upright −3.2 %, pushed along the bend −4.4 %, twisted +1.2 %.

   *Gentle folds between two thicknesses* (`thin/wedges.rs`, `folds::table_gentle…`). The middles of 6 and 3 mm sheets
   meet 4 mm from the picked fold line at 160° between the legs, 9 mm at 170°, 17 mm at 175°. The solid is a wedge
   there. Until 2026-12-24 the sheets above 160° kept the length of the picked faces: +119 % (outside) and −59 %
   (inside) at 170° for 6 and 3 mm on a block. Now they have the thickness and the middle of the wedge. Off against the
   solid (Tet10 of 1.5 mm), elements of 2.5 mm, middles / outside / inside:

   | Foot and upright | Held | 140° | 150° | 155° | 160° | 166° | 170° | 175° |
   |---|---|---|---|---|---|---|---|---|
   | 6 and 3 mm | end of the foot | 5.4 / 5.4 / 5.4 | 5.6 / 5.6 / 5.6 | 5.9 / 0.8 / 0.9 | 6.5 / −0.5 / −0.7 | 7.7 / −0.2 / −0.3 | 8.7 / 0.1 / 0.0 | 5.3 / 0.3 / 0.3 % |
   | 3 and 6 mm | end of the foot | 2.2 / 2.2 / 2.2 | 2.3 / 2.3 / 2.3 | 2.6 / 0.3 / 0.7 | 3.1 / −0.1 / −0.2 | 4.7 / 0.0 / −0.1 | 7.5 / 0.0 / −0.1 | 31.8 / 0.1 / 0.1 % |
   | 6 and 3 mm | on a block | 7.8 / 7.8 / 7.7 | 7.5 / 7.1 / 7.4 | 7.7 / −1.0 / 1.8 | 8.0 / −1.6 / −1.2 | 8.5 / −0.8 / −0.3 | 7.3 / −0.2 / 0.2 | −26.2 / −1.7 / −1.4 % |
   | 3 and 6 mm | on a block | 2.0 / 1.8 / 1.9 | 3.8 / 3.8 / 3.6 | −5.8 / 6.8 / −0.5 | −6.2 / 1.7 / 2.1 | −2.7 / 0.8 / 2.3 | −3.3 / 0.3 / 1.9 | −4.5 / 0.5 / 0.0 % |

   With outside elements of 8 mm the last three columns are −3.1 to +3.1 %. The step between 150 and 155° is where the
   wedge takes over from the corner (20 to 30° between the normals, mixed): the sheet theory of the corner is that much too soft. Sheets
   made of **drawn middles** do not change, as a drawing of middles does not say how the thickness changes; they get a note.

   *A step in thickness* at the fold (the solid has an edge below the fold on each of its two backs, `folds::table_steps`), 6
   and 3 mm, 150 to 180° (a flat sheet at 180°), faces on the outside: held at the end −1.1 to −4.0 % and −0.1 to −0.9 % (thin foot).
   On a block +0.4 to −3.7 % with the thick foot, but **with the thin foot +3.1 % at 150°, −7.7 % at 160°, −15.3 % at 170°
   and −17.8 % at 175°** (elements of 8 mm: +19.9 to −4.2 %). There the 6 mm leg hardly bends, and most of the movement is the
   turn of the glued 3 mm sheet right beside the step, which a sheet does not show exactly. A note at the joint says so. At 180°, where all of it lies
   on the block, −1.4 and −3.9 % (8 mm: +17 and +3 %, of a movement of 0.003 mm and less).

   *A corner that is only partly on the block* (`folds::table_ends`, `folds::table_starts`; 40 × 40 × 3, block to
   x or from x; the corner is x = 0 to 3; elements of 2.5 and 5 mm; faces on the outside).

   | Block to x = | 0.5 | 1 | 1.5 | 2 | 2.5 | 2.9 | 3 | 3.1 | 4 | 5 |
   |---|---|---|---|---|---|---|---|---|---|---|
   | Now | −10.8; −19.3 | −11.8; −23.6 | −4.2; −13.8 | 0.5; −6.0 | 2.8; −1.3 | 3.0; 0.7 | 2.8; 0.7 | 1.5; −0.8 | 2.9; 1.6 | 3.0; 1.8 % |

   | Block from x = | −1 | 1 | 2 | 2.5 | 2.9 | 3 | 3.1 | 5 |
   |---|---|---|---|---|---|---|---|---|
   | Now | 3.4; 2.3 | 4.9; 4.1 | 4.9; 4.9 | 4.6; 5.0 | 4.1; 4.6 | 7.4; 8.1 | 7.6; 8.0 | 6.4; 5.9 % |
   | Before | 3.4; 2.3 | 3.8; 2.4 | 1.9; 0.6 | 1.3; 1.8 | 0.7; 0.8 | 7.4; 8.1 | 7.6; 8.0 | 6.4; 5.9 % |

   Before, nothing up to x = 3 was calculated (commit ade813e: the part could move freely), and it was −9.5 % at 3.1.
   With the block to x = 0.1 the search finds no joint for any of the sheets, only for the solid; to 1.5 mm it finds none for sheets made of
   drawn middles, and to 3.1 mm none for the faces on the inside, whose drawn faces begin at 1.5 and at 3. The run then stops
   and says that the part is not held or joined. Below three quarters of the corner a note says that the
   movement can be up to a quarter too small. About 3 % are left as a step where the block begins right at the inside of the corner
   (solids: +0.7 %): there the solid corner still keeps the foot from bending up to x = 3, and the sheet bends from its middle at 1.5 on.
   Legs of one thickness on a block near 180°, where the pad below the fold becomes nothing: +0.8 to +1.5 % from 165 to 176° (before: a step of 3.6 % between 174 and 174.3°).

   *What is left* is the theory of sheets. It bends the legs up to the point where the middles meet, half a thickness
   inside the solid corner, and joins them stiffly there. The error in movement falls with the length of the leg: about
   5 % at 10 thicknesses, 7 to 8 % at 7. An acute angle and a thick foot with a thin upright are worse (table above),
   as more of the leg is inside the corner. A note at the joint tells it. On a much softer block (E a tenth) +5.5 % in place
   of +3.2 %, on a much stiffer one +1.6 %.

   *Not covered:* angles below 90° cannot be made of picked faces yet (the program takes the two faces for the two
   sides of one sheet); two **separate** sheets that meet at a corner with a joint have no pad below it. Where a hole or
   another fold is nearer to a fold than about a thickness, the sheet keeps its length there, with a note.

   *Tubes and boxes:* a square tube 30 × 30 × 3, 60 mm long, pushed sideways, and the same with a lid under its weight,
   picked from outside or inside against its middles: movement 0.02 %, volume exact (tolerance 0.5 and 0.1 %).

   *Solids are unchanged.* 116 runs of the assembly suite were compared bit for bit with the build before
   (movements, stress, strain, reactions, checks, error estimate, everything on parts, joints and connectors,
   notes): 113 are equal. The other three also differ between two runs of the build before. So are the runs of section 16 to 18 and the one-part studies.

21. **Design studies of shells, beams and several parts** (0.9.6, issue #370;
   `crates/simplesim-bench/tests/thin/design.rs`), every pull request. Each row against a run of the project after
   the same value was typed, with the joints found again: mesh, movements, stresses, reactions and
   everything about sheets and beams are the same to the last bit, and so are the numbers of the table.

   | Study | What is varied |
   |---|---|
   | Two sheets with a joint | thickness of the part below; size of the load; mesh size |
   | Strip of two faces | thickness of one face |
   | Square tube on a plate | side and wall of the tube |

   Also: a thickness with which the sheets no longer touch gives a row that names the joint that is gone; a
   thickness below the limit of 3 and a wall thicker than half the tube give failed rows with the reason, and the
   others run; a joint that is switched off stays off.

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
