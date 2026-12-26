//! The benchmark cases. To add one, write a function that returns a [`Case`] in a new
//! file here and list it in [`all`]. Every reference value needs a source (book and page
//! or document section); never edit an expected value or a tolerance to make a case pass.

mod bar;
mod cantilever;
mod cook;
mod cylindrical;
mod elastic;
mod gravity_bar;
mod hinge;
mod kirsch;
mod kirsch_2d;
mod lame;
mod lame_axisym;
mod lame_plane_strain;
mod linear_pressure;
mod macneal_harder;
mod nafems_le1;
mod nafems_le10;
mod nafems_le1_2d;
mod nafems_le3;
mod nafems_le5;
mod nafems_shells;
mod orthotropic_hole;
mod remote;
mod sphere;
mod spinning_disc;
mod torsion;

pub use bar::bar;
pub use cantilever::{cantilever, cantilever_stress};
pub use cook::cook;
pub use cylindrical::cylindrical_lame;
pub use elastic::{elastic_bar, elastic_bar_2d, elastic_rod_axisym};
pub use gravity_bar::gravity_bar;
pub use hinge::{hinge_lame, hinge_torsion};
pub use kirsch::kirsch;
pub use kirsch_2d::kirsch_2d;
pub use lame::lame;
pub use lame_axisym::lame_axisym;
pub use lame_plane_strain::lame_plane_strain;
pub use linear_pressure::{linear_pressure_bending, linear_pressure_bending_2d};
pub use macneal_harder::{
    macneal_harder_curved_in_plane, macneal_harder_curved_out_of_plane,
    macneal_harder_cylinder_049, macneal_harder_cylinder_0499, macneal_harder_cylinder_04999,
    macneal_harder_extension, macneal_harder_in_plane_shear, macneal_harder_out_of_plane_shear,
    macneal_harder_twist, macneal_harder_twisted_in_plane, macneal_harder_twisted_out_of_plane,
};
pub use nafems_le1::nafems_le1;
pub use nafems_le1_2d::nafems_le1_2d;
pub use nafems_le3::nafems_le3;
pub use nafems_le5::nafems_le5;
pub use nafems_le10::{line_ee, line_support, nafems_le10};
pub use nafems_shells::{nafems_le3_shell, nafems_le5_shell};
pub use orthotropic_hole::orthotropic_hole_2d;
pub use remote::{bearing_plate, remote_cantilever, torsion_remote};
pub use sphere::sphere;
pub use spinning_disc::{spinning_disc_2d, spinning_disc_3d, spinning_disc_axisym};
pub use torsion::torsion;

use crate::case::Case;

/// Every case, in the order they are run.
pub fn all() -> Vec<Case> {
    vec![
        bar(),
        gravity_bar(),
        cantilever(),
        cantilever_stress(),
        nafems_le1(),
        nafems_le10(),
        macneal_harder_extension(),
        macneal_harder_in_plane_shear(),
        macneal_harder_out_of_plane_shear(),
        macneal_harder_twist(),
        macneal_harder_curved_in_plane(),
        macneal_harder_curved_out_of_plane(),
        macneal_harder_twisted_in_plane(),
        macneal_harder_twisted_out_of_plane(),
        macneal_harder_cylinder_049(),
        macneal_harder_cylinder_0499(),
        macneal_harder_cylinder_04999(),
        cook(),
        lame(),
        kirsch(),
        sphere(),
        torsion(),
        nafems_le5(),
        nafems_le3(),
        nafems_le5_shell(),
        nafems_le3_shell(),
        nafems_le1_2d(),
        lame_axisym(),
        lame_plane_strain(),
        kirsch_2d(),
        elastic_bar(),
        elastic_bar_2d(),
        elastic_rod_axisym(),
        hinge_torsion(),
        hinge_lame(),
        cylindrical_lame(),
        torsion_remote(),
        remote_cantilever(),
        bearing_plate(),
        orthotropic_hole_2d(),
        linear_pressure_bending(),
        linear_pressure_bending_2d(),
        spinning_disc_2d(),
        spinning_disc_axisym(),
        spinning_disc_3d(),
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
