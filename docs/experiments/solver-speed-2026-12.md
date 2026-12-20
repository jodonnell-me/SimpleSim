# Solver speed experiment (December 2026)

**Status: measurement only.** Branch `exp/solver-speed`. Nothing here is on `main`. The code
on the branch is behind switches (environment variables, see "How to repeat"); with no switch
set, the solve is the same as on `main`.

## Question

The owner asked how to bring the solve down from about two-thirds of a run to about a quarter.
This page measures four ways to make the equation solve faster, plus one approximate method,
on the bracket speed model (Tet10) at the nightly "medium" and "fine" sizes.

## Short answer

- **No variant gets the solve near a quarter of the run.** The best one (C, single-precision
  factor with double-precision correction) makes the solve 12 % faster at medium and 17 %
  faster at fine, and needs 40 % less memory. Results change only by round-off (about 1e-11).
- Even an instant factorisation would not be enough: our own one-core steps (equation order,
  matrix pattern, element matrices, adding them into K, symbolic analysis, stress recovery)
  take about 5.4 s at medium and 10.2 s at fine. That alone is about two-thirds of a run
  (meshing 2.8 s / 6.6 s). A quarter needs the whole solve under about 0.9 s at medium and
  2.2 s at fine: about 20 times faster than today.
- Other orderings do not help. Our nested dissection already gives the fewest entries in the
  factor: faer's AMD gives 1.7 times more (twice the time), METIS gives 3 % more and is not
  faster.
- The factorisation does not use the 4 cores well: 1 core 19.5 s, 2 cores 17.1 s, 4 cores
  12.4 to 13.4 s (only 1.5 times faster on 4 cores). faer 0.24 runs the dense blocks of each
  supernode in parallel, but not separate branches of the elimination tree at the same time.
  This is where the largest single gain could be, but it is a large piece of work (see
  "What could reach a quarter").

## Variants

- **A. Today.** Our nested dissection (`ordering.rs`), faer 0.24 supernodal Cholesky in
  double precision (f64).
- **B. faer's own ordering.** faer 0.24 offers only approximate minimum degree (AMD; Amestoy,
  Davis & Duff 1996) and "no reordering". Two ways: **B-node**, faer's `amd::order` on our
  node graph (keeps the 3 unknowns of a node together); **B-faer**, faer's
  `SymmetricOrdering::Amd` inside its symbolic factorisation on the whole equation matrix.
- **C. Mixed precision.** Factor K in single precision (f32, faer's generic sparse Cholesky),
  then correct in double precision. Order of A (the best of A and B). Two ways:
  **C-refine**, iterative refinement (x += L⁻ᵀL⁻¹ r, r = f − K x in f64; Wilkinson 1963,
  Higham 2002 "Accuracy and Stability of Numerical Algorithms" ch. 12, to be checked);
  **C-pcg**, conjugate gradients in f64 with the f32 factor as preconditioner (Saad 2003,
  "Iterative Methods for Sparse Linear Systems", algorithm 9.1, to be checked), restarted on
  the true residual. Both stop at a relative residual of 1e-10 (today's check limit,
  `RESIDUAL_LIMIT`, is 1e-6), or when a round no longer halves the residual.
- **D. METIS ordering.** METIS 5 `METIS_NodeND` (the `metis-sys` 0.3.2 crate, vendored C
  source) on the same node graph, in a throwaway project **outside the repository**; the
  node order was written to a file and read by the branch (`SIMPLESIM_EXP_ORDER=file:…`).
  METIS is not a dependency of SimpleSim and was not added.
- **E. (Approximate method, optional.)** Conjugate gradients with a diagonal (Jacobi)
  preconditioner, no factorisation, to a relative residual of 1e-8.

Also tried, no gain: faer's AVX-512 kernels (faer feature `nightly`, builds on stable Rust
1.97): f64 numeric factorisation 12.4 s against 12.4 to 13.4 s, f32 8.9 s against 8.7 to
10.4 s. Larger or smaller supernodes (faer's `relax` setting): default best (13.4 s; larger
supernodes 13.7 and 14.4 s; smaller 15.2 s).

