//! Export of results to files other programs can read: VTU (ParaView), CSV (spreadsheets)
//! and PNG (pictures).
//!
//! An export does not change the project, so it is not a [`crate::Command`] (like Measure).
//! The app and the command line call the same functions.
//!
//! * VTU is written in the internal units (mm, MPa) and says so in the field names, for
//!   example "Displacement (mm)". ASCII, VTK file version 1.0 (ParaView 5.x reads it).
//! * CSV is written in the project's display units, with the unit in each column title.
//! * Numbers are written with `{:e}`, which is the shortest text that reads back as the
//!   same `f64`, so a file holds exactly the values in [`RunResults`].
//! * [`png_bytes`] writes a PNG without any library: each row gets the PNG filter that
//!   suits it best, and the data is compressed with [`crate::deflate`].

use std::fmt::Write as _;
use std::path::Path;

use crate::run::{FeMesh, RunResults};
use crate::stress::FosCriterion;
use crate::units::{DisplayUnits, Quantity};

/// VTK cell type of a straight line with two nodes.
pub const VTK_LINE: u8 = 3;
/// VTK cell type of a 4-node tetrahedron (`VTK_TETRA`).
pub const VTK_TETRA: u8 = 10;
/// VTK cell type of a 10-node tetrahedron (`VTK_QUADRATIC_TETRA`).
pub const VTK_QUADRATIC_TETRA: u8 = 24;

/// VTK cell type of a 3-node triangle (`VTK_TRIANGLE`).
pub const VTK_TRIANGLE: u8 = 5;
/// VTK cell type of a 6-node triangle (`VTK_QUADRATIC_TRIANGLE`).
pub const VTK_QUADRATIC_TRIANGLE: u8 = 22;

/// What a VTU file holds for a factor of safety with no limit (zero stress). `inf` is not
/// written because the VTK ASCII reader may not parse it.
pub const VTU_NO_LIMIT: f64 = 1e300;

/// Why an export failed. The text is plain English.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The file could not be written.
    #[error("The file could not be written: {0}")]
    Io(String),
    /// The results do not fit together (for example fewer stress values than nodes).
    #[error("The results cannot be exported: {0}")]
    Inconsistent(String),
}

/// One cell of the exported mesh: VTK cell type and node numbers in VTK order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VtkCell {
    /// VTK cell type number.
    pub kind: u8,
    /// Node numbers in VTK order.
    pub nodes: Vec<usize>,
}

/// The cells of a mesh in VTK order. Tet4 gives type 10 with the four corners. Tet10 gives
/// type 24 with the four corners and then the mid-edge nodes: SimpleSim stores them in the
/// same order as VTK (`TET_EDGES`: 01, 12, 02, 03, 13, 23), so no reordering is needed.
///
/// 2D meshes give triangles: Tri3 is type 5, Tri6 is type 22 (see `triangle_cells`). So do
/// shells, after the solids, and then come beams as lines (type 3).
pub fn vtk_cells(mesh: &FeMesh) -> Vec<VtkCell> {
    if mesh.is_2d() {
        return triangle_cells(mesh);
    }
    let quadratic = mesh.is_quadratic();
    let solids = mesh.tets.iter().enumerate().map(|(i, corners)| {
        let mut nodes = corners.to_vec();
        if quadratic && let Some(mid) = mesh.mid.get(i) {
            nodes.extend_from_slice(mid);
        }
        VtkCell {
            kind: if quadratic {
                VTK_QUADRATIC_TETRA
            } else {
                VTK_TETRA
            },
            nodes,
        }
    });
    // Shells: VTK 5 and 22 with the nodes as in 2D. Beams: straight lines, VTK 3.
    let shells = (0..mesh.shells.tris.len()).map(|e| {
        let nodes = mesh.shells.nodes_of(e);
        let kind = match nodes.len() {
            6 => VTK_QUADRATIC_TRIANGLE,
            _ => VTK_TRIANGLE,
        };
        VtkCell { kind, nodes }
    });
    let beams = (mesh.beams.elements.iter()).map(|e| VtkCell {
        kind: VTK_LINE,
        nodes: e.to_vec(),
    });
    solids.chain(shells).chain(beams).collect()
}

/// 2D meshes: Tri3 is VTK 5; Tri6 is VTK 22 with the mid-edge nodes of edges (0,1), (1,2),
/// (2,0), which is how `FeMesh::tri_mid` stores them.
fn triangle_cells(mesh: &FeMesh) -> Vec<VtkCell> {
    let quadratic = mesh.is_quadratic();
    mesh.tris
        .iter()
        .enumerate()
        .map(|(i, corners)| {
            let mut nodes = corners.to_vec();
            if quadratic && let Some(mid) = mesh.tri_mid.get(i) {
                nodes.extend_from_slice(mid);
            }
            VtkCell {
                kind: if quadratic {
                    VTK_QUADRATIC_TRIANGLE
                } else {
                    VTK_TRIANGLE
                },
                nodes,
            }
        })
        .collect()
}

fn check(results: &RunResults) -> Result<(), ExportError> {
    let n = results.mesh.nodes.len();
    let bad = |what: &str, len: usize| {
        Err(ExportError::Inconsistent(format!(
            "there are {n} nodes but {len} {what} values"
        )))
    };
    if results.displacement.len() != n {
        return bad("displacement", results.displacement.len());
    }
    if results.stress.len() != n {
        return bad("stress", results.stress.len());
    }
    if results.von_mises.len() != n {
        return bad("von Mises", results.von_mises.len());
    }
    if results.strain.len() != n {
        return bad("strain", results.strain.len());
    }
    Ok(())
}

