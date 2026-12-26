//! The Hot spots list of a run with shells or beams: found over the corners that are drawn,
//! so that a side of a sheet or a place between the ends of a beam is in it.

use simplesim_core::hot_spots::{Extreme, HotSpot, default_separation};
use simplesim_core::run::RunResults;
use simplesim_core::{BeamId, DisplayUnits, FrameId, Quantity};

use super::component::ComponentPlot;
use super::hot_spots::Row;
use super::plots::{self, Plot};
use super::thin_draw::{Drawn, DrawnOn};

/// Where a drawn node is, in plain English.
fn place(results: &RunResults, on: DrawnOn, units: DisplayUnits) -> String {
    let thin = results.thin.as_deref();
    let name = |item| {
        thin.and_then(|t| t.item(item))
            .map_or_else(String::new, |i| i.name.clone())
    };
    match on {
        DrawnOn::Sheet(part, face) => {
            let part = name(simplesim_core::StudyItem::Part(part));
            format!("on face {} of '{part}'", face.0)
        }
        DrawnOn::Beam(frame, beam, at) => beam_place(results, frame, beam, at, units),
        DrawnOn::Mesh => "on the solid".to_string(),
    }
}

/// "on beam 3 of 'Frame 1', 150 mm from end a".
fn beam_place(
    results: &RunResults,
    frame: FrameId,
    beam: BeamId,
    at: f64,
    units: DisplayUnits,
) -> String {
    let name = (results.thin.as_deref())
        .and_then(|t| t.item(simplesim_core::StudyItem::Frame(frame)))
        .map_or_else(String::new, |i| i.name.clone());
    format!(
        "on beam {} of '{name}', {} from end a",
        beam.0,
        units.value_text(Quantity::Length, at)
    )
}

/// Up to `count` spots of the drawing from the `extreme` end, kept apart as for solids.
pub(super) fn list(
    results: &RunResults,
    drawn: &Drawn,
    plot: Plot,
    component: Option<&ComponentPlot>,
    count: usize,
    extreme: Extreme,
) -> Result<Vec<Row>, String> {
    let values = &drawn.data.values;
    let nodes = &drawn.view.mesh.nodes;
    let apart = default_separation(&results.mesh);
    let mut order: Vec<usize> = (0..values.len().min(nodes.len()))
        .filter(|&i| values[i].is_finite())
        .collect();
    order.sort_by(|&a, &b| {
        let by = match extreme {
            Extreme::Largest => values[b].total_cmp(&values[a]),
            Extreme::Smallest => values[a].total_cmp(&values[b]),
        };
        by.then(a.cmp(&b))
    });
    let mut taken: Vec<usize> = Vec::new();
    for i in order {
        let p = nodes[i];
        let far = |&j: &usize| {
            let q = nodes[j];
            (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>() >= apart * apart
        };
        if taken.iter().all(far) {
            taken.push(i);
            if taken.len() == count {
                break;
            }
        }
    }
    let text = |v: f64| match (plot, component) {
        (Plot::Component, Some(c)) => super::component::value_text(c, v),
        _ => plots::value_text(plot, v),
    };
    Ok((taken.into_iter().enumerate())
        .map(|(rank, node)| {
            let on = drawn.on.get(node).copied().unwrap_or(DrawnOn::Mesh);
            Row {
                rank: rank + 1,
                value: text(values[node]),
                place: place(results, on, drawn.units),
                spot: HotSpot {
                    node,
                    point: drawn.true_place(node).unwrap_or(nodes[node]),
                    value: values[node],
                    part: None,
                    face: None,
                    edge: None,
                    distance_to_boundary: 0.0,
                },
            }
        })
        .collect())
}
