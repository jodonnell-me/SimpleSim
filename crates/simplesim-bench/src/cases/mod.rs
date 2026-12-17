//! The benchmark cases. To add one, write a function that returns a [`Case`] in a new
//! file here and list it in [`all`]. Every reference value needs a source (book and page
//! or document section); never edit an expected value or a tolerance to make a case pass.

mod bar;
mod cantilever;
mod kirsch;
mod lame;
mod sphere;
mod torsion;

pub use bar::bar;
pub use cantilever::{cantilever, cantilever_stress};
pub use kirsch::kirsch;
pub use lame::lame;
pub use sphere::{sphere, sphere_stress};
pub use torsion::{torsion, torsion_stress};

use crate::case::Case;

/// Every case, in the order they are run.
pub fn all() -> Vec<Case> {
    vec![
        bar(),
        cantilever(),
        cantilever_stress(),
        lame(),
        kirsch(),
        sphere(),
        sphere_stress(),
        torsion(),
        torsion_stress(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_case_is_well_formed_and_names_are_unique() {
        let cases = all();
        let mut names: Vec<&str> = cases.iter().map(|c| c.name.as_str()).collect();
        for c in &cases {
            assert!(c.check().is_ok(), "{:?}", c.check());
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), cases.len(), "duplicate case names");
    }
}