fn num(text: &mut String, value: f64) {
    let _ = write!(text, "{value:e}");
}

fn data_array(
    text: &mut String,
    name: &str,
    components: usize,
    rows: impl Iterator<Item = Vec<f64>>,
) {
    let _ = writeln!(
        text,
        "<DataArray type=\"Float64\" Name=\"{name}\" NumberOfComponents=\"{components}\" format=\"ascii\">"
    );
    for row in rows {
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            num(text, *v);
        }
        text.push('\n');
    }
    text.push_str("</DataArray>\n");
}

/// The text of a VTU file (VTK XML UnstructuredGrid, ASCII) for the results.
///
/// Point data: "Displacement (mm)" (vector), "Displacement magnitude (mm)",
/// "Stress (MPa)" (6 components: xx, yy, zz, xy, yz, xz), "Von Mises stress (MPa)",
/// "Strain" (6 components: xx, yy, zz and the engineering shear strains xy, yz, xz),
/// "Equivalent strain" ([`crate::strain::equivalent_strain`]) and,
/// when the material has the strengths `criterion` needs, "Factor of safety (<criterion>)",
/// for example "Factor of safety (Tresca)" (see [`fos_title`]). A material that lacks a
/// strength the criterion needs gets no factor-of-safety array. Where the stress does not
/// count towards failure the factor of safety has no limit; the VTU shows it as
/// [`VTU_NO_LIMIT`] (`1e300`), because some readers cannot parse `inf`. A mesh of several
/// parts also has "Part (number in the study)", 1 for the first part.
///
/// # Errors
/// [`ExportError::Inconsistent`] when the per-node lists do not match the node count.
pub fn vtu_string(results: &RunResults, criterion: FosCriterion) -> Result<String, ExportError> {
    check(results)?;
    let mesh = &results.mesh;
    let cells = vtk_cells(mesh);
    let mut t = String::new();
    t.push_str("<?xml version=\"1.0\"?>\n");
    t.push_str("<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" byte_order=\"LittleEndian\">\n");
    t.push_str("<UnstructuredGrid>\n");
    let _ = writeln!(
        t,
        "<Piece NumberOfPoints=\"{}\" NumberOfCells=\"{}\">",
        mesh.nodes.len(),
        cells.len()
    );
    t.push_str("<PointData>\n");
    // With several parts: which part each node is of (they can stand at the same place).
    if mesh.parts.len() > 1 {
        data_array(
            &mut t,
            "Part (number in the study)",
            1,
            (0..mesh.nodes.len()).map(|n| {
                let part = mesh.parts.iter().position(|p| p.nodes.contains(&n));
                vec![part.map_or(0.0, |i| (i + 1) as f64)]
            }),
        );
    }
    data_array(
        &mut t,
        "Displacement (mm)",
        3,
        results.displacement.iter().map(|u| u.to_vec()),
    );
    data_array(
        &mut t,
        "Displacement magnitude (mm)",
        1,
        results
            .displacement_magnitude()
            .into_iter()
            .map(|v| vec![v]),
    );
    data_array(
        &mut t,
        "Stress (MPa)",
        6,
        results.stress.iter().map(|s| s.to_vec()),
    );
    data_array(
        &mut t,
        "Von Mises stress (MPa)",
        1,
        results.von_mises.iter().map(|&v| vec![v]),
    );
    data_array(
        &mut t,
        "Strain",
        6,
        results.strain.iter().map(|e| e.to_vec()),
    );
    data_array(
        &mut t,
        "Equivalent strain",
        1,
        results.equivalent_strain().into_iter().map(|v| vec![v]),
    );
    // A missing strength leaves the field out; `fos_left_out_note` tells the user.
    if let Ok(fos) = results.factor_of_safety_by(criterion) {
        data_array(
            &mut t,
            &fos_title(criterion),
            1,
            fos.into_iter()
                .map(|v| vec![if v.is_finite() { v } else { VTU_NO_LIMIT }]),
        );
    }
    t.push_str("</PointData>\n");
    t.push_str("<Points>\n");
    data_array(
        &mut t,
        "Points (mm)",
        3,
        mesh.nodes.iter().map(|p| p.to_vec()),
    );
    t.push_str("</Points>\n");
    t.push_str("<Cells>\n");
    t.push_str("<DataArray type=\"Int64\" Name=\"connectivity\" format=\"ascii\">\n");
    for cell in &cells {
        let line: Vec<String> = cell.nodes.iter().map(|n| n.to_string()).collect();
        t.push_str(&line.join(" "));
        t.push('\n');
    }
    t.push_str("</DataArray>\n");
    t.push_str("<DataArray type=\"Int64\" Name=\"offsets\" format=\"ascii\">\n");
    let mut offset = 0usize;
    for cell in &cells {
        offset += cell.nodes.len();
        let _ = writeln!(t, "{offset}");
    }
    t.push_str("</DataArray>\n");
    t.push_str("<DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">\n");
    for cell in &cells {
        let _ = writeln!(t, "{}", cell.kind);
    }
    t.push_str("</DataArray>\n");
    t.push_str("</Cells>\n");
    t.push_str("</Piece>\n</UnstructuredGrid>\n</VTKFile>\n");
    Ok(t)
}

/// The name of the factor-of-safety field or column: "Factor of safety (von Mises)",
/// "Factor of safety (Tresca)", and so on, so a file says which criterion made it.
pub fn fos_title(criterion: FosCriterion) -> String {
    format!("Factor of safety ({})", criterion.short_name())
}

/// A plain-English note when the factor of safety by `criterion` cannot go into an export
/// because the material lacks a strength the criterion needs, otherwise `None`. The VTU
/// file then has no factor-of-safety field and the CSV column is empty; callers show the
/// note next to "Saved" so the omission is never silent.
pub fn fos_left_out_note(results: &RunResults, criterion: FosCriterion) -> Option<String> {
    match results.factor_of_safety_by(criterion) {
        Ok(_) => None,
        Err(missing) => Some(format!(
            "The factor of safety by {} was left out: the material has no {}.",
            criterion.short_name(),
            missing.missing.join(" and no ")
        )),
    }
}

/// Writes the results to a VTU file (see [`vtu_string`]).
///
/// # Errors
/// [`ExportError`] when the results do not fit together or the file cannot be written.
pub fn write_vtu(
    results: &RunResults,
    criterion: FosCriterion,
    path: &Path,
) -> Result<(), ExportError> {
    let text = vtu_string(results, criterion)?;
    write_file(path, text.as_bytes())
}

/// The text of a CSV file: one row per node, in the project's display units. Columns:
/// node (from 1), x, y, z, ux, uy, uz, |u|, σxx, σyy, σzz, τxy, τyz, τzx, von Mises and
/// factor of safety by `criterion` (the column title names it, see [`fos_title`]; empty
/// when the material lacks a strength the criterion needs; the words "no limit" where the
/// stress does not count towards failure, as the column title says), then the strain
/// εxx, εyy, εzz, γxy, γyz, γzx (engineering shears, no unit) and the equivalent strain.
/// The first row holds the column titles with their units. A study with several parts has
/// a last column "Part" with the name of each node's part.
///
/// # Errors
/// [`ExportError::Inconsistent`] when the per-node lists do not match the node count.
pub fn csv_string(
    results: &RunResults,
    units: DisplayUnits,
    criterion: FosCriterion,
) -> Result<String, ExportError> {
    check(results)?;
    let len = units.unit_label(Quantity::Length);
    let stress = units.unit_label(Quantity::Stress);
    let to_len = |v: f64| units.to_display(Quantity::Length, v);
    let to_stress = |v: f64| units.to_display(Quantity::Stress, v);
    let mut t = String::new();
    // With several parts: which part each node is of (they can stand at the same place).
    let several = (results.assembly.as_deref()).filter(|a| a.parts.len() > 1);
    // Sheets: each node has the stress of the side where it is higher.
    let sheets = (results.thin.as_ref()).is_some_and(|t| !t.shells.is_empty());
    let sides = if sheets {
        " (sheets: the higher of both sides)"
    } else {
        ""
    };
    let _ = writeln!(
        t,
        "Node,X ({len}),Y ({len}),Z ({len}),UX ({len}),UY ({len}),UZ ({len}),\
         Displacement magnitude ({len}),SXX ({stress}),SYY ({stress}),SZZ ({stress}),\
         TXY ({stress}),TYZ ({stress}),TZX ({stress}),Von Mises ({stress}){sides},{} (no limit where the stress is zero),\
         Strain XX (no unit),Strain YY (no unit),Strain ZZ (no unit),\
         Shear strain XY (no unit),Shear strain YZ (no unit),Shear strain ZX (no unit),\
         Equivalent strain (no unit){}",
        fos_title(criterion),
        if several.is_some() { ",Part" } else { "" }
    );
    let magnitude = results.displacement_magnitude();
    let fos = results.factor_of_safety_by(criterion).ok();
    let equivalent = results.equivalent_strain();
    for (i, p) in results.mesh.nodes.iter().enumerate() {
        let _ = write!(t, "{}", i + 1);
        let mut put = |v: f64| {
            t.push(',');
            num(&mut t, v);
        };
        for c in p {
            put(to_len(*c));
        }
        for c in &results.displacement[i] {
            put(to_len(*c));
        }
        put(to_len(magnitude[i]));
        for c in &results.stress[i] {
            put(to_stress(*c));
        }
        put(to_stress(results.von_mises[i]));
        t.push(',');
        if let Some(fos) = &fos {
            if fos[i].is_finite() {
                num(&mut t, fos[i]);
            } else {
                t.push_str("no limit");
            }
        }
        for c in &results.strain[i] {
            t.push(',');
            num(&mut t, *c);
        }
        t.push(',');
        num(&mut t, equivalent[i]);
        if let Some(a) = several {
            let name = a.parts.iter().find(|p| p.nodes.contains(&i));
            let name = name.map_or("", |p| p.name.as_str());
            let _ = write!(t, ",\"{}\"", name.replace('"', "\"\""));
        }
        t.push('\n');
    }
    Ok(t)
}

/// Writes the results to a CSV file (see [`csv_string`]).
///
/// # Errors
/// [`ExportError`] when the results do not fit together or the file cannot be written.
pub fn write_csv(
    results: &RunResults,
    units: DisplayUnits,
    criterion: FosCriterion,
    path: &Path,
) -> Result<(), ExportError> {
    let text = csv_string(results, units, criterion)?;
    write_file(path, text.as_bytes())
}

/// Writes bytes to a file, with a plain-English error.
///
/// # Errors
/// [`ExportError::Io`] when the file cannot be written.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), ExportError> {
    std::fs::write(path, bytes).map_err(|e| ExportError::Io(format!("{} ({e})", path.display())))
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = !crc32_update(crc32_update(!0, kind), data);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// A PNG file of a picture given as tightly packed RGBA bytes, top row first: 8-bit RGB
/// (colour type 2) when every pixel is opaque, else RGBA (colour type 6). Each row is
/// filtered (None, Sub, Up, Average or Paeth, chosen per row by the smallest sum of
/// absolute values, the usual heuristic of the PNG specification, section 12.8) and the
/// data is compressed with [`crate::deflate::zlib_compress`]. Returns `None` when `rgba`
/// is not `width * height * 4` bytes long or the size is zero.
pub fn png_bytes(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    let opaque = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let (bpp, color_type) = if opaque { (3, 2) } else { (4, 6) };
    let pixels: Vec<u8> = if opaque {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect()
    } else {
        rgba.to_vec()
    };
    let raw = filter_rows(&pixels, w * bpp, bpp);
    let z = crate::deflate::zlib_compress(&raw);

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, color_type, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &header);
    push_chunk(&mut out, b"IDAT", &z);
    push_chunk(&mut out, b"IEND", &[]);
    Some(out)
}