## Machine and method

Cloud machine, 4 cores (Intel Xeon 2.3 GHz, AVX-512), 15 GB memory, no other heavy job.
Release build. Each variant in its own process (so peak memory, VmHWM, is its own). Best of 2
runs (A and D at fine: best of 4, because two runs disagreed by 10 %). Run-to-run noise on this
machine is about ±10 % (meshing alone varied 3.9 to 5.7 s at medium). Bracket of
`simplesim-bench`'s speed models: medium 1.25 mm, 475 155 unknowns (445 248 free equations);
fine 1.0 mm, 879 156 unknowns (833 223 free equations).

"Solve" below is the stage total "solve and stresses" (everything after meshing: order,
assembly, factorisation, substitution, checks, stress recovery). The solve share uses the
meshing times given for today's build (2.8 s medium, 6.6 s fine): share = solve / (meshing +
solve). Meshing measured in these runs was slower (medium 3.9 to 5.7 s, fine 8.2 to 11.7 s);
with those, A's share is about 80 % (medium) and 85 % (fine).

## Results: medium (475 155 unknowns)

| | A today | B-node | B-faer | C-refine | C-pcg | D METIS | E Jacobi-CG |
|---|---:|---:|---:|---:|---:|---:|---:|
| ordering (s) | 2.06 | 0.55 | 2.01 + 2.53 ¹ | 2.06 ² | 2.06 ² | 1.83 ³ | — |
| symbolic factorisation (s) | 0.95 | 1.47 | 2.53 ¹ | 0.98 | 0.99 | 1.00 | — |
| numeric factorisation (s) | 13.36 | 26.81 | 24.61 | 8.74 (f32) | 10.42 (f32) | 14.37 | — |
| solve / refinement (s) | 0.55 | 0.74 | 0.65 | 2.41 (6 rounds) | 1.92 (4 solves) | 0.59 | 169.5 (2 788 iterations) |
| entries in L (millions) | 410.8 | 692.4 | 725.4 | 410.8 | 410.8 | 423.5 | — |
| peak memory (GB) | 3.65 | 5.83 | 6.37 | 2.15 | 2.14 | 3.79 | 0.46 |
| solve, all of it (s) | 19.55 | 32.40 | 32.50 | 17.13 | 17.90 | 20.43 ³ | 174.3 |
| total run measured (s) | 24.8 | 37.5 | 37.1 | 22.2 | 22.2 | 24.5 ³ | 180.6 |
| **solve share of run** | **87 %** | 92 % | 92 % | 86 % | 86 % | 88 % | 98 % |
| final relative residual | 1.11e-12 | 1.14e-12 | 1.16e-12 | 2.76e-12 | 4.66e-12 | 1.17e-12 | 9.7e-9 |
| largest displacement change vs A ⁴ | — | 2.6e-12 | 2.7e-12 | 1.4e-10 | 1.2e-11 | 1.3e-12 | 5.3e-10 |
| von Mises at reference point vs A ⁵ | — | 2.9e-14 | 2.0e-14 | 1.7e-12 | 4.6e-13 | 9.1e-15 | 4.9e-10 |
| largest von Mises change vs A ⁶ | — | 3.4e-13 | 3.7e-13 | 1.9e-11 | 2.7e-12 | 2.7e-13 | 3.2e-9 |

## Results: fine (879 156 unknowns)

B was not run at fine: at medium it already needed 1.7 times the memory of A, which would be
about 15 GB at fine (more than this machine has), and it was twice as slow. E was not run at
fine (9 times slower than A at medium).

