//! Which parts and frames a fixture moves by a given amount that is not zero.
//!
//! The notes that estimate how much too large or too small a movement is go by the work of the loads. That is true for loads
//! only. Where the movement itself is given it does not change, and the forces that it needs are wrong instead. A run always has a
//! load too, and both together have no simple number: the weight of a T of which one end was moved down made the force there change
//! by 22 % with smaller elements, and without it by 12 %. So the notes give no number then.

use simplesim_core::{FixtureKind, Movement, Project, Study, StudyItem};

/// See the text of this file.
pub(crate) struct Given {
    items: Vec<StudyItem>,
    /// It is on something that is joined in another way than by the joints of sheets, so it can move all.
    any: bool,
}

impl Given {
    pub fn of(project: &Project, study: &Study) -> Self {
        let moves = |k: &FixtureKind| {
            let not_zero = |v: &Option<f64>| v.is_some_and(|v| v != 0.0);
            let given = |m: &Movement| matches!(m, Movement::Given { value } if *value != 0.0);
            match k {
                FixtureKind::Displacement { x, y, z, .. } => [x, y, z].into_iter().any(not_zero),
                FixtureKind::Cylindrical {
                    radial,
                    tangential,
                    axial,
                } => [radial, tangential, axial].into_iter().any(given),
                _ => false,
            }
        };
        let cell = project.fixture_cell(study.fixture_cell);
        let fixtures = cell.iter().flat_map(|c| &c.fixtures);
        let mut out = Self {
            items: Vec::new(),
            any: false,
        };
        for f in fixtures.filter(|f| !f.suppressed && moves(&f.kind)) {
            match project.target_item(&f.target) {
                Some(StudyItem::Part(p)) if !project.is_shell(p) => out.any = true,
                Some(item) => out.items.push(item),
                None => out.any = true,
            }
        }
        out.any |= !out.items.is_empty() && !study.assembly.connectors.is_empty();
        out
    }

    /// Whether one of these parts and frames, which are joined, is moved so.
    pub fn moves(&self, joined: impl IntoIterator<Item = StudyItem>) -> bool {
        self.any || joined.into_iter().any(|i| self.items.contains(&i))
    }
}
