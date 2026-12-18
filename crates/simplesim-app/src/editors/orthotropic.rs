//! The orthotropic part of the material editor (`docs/UI.md`, "M6": Materials tab → New →
//! Orthotropic). An orthotropic material has a different stiffness in three directions
//! (wood: along the grain, across it, through the growth rings; a 3D-printed part: along
//! the print path, across it, up through the layers). Values are typed in display units
//! and turned into an [`Orthotropic`] (MPa) by [`OrthoDraft::to_orthotropic`].

use egui::{RichText, TextEdit, Ui};
use simplesim_core::orthotropic::orthotropic_problems;
use simplesim_core::{DisplayUnits, Orthotropic, Quantity};

/// One typed value: its label, a short plain hint, and the kind of number.
pub struct Field {
    /// The label, e.g. "E1".
    pub label: &'static str,
    /// What it means, in plain English.
    pub hint: &'static str,
    /// True for a stiffness (shown with the stress unit); false for a Poisson's ratio.
    pub is_stiffness: bool,
}

/// The nine fields, in the order of [`OrthoDraft::values`].
pub const FIELDS: [Field; 9] = [
    Field {
        label: "E1",
        hint: "Stiffness along direction 1 (along the grain, or along the print path).",
        is_stiffness: true,
    },
    Field {
        label: "E2",
        hint: "Stiffness along direction 2 (across the grain, or across the print path).",
        is_stiffness: true,
    },
    Field {
        label: "E3",
        hint: "Stiffness along direction 3 (through the growth rings, or up through the layers).",
        is_stiffness: true,
    },
    Field {
        label: "G12",
        hint: "Shear stiffness in the 1-2 plane (sliding of direction 1 along direction 2).",
        is_stiffness: true,
    },
    Field {
        label: "G13",
        hint: "Shear stiffness in the 1-3 plane (sliding of direction 1 along direction 3).",
        is_stiffness: true,
    },
    Field {
        label: "G23",
        hint: "Shear stiffness in the 2-3 plane (sliding of direction 2 along direction 3).",
        is_stiffness: true,
    },
    Field {
        label: "ν12",
        hint: "How much the part gets thinner in direction 2 when pulled in direction 1.",
        is_stiffness: false,
    },
    Field {
        label: "ν13",
        hint: "How much the part gets thinner in direction 3 when pulled in direction 1.",
        is_stiffness: false,
    },
    Field {
        label: "ν23",
        hint: "How much the part gets thinner in direction 3 when pulled in direction 2.",
        is_stiffness: false,
    },
];

/// The nine values as typed, in display units: E1, E2, E3, G12, G13, G23, ν12, ν13, ν23.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrthoDraft {
    /// The typed texts, in the order of [`FIELDS`].
    pub values: [String; 9],
}

impl OrthoDraft {
    /// The draft that shows `o` in `units`.
    pub fn from_orthotropic(o: &Orthotropic, units: DisplayUnits) -> Self {
        let s = |v: f64| crate::editors::fixture_kinds::tidy(units.to_display(Quantity::Stress, v));
        let n = crate::editors::fixture_kinds::tidy;
        Self {
            values: [
                s(o.e1),
                s(o.e2),
                s(o.e3),
                s(o.g12),
                s(o.g13),
                s(o.g23),
                n(o.nu12),
                n(o.nu13),
                n(o.nu23),
            ],
        }
    }

