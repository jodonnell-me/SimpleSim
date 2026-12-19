# SimpleSim benchmark scoreboard

_Generated automatically from the benchmark results by `simplesim-bench scoreboard`. Do not edit by hand._

SimpleSim is checked against known answers: textbook formulas and published benchmark results, with the source of each reference shown. A gated quantity must stay inside its pass band (docs/BENCHMARKS.md). A tracked quantity is measured and shown, but not yet held to a band.

## Run information

| Level | Day (UTC) | Commit | Machine | SimpleSim |
|---|---|---|---|---|
| nightly | 2026-12-19 | 82f207f17d5a | linux x86_64, 4 processors | 0.7.0 |

## Summary

Gated quantities that pass their bands: 40 of 42. The others are marked ✗ below. 16 runs did not finish; see below.

## Accuracy

Errors are against the reference value, on the high quality (Tet10) mesh. "Default" is the automatic mesh size the app uses.

| Case | Quantity | Reference | Source | Coarse | Medium | Fine | Default | Result |
|---|---|---|---|---|---|---|---|---|
| bar | end stretch (UX) | 0.050000 mm | Gere & Goodno, Mechanics of Materials, 8th ed., section 2.2, delta = F L / (E A) = 0.05 mm | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| bar | stress at middle (SX) | 100.000000 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., section 1.2, sigma = F / A = 100 MPa | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| bearing-plate | stress across the plate (SX) | 50.000000 MPa | statics: net-section stress F / (W t) = 50 MPa away from the hole and the fixed end (Saint-Venant) | 0.00 % | 0.00 % | 0.00 % | 0.00 % | tracked |
| cantilever | tip deflection (UZ) | -1.007650 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., beam bending term, plus the shear term with the Cowper (1966) shear coefficient, J. Appl. Mech. 33(2), 335-340 | 0.94 % | 0.78 % | 0.75 % | 0.86 % | ✓ |
| cantilever-stress | bending stress at L/2 (SX) | 75.000000 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., flexure formula (eq. 5-13), sigma = M c / I = 75 MPa | 0.65 % | 0.15 % | 0.14 % | 0.14 % | ✓ |
| cook-membrane | right edge midpoint, vertical movement (UY) | 23.960000 mm | R. D. Cook, Concepts and Applications of Finite Element Analysis, Cook's membrane (converged movement of the loaded edge midpoint 23.96; from memory, to be checked against the book and a second source) | 0.16 % | 0.06 % | 0.01 % | 0.02 % | ✓ |
| elastic-bar | end movement (UX) | 0.100000 mm | Statics and Hooke's law (Gere & Goodno, Mechanics of Materials, 8th ed., section 2.2): springs and bar in series, F/(k A) + F L/(E A) = 0.1 mm | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| gravity-bar | free end sinks (UZ) | -0.000002 mm | Gere & Goodno, Mechanics of Materials, 8th ed., sec. 2.3 (bar hanging under its own weight): delta = rho g L^2 / (2 E) = 1.9246e-6 mm (downward) | 0.05 % | 0.05 % | 0.05 % | 0.05 % | ✓ |
| gravity-bar | stress at middle (SZ) | 0.003849 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., sec. 2.3 (bar hanging under its own weight): sigma = rho g z with z up from the free end, with rho = 7.85e-9 t/mm3 and g = 9806.65 mm/s2 | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| gravity-bar | stress near the top (SZ) | 0.006928 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., sec. 2.3 (bar hanging under its own weight): sigma = rho g z with z up from the free end, with rho = 7.85e-9 t/mm3 and g = 9806.65 mm/s2 | 0.06 % | 0.02 % | 0.04 % | 0.04 % | ✓ |
| hinge-lame | hoop stress at bore (SY) | -54.545455 MPa | Closed form worked out for this case from the radially symmetric plane strain solution u_r = C1 r + C2 / r (Timoshenko & Goodier, Theory of Elasticity, 3rd ed., thick cylinder, section to be checked) with u_r(a) = 0 and sigma_r(b) = -p: sigma_theta(a) = 2 lambda C1 = -54.545 MPa | 0.47 % | 0.53 % | 0.08 % | 0.04 % | ✓ |
| hinge-lame | outside movement (UX) | -0.003545 mm | Closed form worked out for this case from the radially symmetric plane strain solution u_r = C1 r + C2 / r (Timoshenko & Goodier, Theory of Elasticity, 3rd ed., thick cylinder, section to be checked) with u_r(a) = 0 and sigma_r(b) = -p: u_r(b) = C1 (b - a^2/b) = -3.5455e-3 mm | 0.01 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| hinge-torsion | bore turn (UY) | 0.000776 mm | Closed form worked out for this case from the ring shear solution u_theta = A r + B / r (Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section to be checked): u_theta(a) = T/(4 pi mu h) (1/a - a/b^2) = 7.7588e-4 mm | 0.87 % | 0.03 % | 0.00 % | 0.09 % | ✓ |
| kirsch | stress at hole edge (SX) | 300.000000 MPa | Kirsch (1898) via Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 35 (section number from memory, to be checked against the book), sigma_max = 3 sigma = 300 MPa (infinite plate); width check: Peterson, Stress Concentration Factors, chart 4.1 (chart number and polynomial from memory, to be checked against the book), 3.003 at d/W = 0.05 (0.1 % effect) | 16.83 % | 3.85 % | 0.89 % | 1.68 % | ✓ |
| lame | bore growth (UX) | 0.009533 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book), radial displacement of a thick cylinder, with the plane-strain substitution, chapter 2 (eps_z = 0): 0.009533 mm | 0.06 % | 0.03 % | 0.01 % | 0.01 % | ✓ |
| lame | hoop stress at bore (SY) | 166.666667 MPa | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book) (thick-walled cylinder), sigma_t = p (b^2 + a^2) / (b^2 - a^2) at r = a = 166.67 MPa; Roark 8th ed., Table 13.5 | 0.22 % | 0.03 % | 0.23 % | 0.03 % | ✓ |
| mh-curved-in-plane | tip deflection, in-plane (UY) | 8.855560 mm | Closed-form curved-bar deflection (Castigliano with Winkler bending, axial, coupling and shear terms), S. P. Timoshenko, Strength of Materials Part I, curved bars, or Roark's Formulas for Stress and Strain, curved beams (section to be checked); MacNeal & Harder (1985) value 0.08734 remembered, unverified, 1.3 % lower, not used | 0.08 % | 0.06 % | 0.06 % | 0.07 % | ✓ |
| mh-curved-out-of-plane | tip deflection, out-of-plane (UZ) | 50.220000 mm | MacNeal & Harder (1985), FEAD 1, 3-20, curved beam, unit tip load (value from memory, to be checked against the source) | 2.15 % | 1.36 % | 0.95 % | 1.53 % | ✓ |
| mh-cylinder-nu-0.49 | bore radial movement (UX) | 0.005040 mm | Lame thick-walled cylinder in plane strain, Timoshenko & Goodier, Theory of Elasticity, 3rd ed. (closed form rebuilt from the Lame stresses; article number to be checked). MacNeal & Harder (1985) give published numbers for this problem that were not available here | 0.40 % | 0.05 % | 0.00 % | 0.02 % | ✓ |
| mh-cylinder-nu-0.499 | bore radial movement (UX) | 0.005060 mm | Lame thick-walled cylinder in plane strain, Timoshenko & Goodier, Theory of Elasticity, 3rd ed. (closed form rebuilt from the Lame stresses; article number to be checked). MacNeal & Harder (1985) give published numbers for this problem that were not available here | 0.39 % | 0.07 % | 0.00 % | 0.04 % | ✓ |
| mh-cylinder-nu-0.4999 | bore radial movement (UX) | 0.005062 mm | Lame thick-walled cylinder in plane strain, Timoshenko & Goodier, Theory of Elasticity, 3rd ed. (closed form rebuilt from the Lame stresses; article number to be checked). MacNeal & Harder (1985) give published numbers for this problem that were not available here | 0.36 % | 0.05 % | 0.03 % | 0.05 % | ✓ |
| mh-straight-extension | tip extension (UX) | 0.003000 mm | MacNeal & Harder (1985), FEAD 1, 3-20, straight cantilever, unit tip load (value from memory, to be checked against the source); agrees with beam theory with shear deformation (Timoshenko & Goodier, Theory of Elasticity, for the bending term) | 0.09 % | 0.08 % | 0.08 % | 0.08 % | ✓ |
| mh-straight-in-plane | tip deflection, in-plane (UY) | 10.810000 mm | MacNeal & Harder (1985), FEAD 1, 3-20, straight cantilever, unit tip load (value from memory, to be checked against the source); agrees with beam theory with shear deformation (Timoshenko & Goodier, Theory of Elasticity, for the bending term) | 0.23 % | 0.19 % | 0.18 % | 0.18 % | ✓ |
| mh-straight-out-of-plane | tip deflection, out-of-plane (UZ) | 43.210000 mm | MacNeal & Harder (1985), FEAD 1, 3-20, straight cantilever, unit tip load (value from memory, to be checked against the source); agrees with beam theory with shear deformation (Timoshenko & Goodier, Theory of Elasticity, for the bending term) | 0.34 % | 0.28 % | 0.26 % | 0.26 % | ✓ |
| mh-straight-twist | tip edge movement from twist (UZ) | 0.341085 mm | Saint-Venant torsion of a rectangular bar, theta = T L / (G J), Timoshenko & Goodier, Theory of Elasticity, 3rd ed. (series for J from memory, to be checked); the remembered MacNeal & Harder (1985) value 0.03208 differs from this by about 6 % and is not used | 7.51 % | 2.20 % | 0.65 % | 0.65 % | ✓ |
| nafems-le1 | stress in Y at D (SY) | 92.700000 MPa | NAFEMS LE1 (The Standard NAFEMS Benchmarks, TNSB Rev. 3, 1990), target 92.7 MPa as quoted in the Abaqus Benchmarks Manual section 4.2.1, the COMSOL Application Library 'Elliptic Membrane' and Altair OptiStruct verification OS-V 0010 (section numbers from secondary listings) | 9.20 % | 0.53 % | 0.15 % | 0.39 % | ✓ |
| nafems-le10 | stress in Y at D (SY) | -5.380000 MPa | NAFEMS LE10 (The Standard NAFEMS Benchmarks, TNSB Rev. 3, 1990), target -5.38 MPa as quoted in the Abaqus Benchmarks Manual (LE10, section 4.2.10), the COMSOL Application Library 'Thick Plate' and Altair OptiStruct verification OS-V 0060 (section numbers from secondary listings) | 3.57 % | 0.59 % | 0.48 % | 0.29 % | ✓ |
| nafems-le3 | displacement in X at A (UX) | 185.000000 mm | NAFEMS LE3 (The Standard NAFEMS Benchmarks), target ux = 0.185 m = 185 mm at the loaded point A, as listed for the Abaqus Benchmarks Manual (4.2.3), the ESRD NAFEMS Benchmarks guide and Altair OS-V 0030; secondary listing, unverified (documents not read); 18 degree polar hole unconfirmed | 5.81 % | 1.08 % | 0.87 % | 47.02 % | tracked |
| nafems-le5 | stress in X at A (SX), lower flange tip | -108.000000 MPa | NAFEMS LE5 (The Standard NAFEMS Benchmarks), target -108 MPa for sigma_xx at A, as listed for the Abaqus Benchmarks Manual (4.2.5), Ansys Verification Manual (VMFEBSTA-LE5) and Altair OS-V 0040; secondary listing, unverified (manuals not read); position of A unconfirmed | 1.05 % | 1.11 % | 1.48 % | 0.56 % | tracked |
| remote-cantilever | bending stress at L/2 (SX) | 112.500000 MPa | Gere & Goodno, Mechanics of Materials, 8th ed., flexure formula (eq. 5-13), sigma = F (L/2 + d) c / I = 112.5 MPa | 0.44 % | 0.10 % | 0.10 % | 0.09 % | tracked |
| remote-cantilever | tip deflection (UZ) | -1.382650 mm | Timoshenko beam: F L^3/(3EI) + F d L^2/(2EI) + F L/(kappa G A), Cowper (1966) J. Appl. Mech. 33(2) 335-340 for kappa; end-moment term from Gere & Goodno, Mechanics of Materials (to be checked) | 0.85 % | 0.72 % | 0.68 % | 0.78 % | tracked |
| sphere | bore growth (UX) | 0.004000 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 141 (section number from memory, to be checked against the book), radial displacement of a spherical shell at r = a: 0.004000 mm | 0.55 % | 0.19 % | 0.04 % | 0.04 % | ✓ |
| sphere | hoop stress at bore (SY) | 71.428571 MPa | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 141 (section number from memory, to be checked against the book) (spherical shell), sigma_t = p (b^3 + 2 a^3) / (2 (b^3 - a^3)) at r = a = 71.43 MPa | 3.56 % | 1.23 % | 0.54 % | 0.54 % | ✓ |
| torsion | rim movement at the end (UY) | 0.082761 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 (section number from memory, to be checked against the book), twist phi = T L / (G J), rim movement phi R = 0.08276 mm; Gere & Goodno, Mechanics of Materials, 8th ed., eq. 3-15 | 0.01 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| torsion | shear stress at the surface (SYZ) | 63.661977 MPa | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 (section number from memory, to be checked against the book), tau = T R / J = 63.66 MPa; Gere & Goodno, Mechanics of Materials, 8th ed., eq. 3-11 | 2.23 % | 0.10 % | 0.40 % | 1.08 % | ✓ |
| torsion-remote | rim movement at the end (UY) | 0.082761 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 (section number from memory, to be checked against the book), twist phi = T L / (G J), rim movement phi R = 0.08276 mm; Gere & Goodno, Mechanics of Materials, 8th ed., eq. 3-15 | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| torsion-remote | shear stress at the surface (SYZ) | 63.661977 MPa | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 (section number from memory, to be checked against the book), tau = T R / J = 63.66 MPa; Gere & Goodno, Mechanics of Materials, 8th ed., eq. 3-11 | 2.23 % | 0.10 % | 0.40 % | 1.08 % | ✓ |