/// The Paeth predictor (PNG specification, section 9.4).
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let pa = (p - i16::from(a)).abs();
    let pb = (p - i16::from(b)).abs();
    let pc = (p - i16::from(c)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Each row as its filter byte and the filtered bytes (PNG specification, section 9.2),
/// with the filter of the smallest sum of absolute values (bytes read as signed).
fn filter_rows(pixels: &[u8], stride: usize, bpp: usize) -> Vec<u8> {
    let rows = pixels.len() / stride;
    let mut out = Vec::with_capacity(rows * (stride + 1));
    let zero = vec![0u8; stride];
    let mut candidate = vec![0u8; stride];
    let mut best = vec![0u8; stride];
    for y in 0..rows {
        let row = &pixels[y * stride..(y + 1) * stride];
        let up = if y > 0 {
            &pixels[(y - 1) * stride..y * stride]
        } else {
            &zero[..]
        };
        let mut best_filter = 0u8;
        let mut best_sum = u64::MAX;
        for filter in 0..=4u8 {
            let mut sum = 0u64;
            for x in 0..stride {
                let a = if x >= bpp { row[x - bpp] } else { 0 };
                let b = up[x];
                let c = if x >= bpp { up[x - bpp] } else { 0 };
                let predicted = match filter {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                    _ => paeth(a, b, c),
                };
                let v = row[x].wrapping_sub(predicted);
                candidate[x] = v;
                sum += u64::from((v as i8).unsigned_abs());
            }
            if sum < best_sum {
                best_sum = sum;
                best_filter = filter;
                best.copy_from_slice(&candidate);
            }
        }
        out.push(best_filter);
        out.extend_from_slice(&best);
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::StudyId;
    use crate::run::SolveChecks;
    use std::sync::Arc;

    fn results(mesh: FeMesh) -> RunResults {
        let n = mesh.nodes.len();
        let von_mises = [100.0, 200.0, 50.0, 25.0, 40.0];
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: vec![[0.0; 6]; n],
            reactions: Vec::new(),
            study: StudyId(1),
            dimension: crate::model::Dimension::Solid3d,
            inputs_hash: String::new(),
            mesh: Arc::new(mesh),
            // Magnitude 5 i exactly (3-4-5).
            displacement: (0..n)
                .map(|i| [3.0 * i as f64, 0.0, 4.0 * i as f64])
                .collect(),
            stress: (0..n)
                .map(|i| [i as f64, 2.0, 0.0, 0.5, 0.0, 0.125])
                .collect(),
            von_mises: (0..n).map(|i| von_mises[i % 5]).collect(),
            yield_strength: Some(200.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    fn tet4_mesh() -> FeMesh {
        FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
            tets: vec![[0, 1, 2, 3], [1, 2, 3, 4]],
            ..FeMesh::default()
        }
    }

    fn tet10_mesh() -> FeMesh {
        // Two tetrahedra sharing the face 0-1-2. Mid-edge order: 01, 12, 02, 03, 13, 23.
        FeMesh {
            nodes: (0..14).map(|i| [i as f64, 0.0, 0.0]).collect(),
            tets: vec![[0, 1, 2, 3], [0, 1, 2, 4]],
            mid: vec![[5, 6, 7, 8, 9, 10], [5, 6, 7, 11, 12, 13]],
            ..FeMesh::default()
        }
    }

    const TET4_EXPECTED: &str = "\
<?xml version=\"1.0\"?>
<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" byte_order=\"LittleEndian\">
<UnstructuredGrid>
<Piece NumberOfPoints=\"5\" NumberOfCells=\"2\">
<PointData>
<DataArray type=\"Float64\" Name=\"Displacement (mm)\" NumberOfComponents=\"3\" format=\"ascii\">
0e0 0e0 0e0
3e0 0e0 4e0
6e0 0e0 8e0
9e0 0e0 1.2e1
1.2e1 0e0 1.6e1
</DataArray>
<DataArray type=\"Float64\" Name=\"Displacement magnitude (mm)\" NumberOfComponents=\"1\" format=\"ascii\">
0e0
5e0
1e1
1.5e1
2e1
</DataArray>
<DataArray type=\"Float64\" Name=\"Stress (MPa)\" NumberOfComponents=\"6\" format=\"ascii\">
0e0 2e0 0e0 5e-1 0e0 1.25e-1
1e0 2e0 0e0 5e-1 0e0 1.25e-1
2e0 2e0 0e0 5e-1 0e0 1.25e-1
3e0 2e0 0e0 5e-1 0e0 1.25e-1
4e0 2e0 0e0 5e-1 0e0 1.25e-1
</DataArray>
<DataArray type=\"Float64\" Name=\"Von Mises stress (MPa)\" NumberOfComponents=\"1\" format=\"ascii\">
1e2
2e2
5e1
2.5e1
4e1
</DataArray>
<DataArray type=\"Float64\" Name=\"Strain\" NumberOfComponents=\"6\" format=\"ascii\">
0e0 0e0 0e0 0e0 0e0 0e0
0e0 0e0 0e0 0e0 0e0 0e0
0e0 0e0 0e0 0e0 0e0 0e0
0e0 0e0 0e0 0e0 0e0 0e0
0e0 0e0 0e0 0e0 0e0 0e0
</DataArray>
<DataArray type=\"Float64\" Name=\"Equivalent strain\" NumberOfComponents=\"1\" format=\"ascii\">
0e0
0e0
0e0
0e0
0e0
</DataArray>
<DataArray type=\"Float64\" Name=\"Factor of safety (von Mises)\" NumberOfComponents=\"1\" format=\"ascii\">
2e0
1e0
4e0
8e0
5e0
</DataArray>
</PointData>
<Points>
<DataArray type=\"Float64\" Name=\"Points (mm)\" NumberOfComponents=\"3\" format=\"ascii\">
0e0 0e0 0e0
1e0 0e0 0e0
0e0 1e0 0e0
0e0 0e0 1e0
1e0 1e0 1e0
</DataArray>
</Points>
<Cells>
<DataArray type=\"Int64\" Name=\"connectivity\" format=\"ascii\">
0 1 2 3
1 2 3 4
</DataArray>
<DataArray type=\"Int64\" Name=\"offsets\" format=\"ascii\">
4
8
</DataArray>
<DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">
10
10
</DataArray>
</Cells>
</Piece>
</UnstructuredGrid>
</VTKFile>
";

    #[test]
    fn tet4_file_matches_the_hand_written_one() {
        let text = vtu_string(&results(tet4_mesh()), FosCriterion::VonMises).unwrap();
        assert_eq!(text, TET4_EXPECTED);
    }

    #[test]
    fn tet10_cells_use_the_vtk_order() {
        let text = vtu_string(&results(tet10_mesh()), FosCriterion::VonMises).unwrap();
        let cells = "\
<Cells>
<DataArray type=\"Int64\" Name=\"connectivity\" format=\"ascii\">
0 1 2 3 5 6 7 8 9 10
0 1 2 4 5 6 7 11 12 13
</DataArray>
<DataArray type=\"Int64\" Name=\"offsets\" format=\"ascii\">
10
20
</DataArray>
<DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">
24
24
</DataArray>
</Cells>
";
        assert!(text.contains(cells), "{text}");
        assert!(text.contains("<Piece NumberOfPoints=\"14\" NumberOfCells=\"2\">"));
    }

    #[test]
    fn triangle_cells_are_vtk_5_and_22() {
        let plane = crate::run::PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let tri3 = FeMesh {
            nodes: (0..4).map(|i| [i as f64, 0.0, 0.0]).collect(),
            tris: vec![[0, 1, 2], [0, 2, 3]],
            plane: Some(plane),
            ..FeMesh::default()
        };
        let cells = vtk_cells(&tri3);
        assert_eq!(cells[1].kind, VTK_TRIANGLE);
        assert_eq!(cells[1].nodes, vec![0, 2, 3]);
        let tri6 = FeMesh {
            nodes: (0..8).map(|i| [i as f64, 0.0, 0.0]).collect(),
            tris: vec![[0, 1, 2]],
            tri_mid: vec![[3, 4, 5]],
            plane: Some(plane),
            ..FeMesh::default()
        };
        let cells = vtk_cells(&tri6);
        assert_eq!(cells[0].kind, VTK_QUADRATIC_TRIANGLE);
        assert_eq!(cells[0].nodes, vec![0, 1, 2, 3, 4, 5]);
        let text = vtu_string(&results(tri6), FosCriterion::VonMises).unwrap();
        assert!(text.contains("0 1 2 3 4 5\n"));
        assert!(text.contains("<DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">\n22\n"));
    }

    #[test]
    fn no_yield_strength_means_no_factor_of_safety() {
        let mut r = results(tet4_mesh());
        r.yield_strength = None;
        assert!(
            !vtu_string(&r, FosCriterion::VonMises)
                .unwrap()
                .contains("Factor of safety")
        );
        let csv = csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::VonMises).unwrap();
        // The factor-of-safety column (the 16th) is empty.
        assert_eq!(csv.lines().nth(1).unwrap().split(',').nth(15), Some(""));
    }

    #[test]
    fn mismatched_results_are_refused() {
        let mut r = results(tet4_mesh());
        r.stress.pop();
        assert!(matches!(
            vtu_string(&r, FosCriterion::VonMises),
            Err(ExportError::Inconsistent(_))
        ));
        let mut r = results(tet4_mesh());
        r.strain.pop();
        assert!(matches!(
            csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::VonMises),
            Err(ExportError::Inconsistent(_))
        ));
    }

    #[test]
    fn csv_in_mm_and_in_metres() {
        let r = results(tet4_mesh());
        let mm = csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::VonMises).unwrap();
        let lines: Vec<&str> = mm.lines().collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(
            lines[0],
            "Node,X (mm),Y (mm),Z (mm),UX (mm),UY (mm),UZ (mm),Displacement magnitude (mm),\
             SXX (MPa),SYY (MPa),SZZ (MPa),TXY (MPa),TYZ (MPa),TZX (MPa),Von Mises (MPa),\
             Factor of safety (von Mises) (no limit where the stress is zero),\
             Strain XX (no unit),Strain YY (no unit),Strain ZZ (no unit),\
             Shear strain XY (no unit),Shear strain YZ (no unit),Shear strain ZX (no unit),\
             Equivalent strain (no unit)"
        );
        assert_eq!(
            lines[2],
            "2,1e0,0e0,0e0,3e0,0e0,4e0,5e0,1e0,2e0,0e0,5e-1,0e0,1.25e-1,2e2,1e0,\
             0e0,0e0,0e0,0e0,0e0,0e0,0e0"
        );
        let si = csv_string(&r, DisplayUnits::Si, FosCriterion::VonMises).unwrap();
        let lines: Vec<&str> = si.lines().collect();
        assert!(lines[0].starts_with("Node,X (m),Y (m),Z (m),UX (m)"));
        assert!(lines[0].contains("SXX (Pa)"));
        // Node 2: x = 1 mm = 1e-3 m; 1 MPa = 1e6 Pa; the factor of safety has no unit.
        assert_eq!(
            lines[2],
            "2,1e-3,0e0,0e0,3e-3,0e0,4e-3,5e-3,1e6,2e6,0e0,5e5,0e0,1.25e5,2e8,1e0,\
             0e0,0e0,0e0,0e0,0e0,0e0,0e0"
        );
    }

    /// The numbers in a named VTU data array.
    fn vtu_numbers(text: &str, name: &str) -> Vec<f64> {
        let start = text.find(&format!("Name=\"{name}\"")).unwrap();
        let body = &text[start..];
        let body = &body[body.find('>').unwrap() + 1..];
        let body = &body[..body.find("</DataArray>").unwrap()];
        body.split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect()
    }

    #[test]
    fn values_round_trip_exactly() {
        let mut r = results(tet4_mesh());
        r.displacement[1] = [std::f64::consts::PI, 1.0 / 3.0, -2.0e-17];
        r.stress[2] = [1.0e-300, 123_456_789.987_654_33, -0.1, 0.2, 0.3, 1e300];
        r.von_mises[3] = 0.1 + 0.2;
        r.strain[4] = [1e-4, -3e-5, 2.5e-7, 1.0 / 7.0 * 1e-3, -1e-9, 0.0];
        let text = vtu_string(&r, FosCriterion::VonMises).unwrap();
        let e: Vec<f64> = r.strain.iter().flatten().copied().collect();
        assert_eq!(vtu_numbers(&text, "Strain"), e);
        assert_eq!(
            vtu_numbers(&text, "Equivalent strain"),
            r.equivalent_strain()
        );
        let u: Vec<f64> = r.displacement.iter().flatten().copied().collect();
        assert_eq!(vtu_numbers(&text, "Displacement (mm)"), u);
        let s: Vec<f64> = r.stress.iter().flatten().copied().collect();
        assert_eq!(vtu_numbers(&text, "Stress (MPa)"), s);
        assert_eq!(vtu_numbers(&text, "Von Mises stress (MPa)"), r.von_mises);
        let p: Vec<f64> = r.mesh.nodes.iter().flatten().copied().collect();
        assert_eq!(vtu_numbers(&text, "Points (mm)"), p);
        // CSV in mm: same values (factor 1, so exact).
        let csv = csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::VonMises).unwrap();
        let row: Vec<f64> = csv
            .lines()
            .nth(2)
            .unwrap()
            .split(',')
            .map(|v| v.parse().unwrap())
            .collect();
        assert_eq!(&row[4..7], &r.displacement[1]);
    }

    #[test]
    fn zero_stress_means_no_limit_never_inf() {
        let mut r = results(tet4_mesh());
        r.von_mises[0] = 0.0;
        let text = vtu_string(&r, FosCriterion::VonMises).unwrap();
        assert!(text.contains("Name=\"Factor of safety (von Mises)\""));
        assert!(!text.contains("inf") && !text.contains("NaN"));
        assert_eq!(
            vtu_numbers(&text, "Factor of safety (von Mises)")[0],
            VTU_NO_LIMIT
        );
        assert!(text.contains("\n1e300\n"));
        let csv = csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::VonMises).unwrap();
        assert_eq!(
            csv.lines().nth(1).unwrap().split(',').nth(15),
            Some("no limit")
        );
        assert!(
            csv.lines()
                .next()
                .unwrap()
                .contains("(no limit where the stress is zero),")
        );
        assert!(!csv.contains("inf"));
    }

    #[test]
    fn files_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let r = results(tet4_mesh());
        let vtu = dir.path().join("a.vtu");
        let csv = dir.path().join("a.csv");
        write_vtu(&r, FosCriterion::VonMises, &vtu).unwrap();
        write_csv(&r, DisplayUnits::MmNMpa, FosCriterion::VonMises, &csv).unwrap();
        assert_eq!(std::fs::read_to_string(&vtu).unwrap(), TET4_EXPECTED);
        assert_eq!(std::fs::read_to_string(&csv).unwrap().lines().count(), 6);
        let bad = dir.path().join("no_such_folder").join("a.vtu");
        assert!(matches!(
            write_vtu(&r, FosCriterion::VonMises, &bad),
            Err(ExportError::Io(_))
        ));
    }

    use crate::test_png::read_png;

    /// A small deterministic noise source.
    fn noise(n: usize, seed: u32) -> Vec<u8> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 16) as u8
            })
            .collect()
    }

    fn opaque(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = f(x, y);
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        rgba
    }

    /// Like the 3D view: a vertical gradient background, a coloured part with darker
    /// edges, a legend bar and some text-like marks.
    pub(crate) fn view_like(w: usize, h: usize) -> Vec<u8> {
        opaque(w, h, |x, y| {
            let bg = [
                (200 + 40 * y / h) as u8,
                (210 + 35 * y / h) as u8,
                (225 + 25 * y / h) as u8,
            ];
            let (cx, cy) = (w as f64 * 0.45, h as f64 * 0.5);
            let (dx, dy) = (
                (x as f64 - cx) / (w as f64 * 0.3),
                (y as f64 - cy) / (h as f64 * 0.12),
            );
            let inside = dx.abs() < 1.0 && dy.abs() < 1.0;
            let edge = inside && (dx.abs() > 0.98 || dy.abs() > 0.95);
            if edge {
                [30, 30, 40]
            } else if inside {
                // A smooth stress colour along the beam.
                let t = (dx + 1.0) / 2.0;
                [
                    (255.0 * t) as u8,
                    (255.0 * (1.0 - (2.0 * t - 1.0).abs())) as u8,
                    (255.0 * (1.0 - t)) as u8,
                ]
            } else if x > w - 60 && x < w - 40 && y > 40 && y < h - 40 {
                let t = (y - 40) as f64 / (h - 80) as f64;
                [(255.0 * (1.0 - t)) as u8, 128, (255.0 * t) as u8]
            } else if y > 10 && y < 22 && x > 10 && x < 300 && (x / 3 + y) % 4 == 0 {
                [20, 20, 20]
            } else {
                bg
            }
        })
    }

    fn check(w: usize, h: usize, rgba: &[u8]) -> (usize, Vec<u8>) {
        let png = png_bytes(w as u32, h as u32, rgba).unwrap();
        let read = read_png(&png).unwrap();
        assert_eq!((read.width, read.height), (w, h));
        assert_eq!(read.rgba, rgba, "the pixels come back exactly");
        (png.len(), read.filters)
    }

    #[test]
    fn png_has_the_right_size_and_pixels() {
        let (w, h) = (3u32, 2u32);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| [i as u8, 10 + i as u8, 20 + i as u8, 255])
            .collect();
        let png = png_bytes(w, h, &rgba).unwrap();
        let read = read_png(&png).unwrap();
        assert_eq!((read.width, read.height), (3, 2));
        assert_eq!(read.color_type, 2, "opaque pictures are RGB");
        // Second row, second pixel.
        assert_eq!(&read.rgba[(3 + 1) * 4..(3 + 1) * 4 + 4], &[4, 14, 24, 255]);
        assert_eq!(read.rgba, rgba);
    }

    #[test]
    fn noise_flat_gradient_and_view_like_pictures_come_back_exactly() {
        let (w, h) = (257, 131);
        let random: Vec<u8> = noise(w * h * 4, 9)
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        let (random_size, _) = check(w, h, &random);
        // Noise cannot be compressed; it must not grow much either.
        assert!(random_size < w * h * 3 + h + 200, "{random_size}");

        let (flat_size, _) = check(w, h, &opaque(w, h, |_, _| [12, 200, 99]));
        assert!(flat_size < 1_000, "{flat_size}");

        let gradient = opaque(w, h, |x, y| {
            [(x % 256) as u8, (y * 2 % 256) as u8, ((x + y) % 256) as u8]
        });
        let (gradient_size, filters) = check(w, h, &gradient);
        assert!(gradient_size < w * h * 3 / 20, "{gradient_size}");
        // A gradient is filtered (not stored as is) on most rows.
        assert!(
            filters.iter().filter(|f| **f != 0).count() > h / 2,
            "{filters:?}"
        );

        let (view_size, filters) = check(w, h, &view_like(w, h));
        assert!(view_size < w * h * 3 / 10, "{view_size}");
        assert!(filters.iter().all(|f| *f <= 4));
    }

    #[test]
    fn a_picture_with_transparency_is_rgba() {
        let (w, h) = (40, 30);
        let mut rgba = opaque(w, h, |x, y| [x as u8, y as u8, 7]);
        rgba[4 * 17 + 3] = 128;
        let png = png_bytes(w as u32, h as u32, &rgba).unwrap();
        let read = read_png(&png).unwrap();
        assert_eq!(read.color_type, 6);
        assert_eq!(read.rgba, rgba);
    }

    #[test]
    fn the_view_picture_is_small() {
        // The size of the AI's picture of a cantilever view (1024 x 460) was 1.4 MB when
        // PNG data was stored uncompressed.
        let (w, h) = (1024, 460);
        let (size, _) = check(w, h, &view_like(w, h));
        assert!(size < 300_000, "{size} bytes");
    }

    #[test]
    #[ignore = "timing: run with --release -- --ignored"]
    fn a_large_picture_is_encoded_quickly() {
        let (w, h) = (1024, 1024);
        let rgba = view_like(w, h);
        let start = std::time::Instant::now();
        let png = png_bytes(w as u32, h as u32, &rgba).unwrap();
        let took = start.elapsed();
        let random: Vec<u8> = noise(w * h * 4, 5);
        let start = std::time::Instant::now();
        let png2 = png_bytes(w as u32, h as u32, &random).unwrap();
        let took2 = start.elapsed();
        println!(
            "view-like 1024x1024: {} bytes in {took:?}; noise RGBA 1024x1024: {} bytes in {took2:?}",
            png.len(),
            png2.len()
        );
        assert!(took.as_secs_f64() < 1.0 && took2.as_secs_f64() < 1.0);
    }

    #[test]
    fn png_refuses_wrong_sizes() {
        assert!(png_bytes(2, 2, &[0; 15]).is_none());
        assert!(png_bytes(0, 2, &[]).is_none());
    }

    #[test]
    fn the_chosen_criterion_makes_the_factor_of_safety_and_names_it() {
        // Node values: von Mises 200 MPa and, in `results`, a stress with P1 - P3 larger
        // than von Mises for a pure shear state; the numbers are checked by hand below.
        let mut r = results(tet4_mesh());
        r.stress[1] = [0.0, 0.0, 0.0, 100.0, 0.0, 0.0]; // pure shear 100 MPa
        r.von_mises[1] = 100.0 * 3f64.sqrt(); // sqrt(3) * tau
        r.yield_strength = Some(250.0);
        // Tresca: P1 - P3 = 2 tau = 200, so n = 250 / 200 = 1.25.
        // von Mises: 250 / (100 sqrt 3) = 1.443...
        let tresca = vtu_string(&r, FosCriterion::Tresca).unwrap();
        assert!(tresca.contains("Name=\"Factor of safety (Tresca)\""));
        assert!(!tresca.contains("Name=\"Factor of safety (von Mises)\""));
        let n = vtu_numbers(&tresca, "Factor of safety (Tresca)");
        assert!((n[1] - 1.25).abs() < 1e-12, "{}", n[1]);
        let vm = vtu_numbers(
            &vtu_string(&r, FosCriterion::VonMises).unwrap(),
            "Factor of safety (von Mises)",
        );
        assert!(
            (vm[1] - 250.0 / (100.0 * 3f64.sqrt())).abs() < 1e-12,
            "{}",
            vm[1]
        );
        let csv = csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::Tresca).unwrap();
        let header = csv.lines().next().unwrap();
        assert!(
            header.contains("Factor of safety (Tresca) (no limit"),
            "{header}"
        );
        let cell: Vec<&str> = csv.lines().nth(2).unwrap().split(',').collect();
        assert!((cell[15].parse::<f64>().unwrap() - 1.25).abs() < 1e-12);
    }

    #[test]
    fn a_criterion_the_material_cannot_use_leaves_the_column_empty() {
        // Brittle criteria need an ultimate strength; the test material has none.
        let r = results(tet4_mesh());
        assert!(
            !vtu_string(&r, FosCriterion::MaxNormal)
                .unwrap()
                .contains("Factor of safety")
        );
        let csv = csv_string(&r, DisplayUnits::MmNMpa, FosCriterion::MaxNormal).unwrap();
        assert!(
            csv.lines()
                .next()
                .unwrap()
                .contains("Factor of safety (max normal)")
        );
        assert_eq!(csv.lines().nth(1).unwrap().split(',').nth(15), Some(""));
    }

    #[test]
    fn a_left_out_factor_of_safety_is_explained() {
        let r = results(tet4_mesh());
        assert_eq!(fos_left_out_note(&r, FosCriterion::VonMises), None);
        assert_eq!(fos_left_out_note(&r, FosCriterion::Tresca), None);
        assert_eq!(
            fos_left_out_note(&r, FosCriterion::MohrCoulomb).unwrap(),
            "The factor of safety by Mohr-Coulomb was left out: the material has no \
             ultimate (tensile) strength and no compressive strength."
        );
        let mut one = results(tet4_mesh());
        one.ultimate_strength = Some(400.0);
        assert_eq!(
            fos_left_out_note(&one, FosCriterion::MaxNormal).unwrap(),
            "The factor of safety by max normal was left out: the material has no \
             compressive strength."
        );
        let mut none = results(tet4_mesh());
        none.yield_strength = None;
        assert!(
            fos_left_out_note(&none, FosCriterion::VonMises)
                .unwrap()
                .contains("no yield strength")
        );
    }
}