    /// The values in internal units (MPa), or every problem in plain English (a value that
    /// is not a number, a modulus that is not above zero, Poisson's ratios that are not
    /// possible together).
    pub fn to_orthotropic(
        &self,
        units: DisplayUnits,
        name: &str,
    ) -> Result<Orthotropic, Vec<String>> {
        let mut errors = Vec::new();
        let mut v = [0.0_f64; 9];
        for ((slot, text), field) in v.iter_mut().zip(&self.values).zip(&FIELDS) {
            match text.trim().parse::<f64>() {
                Ok(x) if x.is_finite() => {
                    *slot = if field.is_stiffness {
                        units.from_display(Quantity::Stress, x)
                    } else {
                        x
                    };
                }
                _ => errors.push(format!("{} must be a number.", field.label)),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let o = Orthotropic {
            e1: v[0],
            e2: v[1],
            e3: v[2],
            g12: v[3],
            g13: v[4],
            g23: v[5],
            nu12: v[6],
            nu13: v[7],
            nu23: v[8],
        };
        let problems = orthotropic_problems(name, &o);
        if problems.is_empty() {
            Ok(o)
        } else {
            Err(problems)
        }
    }
}

/// Draws the nine fields with a short hint under each, in two blocks (stiffness, ratios).
pub fn draw(ui: &mut Ui, draft: &mut OrthoDraft, units: DisplayUnits) {
    let stress = units.unit_label(Quantity::Stress);
    ui.label(RichText::new("Different in each direction").strong());
    ui.label(
        RichText::new(
            "Direction 1 is along the grain or print path, direction 2 is across it, and \
             direction 3 goes through the rings or the layers. You choose which way they \
             point for each study, in its material direction.",
        )
        .weak(),
    );
    for (text, field) in draft.values.iter_mut().zip(&FIELDS) {
        let label = if field.is_stiffness {
            format!("{} ({stress})", field.label)
        } else {
            field.label.to_owned()
        };
        ui.horizontal(|ui| {
            ui.add_sized([96.0, 18.0], egui::Label::new(label))
                .on_hover_text(field.hint);
            ui.vertical(|ui| {
                ui.add(TextEdit::singleline(text).desired_width(200.0))
                    .on_hover_text(field.hint);
                ui.label(RichText::new(field.hint).weak().small());
            });
        });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn wood() -> Orthotropic {
        // Round numbers for the arithmetic; not a real species.
        Orthotropic {
            e1: 12000.0,
            e2: 800.0,
            e3: 600.0,
            g12: 700.0,
            g13: 650.0,
            g23: 80.0,
            nu12: 0.37,
            nu13: 0.4,
            nu23: 0.45,
        }
    }

    #[test]
    fn values_round_trip_through_display_units() {
        for units in [DisplayUnits::MmNMpa, DisplayUnits::Si, DisplayUnits::Ips] {
            let draft = OrthoDraft::from_orthotropic(&wood(), units);
            let back = draft.to_orthotropic(units, "wood").unwrap();
            let w = wood();
            assert!((back.e1 - w.e1).abs() < 1e-6 * w.e1, "{units:?}");
            assert!((back.g23 - w.g23).abs() < 1e-6 * w.g23, "{units:?}");
            assert_eq!((back.nu12, back.nu13, back.nu23), (0.37, 0.4, 0.45));
        }
    }

    #[test]
    fn a_stiffness_typed_in_psi_is_stored_in_mpa() {
        let mut draft = OrthoDraft::from_orthotropic(&wood(), DisplayUnits::Ips);
        draft.values[0] = "1000000".into(); // 1 Mpsi = 6894.757... MPa
        let o = draft.to_orthotropic(DisplayUnits::Ips, "x").unwrap();
        assert!((o.e1 - 6894.757293168).abs() < 1e-3, "{}", o.e1);
    }

    #[test]
    fn bad_values_give_plain_messages() {
        let mut draft = OrthoDraft::from_orthotropic(&wood(), DisplayUnits::MmNMpa);
        draft.values[1] = "abc".into();
        let e = draft.to_orthotropic(DisplayUnits::MmNMpa, "w").unwrap_err();
        assert_eq!(e, vec!["E2 must be a number.".to_owned()]);
        draft.values[1] = "-5".into();
        let e = draft.to_orthotropic(DisplayUnits::MmNMpa, "w").unwrap_err();
        assert!(e[0].contains("must be above zero"), "{e:?}");
        // Poisson's ratios that cannot happen together.
        let mut draft = OrthoDraft::from_orthotropic(&wood(), DisplayUnits::MmNMpa);
        // ν12 = 5 with E2/E1 = 1/15 gives 5 x sqrt(1/15) = 1.29, above 1: not possible.
        draft.values[6] = "5".into();
        let e = draft.to_orthotropic(DisplayUnits::MmNMpa, "w").unwrap_err();
        assert!(e[0].contains("not possible"), "{e:?}");
    }
}
