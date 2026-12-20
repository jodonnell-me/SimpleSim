//! SimpleSim benchmarks: run known-answer cases through the real app path (project
//! commands, Gmsh meshing, the solver), measure the error, and gate it against the pass
//! bands in docs/BENCHMARKS.md.
//!
//! * [`case`]: the case model (geometry, material, fixtures, loads, measures, sizes).
//! * [`cases`]: the cases themselves (`bar`, `cantilever`; add new ones here).
//! * [`run`]: builds a project from a case and runs it at Tet4/Tet10 and four mesh sizes.
//! * [`sample`]: reads a result at a point from the element shape functions.
//! * [`gate`]: the pass bands.
//! * [`scoreboard`]: the results as Markdown (`docs/SCOREBOARD.md`).
//! * [`speed`]: the speed models (time, unknowns and peak memory) and the draft against
//!   high quality comparison.
//! * [`fieldcraft`]: the nightly FieldCraft time-to-accuracy comparison.
//! * [`stages`]: where the time of one run goes (stage timings).
//! * [`compare`]: every quantity of two reports side by side (same results after a change).
//! * [`cli`]: the `simplesim-bench` command line.

pub mod case;
pub mod cases;
pub mod cli;
pub mod compare;
pub mod fieldcraft;
pub mod gate;
pub mod run;
pub mod sample;
pub mod save;
pub mod scoreboard;
pub mod solverexp;
pub mod speed;
pub mod stages;

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