## 2D accuracy

Flat models: plane stress, plane strain and axisymmetric. Errors are against the reference value, on the high quality (Tri6) mesh. "Default" is the automatic mesh size the app uses.

| Case | Quantity | Reference | Source | Coarse | Medium | Fine | Default | Result |
|---|---|---|---|---|---|---|---|---|
| elastic-bar-2d | end movement (UX) | 0.150000 mm | Statics and Hooke's law (Gere & Goodno, Mechanics of Materials, 8th ed., section 2.2): springs and bar in series, F/(k A) + F L/(E A), A = thickness x height = 20 mm^2: 0.15 mm | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| elastic-rod-axisym | top movement (UZ) | 0.381972 mm | Statics and Hooke's law (Gere & Goodno, Mechanics of Materials, 8th ed., section 2.2): springs and bar in series, F/(k A) + F L/(E A), A = pi R^2 = 78.54 mm^2: 0.38197 mm | 0.00 % | 0.00 % | 0.00 % | 0.00 % | ✓ |
| kirsch-2d | stress at hole edge (SX) | 300.000000 MPa | Kirsch (1898) via Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 35 (section number from memory, to be checked against the book), sigma_max = 3 sigma = 300 MPa (infinite plate); width check: plate 20 hole diameters wide, Peterson, Stress Concentration Factors, chart 4.1 (chart number and polynomial from memory, to be checked against the book), 3.003 at d/W = 0.05 (0.1 % effect) | 15.38 % | 10.51 % | 1.21 % | 1.17 % | ✓ |
| lame-axisym | bore growth (UX) | 0.009533 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book), radial displacement of a thick cylinder with eps_z = 0 (ends held by rollers): 0.009533 mm | 0.04 % | 0.01 % | 0.00 % | 0.00 % | ✓ |
| lame-axisym | hoop stress at bore (SY) | 166.666667 MPa | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book) (thick-walled cylinder), sigma_t = p (b^2 + a^2) / (b^2 - a^2) at r = a = 166.67 MPa; Roark 8th ed., Table 13.5 | 0.99 % | 0.46 % | 0.17 % | 0.05 % | ✓ |
| lame-plane-strain | bore growth (UX) | 0.009533 mm | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 and chapter 2 (section numbers from memory, to be checked against the book), radial displacement of a thick cylinder with the plane strain substitution (eps_z = 0): 0.009533 mm | 0.02 % | 0.02 % | 0.00 % | 0.00 % | ✓ |
| lame-plane-strain | hoop stress at bore (SY) | 166.666667 MPa | Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book) (thick-walled cylinder), sigma_t = p (b^2 + a^2) / (b^2 - a^2) at r = a = 166.67 MPa; Roark 8th ed., Table 13.5 | 1.86 % | 1.19 % | 0.33 % | 0.34 % | ✓ |
| nafems-le1-2d | stress in Y at D (SY) | 92.700000 MPa | NAFEMS LE1 (The Standard NAFEMS Benchmarks, TNSB Rev. 3, 1990), target 92.7 MPa as quoted in the Abaqus Benchmarks Manual section 4.2.1, the COMSOL Application Library 'Elliptic Membrane' and Altair OptiStruct verification OS-V 0010 (section numbers from secondary listings) | 9.00 % | 3.91 % | 1.05 % | 1.53 % | ✓ |
| orthotropic-hole-2d | stress at hole edge (SX) | 439.116499 MPa | Lekhnitskii, Anisotropic Plates (1968), infinite orthotropic plate with a circular hole, K = 1 + sqrt(2 (sqrt(E1/E2) - nu12) + E1/G12) = 4.391 (formula and section from memory, to be checked; the plate is 20 hole diameters wide, finite-width effect not known) | 19.23 % | 6.89 % | 3.57 % | 9.27 % | tracked |