| | A today | C-refine | C-pcg | D METIS |
|---|---:|---:|---:|---:|
| ordering (s) | 4.11 | 4.11 ² | 4.11 ² | 3.40 ³ |
| symbolic factorisation (s) | 1.67 | 1.78 | 1.67 | 1.87 |
| numeric factorisation (s) | 33.24 | 25.11 (f32) | 22.85 (f32) | 36.37 |
| solve / refinement (s) | 1.10 | 5.05 (6 rounds) | 3.50 (4 solves) | 1.16 |
| entries in L (millions) | 1 022.0 | 1 022.0 | 1 022.0 | 1 017.2 |
| peak memory (GB) | 8.74 | 4.95 | 4.96 | 8.77 |
| solve, all of it (s) | 44.90 | 41.24 | 37.17 | 47.77 ³ |
| total run measured (s) | 53.3 | 51.9 | 45.7 | 56.3 ³ |
| **solve share of run** | **87 %** | 86 % | 85 % | 88 % |
| final relative residual | 1.55e-12 | 8.5e-11 | 1.40e-11 | 1.64e-12 |
| largest displacement change vs A ⁴ | — | 6.0e-9 | 3.1e-11 | 1.8e-12 |
| von Mises at reference point vs A ⁵ | — | 1.0e-10 | 1.4e-14 | 6.3e-14 |
| largest von Mises change vs A ⁶ | — | 8.2e-10 | 1.4e-11 | 2.9e-13 |

Notes:
1. B-faer: our nested dissection still runs first (2.01 s, used to assemble K), then faer's
   AMD runs inside the symbolic step (2.53 s together).
2. Same nested dissection as A (measured 1.9 to 2.3 s medium, 4.1 to 4.4 s fine; the A
   value is shown).
3. D: METIS's own time (1.83 s medium, 3.40 s fine, measured in the outside project) is
   added to the branch's solve and total, which only read the order from a file.
4. max over nodes of |u − u_A| / max |u_A| (the same mesh in every run, checked node by node).
5. Reference point: the speed bracket has no reference value, so the node of A's largest
   von Mises stress is used (medium node 41 401, fine node 63 296); relative change of the von
   Mises stress there.
6. max over nodes of |vm − vm_A| / max vm_A.

All accuracy changes are round-off: far below anything a user could see (the displayed
values have 3 to 4 digits).

## Where the time of A goes (medium)

| step | s | cores |
|---|---:|---|
| equation order (nested dissection) | 2.06 | 1 |
| matrix pattern | 0.19 | 1 |
| element matrices | 0.33 | 1 |
| add element matrices into K | 1.47 | 1 |
| symbolic factorisation | 0.95 | 1 |
| numeric factorisation | 13.36 | 4 (1.5 times faster than 1 core) |
| forward and back substitution | 0.55 | 4 |
| residual check, stress recovery, reactions | 0.45 | 1 |

The numeric factorisation does about 8.1e11 floating-point operations (Σ c_j² over the
columns of L, Davis 2006, "Direct Methods for Sparse Linear Systems", to be checked): about
41 GFLOP/s on 1 core and 60 to 65 GFLOP/s on 4 cores.

## PR-level benchmarks with C-pcg switched on

`simplesim-bench run --level pr` with `SIMPLESIM_EXP_PRECISION=f32-pcg`, compared with the
same run with no switch (which runs the code of `main`; two such runs are equal to the bit):

- All 17 gates pass in both; same runs, counts, references and bands.
- `simplesim-bench compare`: all 530 numbers differ in the last digits. Of the 198 measured
  values, 69 move by more than 1e-12 (relative), 8 by more than 1e-10, 1 by more than 1e-9,
  none by more than 1e-8. The largest is the MacNeal–Harder straight beam Tet10 coarse tip
  deflection: 10.784999655 → 10.784999669 mm (1.3e-9). Its error against the reference changes
  by 1.2e-9 (0.23127 % → 0.23127 %).
- The numbers `compare` lists with a relative change near 1 are values that are zero up to
  round-off: force balance (for example 3.4e-16 → 5.4e-12) and the errors of exact cases (bar
  Tet4: 4.2e-15 → 4.4e-12). Largest force balance after: 9.7e-12 (limit 1e-3).
