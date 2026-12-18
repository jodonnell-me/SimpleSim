//! Numbers with units. Every number that crosses the MCP edge carries its unit
//! (`{"value": 50, "unit": "mm"}`); inside SimpleSim everything is mm, N, MPa, t, s.

use serde_json::{Value, json};
use simplesim_core::{DisplayUnits, Quantity, Vec3};

/// Size of one `unit` in internal units, or `None` if the unit is not known for `q`.
fn factor(q: Quantity, unit: &str) -> Option<f64> {
    let ips = DisplayUnits::Ips;
    let si = DisplayUnits::Si;
    let unit = unit.trim();
    Some(match (q, unit) {
        (Quantity::Length, "mm") => 1.0,
        (Quantity::Length, "cm") => 10.0,
        (Quantity::Length, "m") => si.from_display(q, 1.0),
        (Quantity::Length, "in") => ips.from_display(q, 1.0),
        (Quantity::Force, "N") => 1.0,
        (Quantity::Force, "kN") => 1000.0,
        (Quantity::Force, "lbf") => ips.from_display(q, 1.0),
        (Quantity::Stress, "MPa") => 1.0,
        (Quantity::Stress, "GPa") => 1000.0,
        (Quantity::Stress, "kPa") => 1e-3,
        (Quantity::Stress, "Pa") => si.from_display(q, 1.0),
        (Quantity::Stress, "psi") => ips.from_display(q, 1.0),
        (Quantity::Stress, "ksi") => 1000.0 * ips.from_display(q, 1.0),
        (Quantity::Density, "t/mm3" | "t/mm\u{b3}") => 1.0,
        (Quantity::Density, "kg/m3" | "kg/m\u{b3}") => si.from_display(q, 1.0),
        (Quantity::Density, "lb/in3" | "lb/in\u{b3}") => ips.from_display(q, 1.0),
        (Quantity::Acceleration, "mm/s2" | "mm/s\u{b2}") => 1.0,
        (Quantity::Acceleration, "m/s2" | "m/s\u{b2}") => si.from_display(q, 1.0),
        (Quantity::Acceleration, "in/s2" | "in/s\u{b2}") => ips.from_display(q, 1.0),
        (Quantity::Acceleration, "g") => simplesim_core::STANDARD_GRAVITY.z.abs(),
        (Quantity::Moment, "N*mm" | "N\u{b7}mm" | "Nmm") => 1.0,
        (Quantity::Moment, "N*m" | "N\u{b7}m" | "Nm") => si.from_display(q, 1.0),
        (Quantity::Moment, "lbf*in" | "lbf\u{b7}in") => ips.from_display(q, 1.0),
        (Quantity::Mass, "t") => 1.0,
        (Quantity::Mass, "kg") => si.from_display(q, 1.0),
        (Quantity::Mass, "g") => 1e-3 * si.from_display(q, 1.0),
        (Quantity::Mass, "lb") => ips.from_display(q, 1.0),
        _ => return None,
    })
}

/// The units accepted for `q`, for error messages.
fn accepted(q: Quantity) -> &'static str {
    match q {
        Quantity::Length => "mm, cm, m, in",
        Quantity::Force => "N, kN, lbf",
        Quantity::Stress => "Pa, kPa, MPa, GPa, psi, ksi",
        Quantity::Density => "t/mm3, kg/m3, lb/in3",
        Quantity::Acceleration => "mm/s2, m/s2, in/s2, g",
        Quantity::Moment => "N*mm, N*m, lbf*in",
        Quantity::Mass => "kg, g, t, lb",
        _ => "no unit is accepted",
    }
}

/// Reads `{"value": n, "unit": "mm"}` and returns the value in internal units.
/// `what` names the number in error messages ("the force").
pub(crate) fn quantity(v: &Value, q: Quantity, what: &str) -> Result<f64, String> {
    let example = format!(
        "Give {what} like {{\"value\": 1, \"unit\": \"{}\"}}",
        accepted(q).split(',').next().unwrap_or("mm")
    );
    let obj = v.as_object().ok_or_else(|| format!("{example}."))?;
    let value = obj
        .get("value")
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("{example}: the \"value\" is missing or is not a number."))?;
    let unit = obj
        .get("unit")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{example}: the \"unit\" is missing."))?;
    finite(value, what)?;
    let f = factor(q, unit).ok_or_else(|| {
        format!(
            "The unit '{unit}' does not fit {what}. Use one of: {}.",
            accepted(q)
        )
    })?;
    Ok(value * f)
}

