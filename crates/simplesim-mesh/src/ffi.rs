//! The Gmsh C API (`gmshc.h`), loaded from the shared library at run time.
//!
//! Adapted from FEASolver's `fea-gmsh` (same owner, GPL). Only the functions SimpleSim
//! needs are bound. Every Gmsh function takes a trailing `int *ierr` that is set
//! non-zero on error. Arrays that Gmsh returns are allocated by Gmsh and must be
//! released with `gmshFree`.
//!
//! This module is one of the two places in SimpleSim where `unsafe` is allowed
//! (the other is the safe wrapper in `lib.rs` that calls it).

#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};

use libloading::Library;

type Ierr = *mut c_int;

/// Signature of `gmshModelOccCut`, `gmshModelOccFuse` and `gmshModelOccIntersect`:
/// objects, tools, output (dim, tag) pairs, output map, tag, remove object, remove tool.
#[allow(clippy::type_complexity)]
pub type OccBoolean = unsafe extern "C" fn(
    *const c_int,
    usize,
    *const c_int,
    usize,
    *mut *mut c_int,
    *mut usize,
    *mut *mut *mut c_int,
    *mut *mut usize,
    *mut usize,
    c_int,
    c_int,
    c_int,
    Ierr,
);

/// Function table. The `Library` must outlive the function pointers, so it is kept here.
pub struct Api {
    pub path: PathBuf,
    _lib: Library,
    pub free: unsafe extern "C" fn(*mut c_void),
    pub initialize: unsafe extern "C" fn(c_int, *mut *mut c_char, c_int, c_int, Ierr),
    pub finalize: unsafe extern "C" fn(Ierr),
    pub open: unsafe extern "C" fn(*const c_char, Ierr),
    pub clear: unsafe extern "C" fn(Ierr),
    pub write: unsafe extern "C" fn(*const c_char, Ierr),
    pub option_set_number: unsafe extern "C" fn(*const c_char, f64, Ierr),
    pub option_set_string: unsafe extern "C" fn(*const c_char, *const c_char, Ierr),
    pub option_get_number: unsafe extern "C" fn(*const c_char, *mut f64, Ierr),
    pub option_get_string: unsafe extern "C" fn(*const c_char, *mut *mut c_char, Ierr),
    pub get_entities: unsafe extern "C" fn(*mut *mut c_int, *mut usize, c_int, Ierr),
    pub get_entity_name: unsafe extern "C" fn(c_int, c_int, *mut *mut c_char, Ierr),
    pub get_type: unsafe extern "C" fn(c_int, c_int, *mut *mut c_char, Ierr),
    #[allow(clippy::type_complexity)]
    pub get_bounding_box: unsafe extern "C" fn(
        c_int,
        c_int,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        Ierr,
    ),
    pub mesh_generate: unsafe extern "C" fn(c_int, Ierr),
    #[allow(clippy::type_complexity)]
    pub mesh_get_nodes: unsafe extern "C" fn(
        *mut *mut usize,
        *mut usize,
        *mut *mut f64,
        *mut usize,
        *mut *mut f64,
        *mut usize,
        c_int,
        c_int,
        c_int,
        c_int,
        Ierr,
    ),
    #[allow(clippy::type_complexity)]
    /// (method, force, iterations, entities, their count, error)
    pub mesh_optimize: unsafe extern "C" fn(*const c_char, c_int, c_int, *const c_int, usize, Ierr),
    pub mesh_get_elements_by_type: unsafe extern "C" fn(
        c_int,
        *mut *mut usize,
        *mut usize,
        *mut *mut usize,
        *mut usize,
        c_int,
        usize,
        usize,
        Ierr,
    ),
    pub get_normal: unsafe extern "C" fn(c_int, *const f64, usize, *mut *mut f64, *mut usize, Ierr),
    pub get_value:
        unsafe extern "C" fn(c_int, c_int, *const f64, usize, *mut *mut f64, *mut usize, Ierr),
    #[allow(clippy::type_complexity)]
    pub get_parametrization_bounds: unsafe extern "C" fn(
        c_int,
        c_int,
        *mut *mut f64,
        *mut usize,
        *mut *mut f64,
        *mut usize,
        Ierr,
    ),
    pub is_inside: unsafe extern "C" fn(c_int, c_int, *const f64, usize, c_int, Ierr) -> c_int,
    #[allow(clippy::type_complexity)]
    pub get_boundary: unsafe extern "C" fn(
        *const c_int,
        usize,
        *mut *mut c_int,
        *mut usize,
        c_int,
        c_int,
        c_int,
        Ierr,
    ),
    #[allow(clippy::type_complexity)]
    pub occ_get_distance: unsafe extern "C" fn(
        c_int,
        c_int,
        c_int,
        c_int,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        *mut f64,
        Ierr,
    ),
    pub occ_get_mass: unsafe extern "C" fn(c_int, c_int, *mut f64, Ierr),
    pub occ_get_center_of_mass:
        unsafe extern "C" fn(c_int, c_int, *mut f64, *mut f64, *mut f64, Ierr),
    pub occ_add_box: unsafe extern "C" fn(f64, f64, f64, f64, f64, f64, c_int, Ierr) -> c_int,
    #[allow(clippy::type_complexity)]
    pub occ_add_cylinder:
        unsafe extern "C" fn(f64, f64, f64, f64, f64, f64, f64, c_int, f64, Ierr) -> c_int,
    pub occ_add_sphere:
        unsafe extern "C" fn(f64, f64, f64, f64, c_int, f64, f64, f64, Ierr) -> c_int,
    /// `gmshModelOccCut`, `Fuse`, `Intersect` and `Fragment` share one signature.
    pub occ_cut: OccBoolean,
    pub occ_fuse: OccBoolean,
    pub occ_intersect: OccBoolean,
    pub occ_fragment: OccBoolean,
    pub occ_synchronize: unsafe extern "C" fn(Ierr),
    /// `gmshModelOccRemove`: (dim, tag) pairs, count, recursive.
    pub occ_remove: unsafe extern "C" fn(*const c_int, usize, c_int, Ierr),
    /// `gmshModelOccMirror`: (dim, tag) pairs, count, plane a, b, c, d.
    pub occ_mirror: unsafe extern "C" fn(*const c_int, usize, f64, f64, f64, f64, Ierr),
    /// `gmshModelOccImportShapes`: file, output (dim, tag) pairs, output count, only the
    /// highest dimension (0/1), format ("" = by extension).
    pub occ_import_shapes: unsafe extern "C" fn(
        *const c_char,
        *mut *mut c_int,
        *mut usize,
        c_int,
        *const c_char,
        Ierr,
    ),
    /// `gmshModelOccTranslate`: (dim, tag) pairs, count, move x, y, z.
    pub occ_translate: unsafe extern "C" fn(*const c_int, usize, f64, f64, f64, Ierr),
    /// `gmshModelOccRotate`: (dim, tag) pairs, count, point on the axis, axis, angle (rad).
    #[allow(clippy::type_complexity)]
    pub occ_rotate:
        unsafe extern "C" fn(*const c_int, usize, f64, f64, f64, f64, f64, f64, f64, Ierr),
    /// `gmshModelOccCopy`: (dim, tag) pairs, count, output pairs, output count.
    pub occ_copy: unsafe extern "C" fn(*const c_int, usize, *mut *mut c_int, *mut usize, Ierr),
    // Profile building blocks (points, lines, wires, surfaces, extrusion, loft); used
    // by `Solid::Prism` and `Solid::TwistedBar`.
    pub occ_add_point: unsafe extern "C" fn(f64, f64, f64, f64, c_int, Ierr) -> c_int,
    pub occ_add_line: unsafe extern "C" fn(c_int, c_int, c_int, Ierr) -> c_int,
    pub occ_add_curve_loop: unsafe extern "C" fn(*const c_int, usize, c_int, Ierr) -> c_int,
    pub occ_add_wire: unsafe extern "C" fn(*const c_int, usize, c_int, c_int, Ierr) -> c_int,
    pub occ_add_plane_surface: unsafe extern "C" fn(*const c_int, usize, c_int, Ierr) -> c_int,
    #[allow(clippy::type_complexity)]
    pub occ_extrude: unsafe extern "C" fn(
        *const c_int,
        usize,
        f64,
        f64,
        f64,
        *mut *mut c_int,
        *mut usize,
        *const c_int,
        usize,
        *const f64,
        usize,
        c_int,
        Ierr,
    ),
    #[allow(clippy::type_complexity)]
    pub occ_add_thru_sections: unsafe extern "C" fn(
        *const c_int,
        usize,
        *mut *mut c_int,
        *mut usize,
        c_int,
        c_int,
        c_int,
        c_int,
        *const c_char,
        *const c_char,
        c_int,
        Ierr,
    ),
    /// `gmshModelOccFillet`: volumes, curves, radii, output pairs, remove the original.
    #[allow(clippy::type_complexity)]
    pub occ_fillet: unsafe extern "C" fn(
        *const c_int,
        usize,
        *const c_int,
        usize,
        *const f64,
        usize,
        *mut *mut c_int,
        *mut usize,
        c_int,
        Ierr,
    ),
    /// `gmshModelGetClosestPoint`: dimension, tag, points, out points, out parameters.
    #[allow(clippy::type_complexity)]
    pub get_closest_point: unsafe extern "C" fn(
        c_int,
        c_int,
        *const f64,
        usize,
        *mut *mut f64,
        *mut usize,
        *mut *mut f64,
        *mut usize,
        Ierr,
    ),
    /// `gmshModelGetParametrization`: dimension, tag, points, out parameters.
    pub get_parametrization:
        unsafe extern "C" fn(c_int, c_int, *const f64, usize, *mut *mut f64, *mut usize, Ierr),
    /// `gmshModelReparametrizeOnSurface`: dimension, tag, parameters, surface, out (u, v)
    /// pairs, which of several matches.
    #[allow(clippy::type_complexity)]
    pub reparametrize_on_surface: unsafe extern "C" fn(
        c_int,
        c_int,
        *const f64,
        usize,
        c_int,
        *mut *mut f64,
        *mut usize,
        c_int,
        Ierr,
    ),
    /// `gmshModelGetDerivative`: dimension, tag, parameters, out derivatives.
    pub get_derivative:
        unsafe extern "C" fn(c_int, c_int, *const f64, usize, *mut *mut f64, *mut usize, Ierr),
    // Mesh size fields (used by the 2D automatic size near curved edges).
    pub field_add: unsafe extern "C" fn(*const c_char, c_int, Ierr) -> c_int,
    pub field_set_number: unsafe extern "C" fn(c_int, *const c_char, f64, Ierr),
    pub field_set_numbers: unsafe extern "C" fn(c_int, *const c_char, *const f64, usize, Ierr),
    pub field_set_as_background: unsafe extern "C" fn(c_int, Ierr),
    /// `gmshViewAdd`: name, tag (-1 = a new one); returns the tag.
    pub view_add: unsafe extern "C" fn(*const c_char, c_int, Ierr) -> c_int,
    /// `gmshViewAddListData`: view, data type, number of elements, data, data length.
    pub view_add_list_data:
        unsafe extern "C" fn(c_int, *const c_char, c_int, *const f64, usize, Ierr),
    pub logger_start: unsafe extern "C" fn(Ierr),
    pub logger_get: unsafe extern "C" fn(*mut *mut *mut c_char, *mut usize, Ierr),
    pub logger_stop: unsafe extern "C" fn(Ierr),
    pub last_error: unsafe extern "C" fn(*mut *mut c_char, Ierr),
}