## Draft mesh (Tet4): recorded, not gated

The draft mesh is faster and less accurate. Its errors are shown for information only.

| Case | Quantity | Coarse | Medium | Fine | Default |
|---|---|---|---|---|---|
| bar | end stretch (UX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| bar | stress at middle (SX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| bearing-plate | stress across the plate (SX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| cantilever | tip deflection (UZ) | 53.18 % | 21.00 % | 12.48 % | 32.27 % |
| cantilever-stress | bending stress at L/2 (SX) | 71.18 % | 40.91 % | 25.09 % | 39.81 % |
| cook-membrane | right edge midpoint, vertical movement (UY) | 10.73 % | 3.65 % | 1.00 % | 0.20 % |
| elastic-bar | end movement (UX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| gravity-bar | free end sinks (UZ) | 0.12 % | 0.08 % | 0.05 % | 0.03 % |
| gravity-bar | stress at middle (SZ) | 1.68 % | 0.76 % | 0.04 % | 0.23 % |
| gravity-bar | stress near the top (SZ) | 0.66 % | 0.32 % | 0.03 % | 0.21 % |
| hinge-lame | hoop stress at bore (SY) | 18.61 % | 15.40 % | 7.16 % | 2.18 % |
| hinge-lame | outside movement (UX) | 0.36 % | 0.37 % | 0.12 % | 0.12 % |
| hinge-torsion | bore turn (UY) | 8.84 % | 4.12 % | 1.02 % | 2.11 % |
| kirsch | stress at hole edge (SX) | 41.23 % | 24.43 % | 22.10 % | 24.09 % |
| lame | bore growth (UX) | 2.18 % | 1.91 % | 1.10 % | 0.67 % |
| lame | hoop stress at bore (SY) | 10.13 % | 8.43 % | 11.14 % | 1.17 % |
| mh-curved-in-plane | tip deflection, in-plane (UY) | 39.68 % | 15.87 % | 7.61 % | 25.62 % |
| mh-curved-out-of-plane | tip deflection, out-of-plane (UZ) | 71.78 % | 65.62 % | 31.40 % | 69.33 % |
| mh-cylinder-nu-0.49 | bore radial movement (UX) | 26.96 % | 12.95 % | 6.79 % | 2.68 % |
| mh-cylinder-nu-0.499 | bore radial movement (UX) | 62.28 % | 48.59 % | 32.33 % | 19.77 % |
| mh-cylinder-nu-0.4999 | bore radial movement (UX) | 81.69 % | 83.11 % | 73.58 % | 64.84 % |
| mh-straight-extension | tip extension (UX) | 0.18 % | 0.14 % | 0.12 % | 0.12 % |
| mh-straight-in-plane | tip deflection, in-plane (UY) | 45.17 % | 19.19 % | 9.29 % | 9.29 % |
| mh-straight-out-of-plane | tip deflection, out-of-plane (UZ) | 69.36 % | 47.17 % | 38.16 % | 38.16 % |
| mh-straight-twist | tip edge movement from twist (UZ) | 78.63 % | 51.33 % | 45.17 % | 45.17 % |
| nafems-le1 | stress in Y at D (SY) | 33.45 % | 5.40 % | 3.94 % | 6.00 % |
| nafems-le10 | stress in Y at D (SY) | 57.28 % | 15.71 % | 10.07 % | 31.14 % |
| nafems-le3 | displacement in X at A (UX) | 99.84 % | 98.47 % | 89.65 % | 99.96 % |
| nafems-le5 | stress in X at A (SX), lower flange tip | 68.23 % | 59.63 % | 47.34 % | 55.60 % |
| remote-cantilever | bending stress at L/2 (SX) | 70.88 % | 40.92 % | 25.07 % | 39.79 % |
| remote-cantilever | tip deflection (UZ) | 53.67 % | 21.00 % | 12.44 % | 32.31 % |
| sphere | bore growth (UX) | 9.59 % | 3.30 % | 3.20 % | 3.18 % |
| sphere | hoop stress at bore (SY) | 10.63 % | 7.18 % | 2.44 % | 1.34 % |
| torsion | rim movement at the end (UY) | 22.39 % | 18.33 % | 7.44 % | 16.98 % |
| torsion | shear stress at the surface (SYZ) | 41.47 % | 37.46 % | 13.66 % | 27.17 % |
| torsion-remote | rim movement at the end (UY) | 22.24 % | 18.43 % | 7.35 % | 17.10 % |
| torsion-remote | shear stress at the surface (SYZ) | 41.47 % | 37.46 % | 13.66 % | 27.17 % |

## 2D draft mesh (Tri3): recorded, not gated

The draft mesh is faster and less accurate. Its errors are shown for information only.

| Case | Quantity | Coarse | Medium | Fine | Default |
|---|---|---|---|---|---|
| elastic-bar-2d | end movement (UX) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| elastic-rod-axisym | top movement (UZ) | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| kirsch-2d | stress at hole edge (SX) | 40.92 % | 36.61 % | 12.45 % | 14.40 % |
| lame-axisym | bore growth (UX) | 0.83 % | 0.36 % | 0.04 % | 0.02 % |
| lame-axisym | hoop stress at bore (SY) | 12.08 % | 9.06 % | 4.76 % | 2.66 % |
| lame-plane-strain | bore growth (UX) | 3.46 % | 2.09 % | 0.46 % | 0.65 % |
| lame-plane-strain | hoop stress at bore (SY) | 11.99 % | 7.45 % | 4.11 % | 3.39 % |
| nafems-le1-2d | stress in Y at D (SY) | 35.92 % | 22.02 % | 10.44 % | 13.01 % |
| orthotropic-hole-2d | stress at hole edge (SX) | 43.49 % | 23.89 % | 17.57 % | 29.50 % |

## Speed

How long each run took on the machine that ran it. Unknowns are the degrees of freedom of the solve. Peak memory is the most the process used ("n/a" outside Linux).

The last column compares the solve time with the previous nightly run. A solve more than 15 % slower is flagged: cloud machines vary by about ±10 %, so this is a warning, not a failure. A "-" means there is nothing to compare with: no run last night, or the mesh size was changed (the unknowns differ by more than 5 %).

A 1 million-unknown thick plate (NAFEMS LE10) does not fit in 16 GB of memory yet; lower-memory solving is planned for the performance pass (M9).

| Model | Element | Mesh size | Unknowns | Mesh (s) | Solve (s) | Peak memory | Versus last night |
|---|---|---|---|---|---|---|---|
| bracket | Tet10 | coarse | 51456 | 1.28 | 0.69 | 232 MB | +2 % |
| bracket | Tet10 | medium | 475155 | 31.68 | 18.63 | 3775 MB | +5 % |
| bracket | Tet10 | fine | 879156 | 74.76 | 52.32 | 8948 MB | -3 % |
| nafems-le10 | Tet10 | coarse | 48684 | 1.93 | 0.92 | 334 MB | -4 % |
| nafems-le10 | Tet10 | medium | 480372 | 36.31 | 37.99 | 6059 MB | -3 % |

## Draft mesh against high quality

The same quantity at the default mesh size: the draft mesh (Tet4) against the high quality mesh (Tet10). The difference is the draft value relative to the high quality value.

| Case | Quantity | Draft | High quality | Difference |
|---|---|---|---|---|
| bracket | Peak von Mises stress | 0.7 MPa | 1.1 MPa | -34.4 % |

## FieldCraft comparison

How long SimpleSim and FieldCraft (another finite element program, <https://github.com/tangency-labs/fieldcraft>, commit `78e74b97ba11`, fieldcraft-cli 0.11.0) need to reach a given accuracy on the same models. Both use the high quality mesh (Tet10) at four or five element sizes. The time is meshing plus solving, and the time to reach 5 % and 1 % error is found by interpolating between the sizes (straight line on log-log axes). "Not reached" means no size got that close; "at most" means the coarsest size was already inside the target. The last column is FieldCraft's time divided by SimpleSim's: above 1 means SimpleSim is faster. Both ran on the same machine, one after the other. Cloud machines vary by about 10 %, so read this as a trend. Each size is run twice and the faster time of each part is kept. SimpleSim's times are its own mesh and solve timers; FieldCraft is started afresh for each script, so its mesh time is the time of a script that opens the file and meshes, minus one that only opens the file, and its solve time is a script that also defines the model, solves and probes, minus the meshing one (it includes defining the model and a few milliseconds of output). Threads: FieldCraft's solver uses all cores by default (its FIELDCRAFT_THREADS setting is not set here); SimpleSim's solver (faer) also uses all cores; the meshers are each program's own default.

| Model | Quantity | Reference | Error target | SimpleSim | FieldCraft | FieldCraft / SimpleSim |
|---|---|---|---|---|---|---|
| cantilever | tip deflection (UZ), mean of the four tip corners | -1.007650 mm | 5 % | at most 0.05 s | at most 0.18 s | - |
| cantilever | tip deflection (UZ), mean of the four tip corners | -1.007650 mm | 1 % | 0.06 s | 0.71 s | 11.6 x |
| nafems-le10 | stress in Y at D (SY) | -5.380000 MPa | 5 % | at most 0.18 s | at most 1.67 s | - |
| nafems-le10 | stress in Y at D (SY) | -5.380000 MPa | 1 % | at most 0.18 s | not reached | - |
| bracket | top corner displacement (UX) | 0.144665 mm | 5 % | at most 0.48 s | at most 9.66 s | - |
| bracket | top corner displacement (UX) | 0.144665 mm | 1 % | 0.53 s | at most 9.66 s | - |

### How each model was run

- **cantilever**: reference -1.007650 mm (Timoshenko & Goodier, Theory of Elasticity, 3rd ed., beam bending term, plus the shear term with the Cowper (1966) shear coefficient, J. Appl. Mech. 33(2), 335-340). Beam 200 x 20 x 20 mm, steel, one end fixed, 1000 N down on the free end. The reference is the Timoshenko beam value (bending plus shear); a 3D model with a fully clamped root is about 0.7 % stiffer than that formula, so no mesh gets closer than that. Both programs read the mean over the four corner nodes of the free end.
- **nafems-le10**: reference -5.380000 MPa (NAFEMS LE10 (The Standard NAFEMS Benchmarks, TNSB Rev. 3, 1990), target -5.38 MPa as quoted in the Abaqus Benchmarks Manual (LE10, section 4.2.10), the COMSOL Application Library 'Thick Plate' and Altair OptiStruct verification OS-V 0060 (section numbers from secondary listings)). NAFEMS LE10 thick elliptic plate, 1 MPa on the top face, the same supports as the benchmark case (no movement across the two symmetry planes, none in X or Y on the outer face, none in Z on the line where the outer face meets the mid-plane); the part is the same STEP file with its faces split at the mid-plane so that line exists. Reference -5.38 MPa (NAFEMS). Both programs read the stress at the point D, but they get a point stress differently: SimpleSim interpolates the stress field of the element that holds the point, FieldCraft extrapolates the element stresses to the mesh node at the point (probe points are checked to be that node). That alone can make the two disagree by a fraction of a percent at a given mesh. "High quality" for FieldCraft means its default mesh options: second-order (Tet10) elements, quality improvement on, curvature angle 22.5 degrees, geometry tolerance 1e-3 of the part diagonal; only the element size is set. The number of unknowns of every run is in the table of runs.
- **bracket**: reference 0.144665 mm (SimpleSim, Tet10, element size 1 mm (879156 unknowns); not a published value). L-shaped bracket (80 x 40 x 60 mm, fillet and three holes), steel, the underside of the base fixed, 1000 N along X spread over the top end of the upright. Both programs read the X displacement of the top corner (0, 0, 60). The reference is SimpleSim's own Tet10 result at an element size of 1 mm, not a published value: it shows which tool reaches that answer faster, and is biased towards SimpleSim if the two programs would converge to slightly different answers. A displacement is used because the stress at a point is recovered differently by each program.

### Every run

| Model | Program | Element size (mm) | Unknowns | Mesh (s) | Solve (s) | Value | Error |
|---|---|---|---|---|---|---|---|
| cantilever | SimpleSim | 14 | 2166 | 0.04 | 0.02 | -0.996303 | 1.13 % |
| cantilever | SimpleSim | 10 | 2994 | 0.05 | 0.02 | -0.998254 | 0.93 % |
| cantilever | SimpleSim | 7 | 9606 | 0.16 | 0.09 | -0.999134 | 0.85 % |
| cantilever | SimpleSim | 5 | 19794 | 0.40 | 0.24 | -0.999804 | 0.78 % |
| cantilever | SimpleSim | 3.5 | 50172 | 1.51 | 0.85 | -1.000340 | 0.73 % |
| cantilever | FieldCraft | 14 | 1668 | 0.47 | 0.02 | -0.993719 | 1.38 % |
| cantilever | FieldCraft | 10 | 3177 | 0.14 | 0.03 | -0.996664 | 1.09 % |
| cantilever | FieldCraft | 7 | 8517 | 0.74 | 0.14 | -0.999190 | 0.84 % |
| cantilever | FieldCraft | 5 | 19329 | 1.00 | 0.38 | -0.999729 | 0.79 % |
| cantilever | FieldCraft | 3.5 | 54363 | 1.60 | 2.18 | -1.000415 | 0.72 % |
| nafems-le10 | SimpleSim | 700 | 2235 | 0.17 | 0.01 | -5.423898 | 0.82 % |
| nafems-le10 | SimpleSim | 500 | 2844 | 0.29 | 0.02 | -5.427003 | 0.87 % |
| nafems-le10 | SimpleSim | 280 | 6798 | 0.20 | 0.06 | -5.343763 | 0.67 % |
| nafems-le10 | SimpleSim | 200 | 14391 | 0.40 | 0.17 | -5.432687 | 0.98 % |
| nafems-le10 | SimpleSim | 140 | 33585 | 1.07 | 0.52 | -5.334375 | 0.85 % |
| nafems-le10 | FieldCraft | 700 | 4737 | 1.60 | 0.07 | -5.569959 | 3.53 % |
| nafems-le10 | FieldCraft | 500 | 4743 | 1.92 | 0.07 | -5.540445 | 2.98 % |
| nafems-le10 | FieldCraft | 280 | 9675 | 2.72 | 0.18 | -5.679923 | 5.57 % |
| nafems-le10 | FieldCraft | 200 | 15846 | 1.34 | 0.38 | -5.444335 | 1.20 % |
| nafems-le10 | FieldCraft | 140 | 37032 | 1.47 | 1.50 | -5.607020 | 4.22 % |
| bracket | SimpleSim | 12 | 17706 | 0.31 | 0.18 | 0.142926 | 1.20 % |
| bracket | SimpleSim | 8 | 20115 | 0.35 | 0.20 | 0.143348 | 0.91 % |
| bracket | SimpleSim | 5.7 | 27384 | 0.52 | 0.30 | 0.143637 | 0.71 % |
| bracket | SimpleSim | 4 | 37629 | 0.76 | 0.43 | 0.143886 | 0.54 % |
| bracket | SimpleSim | 2.8 | 68358 | 1.78 | 0.97 | 0.144270 | 0.27 % |
| bracket | FieldCraft | 12 | 38025 | 8.94 | 0.84 | 0.144177 | 0.34 % |
| bracket | FieldCraft | 8 | 38367 | 11.66 | 0.81 | 0.144186 | 0.33 % |
| bracket | FieldCraft | 5.7 | 40401 | 13.19 | 0.98 | 0.144273 | 0.27 % |
| bracket | FieldCraft | 4 | 44886 | 9.66 | 1.09 | 0.144366 | 0.21 % |
| bracket | FieldCraft | 2.8 | 76029 | 6.88 | 2.78 | 0.144507 | 0.11 % |

## Runs that did not finish

These runs gave no result, so the values they should have shown are missing ("-").

- mh-twisted-in-plane (Tet10, automatic mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet10, coarse mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet10, fine mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet10, medium mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet4, automatic mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet4, coarse mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet4, fine mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-in-plane (Tet4, medium mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet10, automatic mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet10, coarse mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet10, fine mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet10, medium mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet4, automatic mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet4, coarse mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet4, fine mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has
- mh-twisted-out-of-plane (Tet4, medium mesh): The part could not be meshed: The CAD reader reported a problem: an edge uses node 9, which no element has