- 134 solves. Most need 2 to 4 solves with the f32 factor. Some need more (up to 17): the
  MacNeal–Harder beams (long thin elements) and a few others, where the f32 factor is a poor
  preconditioner (first residual above 1). Those cases have a round-off floor of about 1e-8
  even in today's f64 solve (straight beam Tet10 fine: f64 1.48e-8, C-pcg 1.20e-8).
- A first version without restarts stopped on CG's own running residual while the true
  residual was 1e-8; the restart on the true residual fixes that.

## Risks of mixed precision

- f32 has about 7 digits. The correction rounds slow down as models get larger or worse
  conditioned: C-refine gained a factor of about 1 000 per round at coarse, 40 at medium, 20
  at fine. Plain refinement can fail on bad models (thin parts, very different stiffnesses,
  soft springs); conjugate gradients with the f32 factor is more robust and was faster.
- The f32 factorisation can meet a zero or negative pivot where f64 does not. A product
  version needs a fall-back to the f64 factorisation (costing the time of both).
- Results are no longer equal to the bit with today's; they differ by round-off.

## What could reach a quarter

None of the measured variants, alone or together. Rough sizes of what would be needed:

1. **Factorisation on more cores at once** (tree-level parallelism: factor independent
   branches of the nested-dissection tree at the same time). faer 0.24 does not do this.
   It would mean our own supernodal driver around faer's dense kernels, or a change in faer.
   Perhaps 2 times faster numeric factorisation on 4 cores (not measured). Solve then about
   12 s medium: share still about 80 %.
2. **The one-core steps** (5.4 s medium, 10.2 s fine) would also have to become several
   times faster, which needs more cores for ordering and assembly: the owner chose "no
   multi-core changes" for M9.
3. **An iterative solver with a strong preconditioner** (algebraic multigrid) instead of the
   direct factorisation: much less memory and possibly several times faster on big models,
   but an approximate method (residual about 1e-8 instead of 1e-12, can fail to converge on
   bad models), a large project or a new dependency. The simple version (E) was 9 times
   slower.

A quarter is realistic only with all three, or on a machine with many more cores.

## What each would need from the owner

| variant | gain | new dependency | accuracy trade-off | other |
|---|---|---|---|---|
| B faer AMD | none (2 times slower) | no | no | — |
| C mixed precision (C-pcg) | solve −12 % medium, −17 % fine; memory −40 % | no | round-off only (about 1e-11); results not equal to the bit | needs f64 fall-back |
| D METIS | none (ordering 0.2 to 0.7 s faster, factorisation not faster) | yes (METIS, C; Apache-2.0 licence, which fits GPL-3 but not GPL-2-only, so SimpleSim would ship as GPL-3; to be checked) | no | — |
| E Jacobi-CG | none (9 times slower) | no | yes (approximate) | memory −87 % |
| tree-parallel factorisation | perhaps 2 times on the factorisation (not measured) | no (or a faer change) | no | multi-core change (owner decision) |
| multigrid iterative solver | unknown, possibly large on big models | probably | yes (approximate) | large project |

## How to repeat

Branch `exp/solver-speed`, release build of `simplesim-bench`.

- `simplesim-bench solver-exp bracket 1 out.bin` runs the medium bracket (index 2: fine),
  prints the stage table, `EXP` lines (order, entries in L, operations, residual history) and
  writes nodes, displacements and von Mises to `out.bin`.
- `simplesim-bench solver-exp-diff a.bin b.bin` gives the three accuracy numbers.
- Switches: `SIMPLESIM_EXP_ORDER=nd|amd-node|faer-amd|file:PATH`,
  `SIMPLESIM_EXP_PRECISION=f64|f32-refine|f32-pcg|pcg-jacobi`, `SIMPLESIM_EXP_TARGET`
  (default 1e-10), `SIMPLESIM_EXP_RELAX` (faer supernode relaxation),
  `SIMPLESIM_EXP_DUMP_GRAPH=PATH` (node graph in METIS format, for D).