impl Api {
    /// Load the library at `path` and resolve every function.
    ///
    /// # Safety
    /// `path` must be a Gmsh 4.x shared library: the symbols are trusted to have the
    /// signatures in `gmshc.h`.
    pub unsafe fn load(path: &Path) -> Result<Api, String> {
        // SAFETY: loading a shared library runs its initialisers; the caller promises
        // `path` is a Gmsh library.
        let lib = unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
        macro_rules! sym {
            ($name:literal) => {
                // SAFETY: the symbol is looked up by name; its type is the one declared
                // in `gmshc.h` (the field type this is assigned to).
                *unsafe { lib.get(concat!($name, "\0").as_bytes()) }
                    .map_err(|e| format!("{}: missing {}: {e}", path.display(), $name))?
            };
        }
        Ok(Api {
            path: path.to_path_buf(),
            free: sym!("gmshFree"),
            initialize: sym!("gmshInitialize"),
            finalize: sym!("gmshFinalize"),
            open: sym!("gmshOpen"),
            clear: sym!("gmshClear"),
            write: sym!("gmshWrite"),
            option_set_number: sym!("gmshOptionSetNumber"),
            option_set_string: sym!("gmshOptionSetString"),
            option_get_number: sym!("gmshOptionGetNumber"),
            mesh_optimize: sym!("gmshModelMeshOptimize"),
            option_get_string: sym!("gmshOptionGetString"),
            get_entities: sym!("gmshModelGetEntities"),
            get_entity_name: sym!("gmshModelGetEntityName"),
            get_type: sym!("gmshModelGetType"),
            get_bounding_box: sym!("gmshModelGetBoundingBox"),
            mesh_generate: sym!("gmshModelMeshGenerate"),
            mesh_get_nodes: sym!("gmshModelMeshGetNodes"),
            mesh_get_elements_by_type: sym!("gmshModelMeshGetElementsByType"),
            get_normal: sym!("gmshModelGetNormal"),
            get_value: sym!("gmshModelGetValue"),
            get_parametrization_bounds: sym!("gmshModelGetParametrizationBounds"),
            is_inside: sym!("gmshModelIsInside"),
            get_boundary: sym!("gmshModelGetBoundary"),
            occ_get_distance: sym!("gmshModelOccGetDistance"),
            occ_get_mass: sym!("gmshModelOccGetMass"),
            occ_get_center_of_mass: sym!("gmshModelOccGetCenterOfMass"),
            occ_add_box: sym!("gmshModelOccAddBox"),
            occ_add_cylinder: sym!("gmshModelOccAddCylinder"),
            occ_add_sphere: sym!("gmshModelOccAddSphere"),
            occ_cut: sym!("gmshModelOccCut"),
            occ_fuse: sym!("gmshModelOccFuse"),
            occ_intersect: sym!("gmshModelOccIntersect"),
            occ_fragment: sym!("gmshModelOccFragment"),
            occ_synchronize: sym!("gmshModelOccSynchronize"),
            occ_remove: sym!("gmshModelOccRemove"),
            occ_copy: sym!("gmshModelOccCopy"),
            occ_import_shapes: sym!("gmshModelOccImportShapes"),
            occ_translate: sym!("gmshModelOccTranslate"),
            occ_rotate: sym!("gmshModelOccRotate"),
            occ_mirror: sym!("gmshModelOccMirror"),
            occ_add_point: sym!("gmshModelOccAddPoint"),
            occ_add_line: sym!("gmshModelOccAddLine"),
            occ_add_curve_loop: sym!("gmshModelOccAddCurveLoop"),
            occ_add_wire: sym!("gmshModelOccAddWire"),
            occ_add_plane_surface: sym!("gmshModelOccAddPlaneSurface"),
            occ_extrude: sym!("gmshModelOccExtrude"),
            occ_add_thru_sections: sym!("gmshModelOccAddThruSections"),
            occ_fillet: sym!("gmshModelOccFillet"),
            get_closest_point: sym!("gmshModelGetClosestPoint"),
            get_parametrization: sym!("gmshModelGetParametrization"),
            reparametrize_on_surface: sym!("gmshModelReparametrizeOnSurface"),
            get_derivative: sym!("gmshModelGetDerivative"),
            field_add: sym!("gmshModelMeshFieldAdd"),
            field_set_number: sym!("gmshModelMeshFieldSetNumber"),
            field_set_numbers: sym!("gmshModelMeshFieldSetNumbers"),
            field_set_as_background: sym!("gmshModelMeshFieldSetAsBackgroundMesh"),
            view_add: sym!("gmshViewAdd"),
            view_add_list_data: sym!("gmshViewAddListData"),
            logger_start: sym!("gmshLoggerStart"),
            logger_get: sym!("gmshLoggerGet"),
            logger_stop: sym!("gmshLoggerStop"),
            last_error: sym!("gmshLoggerGetLastError"),
            _lib: lib,
        })
    }
}

/// File names the Gmsh shared library may have, newest supported first.
pub fn library_names() -> Vec<String> {
    let versions = ["4.15", "4.14", "4.13", "4.12", "4.11"];
    let mut names: Vec<String> = if cfg!(windows) {
        versions.iter().map(|v| format!("gmsh-{v}.dll")).collect()
    } else if cfg!(target_os = "macos") {
        versions
            .iter()
            .map(|v| format!("libgmsh.{v}.dylib"))
            .collect()
    } else {
        versions.iter().map(|v| format!("libgmsh.so.{v}")).collect()
    };
    names.push(
        if cfg!(windows) {
            "gmsh.dll"
        } else if cfg!(target_os = "macos") {
            "libgmsh.dylib"
        } else {
            "libgmsh.so"
        }
        .to_string(),
    );
    names
}
