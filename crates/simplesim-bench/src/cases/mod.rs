//! The benchmark cases. To add one, write a function that returns a [`Case`] in a new
//! file here and list it in [`all`]. Every reference value needs a source (book and page
//! or document section); never edit an expected value or a tolerance to make a case pass.

mod bar;
mod cantilever;
mod nafems_le1;
mod nafems_le10;
mod nafems_le3;
mod nafems_le5;

pub use bar::bar;
pub use cantilever::{cantilever, cantilever_stress};
pub use nafems_le1::nafems_le1;
pub use nafems_le3::nafems_le3;
pub use nafems_le5::nafems_le5;
pub use nafems_le10::nafems_le10;

use crate::case::Case;

/// Every case, in the order they are run.
pub fn all() -> Vec<Case> {
    vec![
        bar(),
        cantilever(),
        cantilever_stress(),
        nafems_le1(),
        nafems_le10(),
        nafems_le5(),
        nafems_le3(),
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