/// Reads `{"x": 0, "y": 0, "z": -500, "unit": "N"}` (missing components are 0) and
/// returns the vector in internal units.
pub(crate) fn vector(v: &Value, q: Quantity, what: &str) -> Result<Vec3, String> {
    let example = format!(
        "Give {what} like {{\"x\": 0, \"y\": 0, \"z\": 1, \"unit\": \"{}\"}}",
        accepted(q).split(',').next().unwrap_or("mm")
    );
    let obj = v.as_object().ok_or_else(|| format!("{example}."))?;
    let unit = obj
        .get("unit")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{example}: the \"unit\" is missing."))?;
    let f = factor(q, unit).ok_or_else(|| {
        format!(
            "The unit '{unit}' does not fit {what}. Use one of: {}.",
            accepted(q)
        )
    })?;
    let part = |key: &str| -> Result<f64, String> {
        match obj.get(key) {
            None => Ok(0.0),
            Some(n) => {
                let n = n
                    .as_f64()
                    .ok_or_else(|| format!("{example}: \"{key}\" is not a number."))?;
                finite(n, what)?;
                Ok(n * f)
            }
        }
    };
    Ok(Vec3 {
        x: part("x")?,
        y: part("y")?,
        z: part("z")?,
    })
}

fn finite(value: f64, what: &str) -> Result<(), String> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(format!("The value of {what} is not a finite number."))
    }
}

/// An internal value shown as `{"value": n, "unit": "..."}` in the project's display units.
pub(crate) fn shown(units: DisplayUnits, q: Quantity, internal: f64) -> Value {
    json!({
        "value": units.to_display(q, internal),
        "unit": units.unit_label(q),
    })
}

/// A point or vector shown as `{"x", "y", "z", "unit"}` in display units.
pub(crate) fn shown_vec(units: DisplayUnits, q: Quantity, v: [f64; 3]) -> Value {
    json!({
        "x": units.to_display(q, v[0]),
        "y": units.to_display(q, v[1]),
        "z": units.to_display(q, v[2]),
        "unit": units.unit_label(q),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn converts_to_internal_units() {
        let len = |v: Value| quantity(&v, Quantity::Length, "the length").unwrap();
        assert_eq!(len(json!({"value": 50, "unit": "mm"})), 50.0);
        assert_eq!(len(json!({"value": 2, "unit": "in"})), 50.8);
        assert_eq!(len(json!({"value": 0.5, "unit": "m"})), 500.0);
        let stress = quantity(&json!({"value": 200, "unit": "GPa"}), Quantity::Stress, "E");
        assert_eq!(stress.unwrap(), 200_000.0);
        let v = vector(
            &json!({"x": 0, "z": -2, "unit": "kN"}),
            Quantity::Force,
            "the force",
        )
        .unwrap();
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, -2000.0));
        let moment = quantity(&json!({"value": 3, "unit": "N*m"}), Quantity::Moment, "M");
        assert_eq!(moment.unwrap(), 3000.0);
        let mass = quantity(&json!({"value": 2, "unit": "kg"}), Quantity::Mass, "m");
        assert_eq!(mass.unwrap(), 2e-3);
    }

    #[test]
    fn bad_numbers_give_plain_messages() {
        let bad = |v: Value| quantity(&v, Quantity::Length, "the size").unwrap_err();
        assert!(bad(json!(5)).contains("the size"));
        assert!(bad(json!({"value": 5})).contains("unit"));
        assert!(bad(json!({"value": "x", "unit": "mm"})).contains("not a number"));
        assert!(bad(json!({"value": 5, "unit": "N"})).contains("does not fit"));
    }
}
