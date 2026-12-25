//! Safe wrapper over the Gmsh C API: library search, the process-wide lock, and one
//! method per Gmsh call SimpleSim needs.
//!
//! Adapted from FEASolver's `fea-gmsh`. This is the only module (besides `ffi`) that
//! contains `unsafe`; each block says why it is sound.
//!
//! The library is searched for in this order:
//! 1. `SIMPLESIM_GMSH`: the library file, or a folder containing it;
//! 2. next to the executable, or in a `gmsh` or `gmsh/lib` folder there (how a packaged
//!    SimpleSim ships it);
//! 3. `third_party/gmsh/lib` in the source tree (where `scripts/fetch-gmsh.*` puts it),
//!    found from the executable's folder or from where the crate was compiled;
//! 4. the system's library search path.

#![allow(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::MeshError;
use crate::ffi::{Api, library_names};

static API: OnceLock<Result<Api, String>> = OnceLock::new();
/// What the process-wide Gmsh lock protects.
struct State {
    /// Whether Gmsh has been initialised.
    initialised: bool,
    /// Fingerprint of the CAD file the Gmsh model currently holds, if the Measure tool
    /// loaded it (see [`Session::loaded_key`]).
    loaded: Option<u64>,
}

/// The process-wide Gmsh lock.
static LOCK: Mutex<State> = Mutex::new(State {
    initialised: false,
    loaded: None,
});

/// Set by [`shutdown`], under the Gmsh lock.
static CLOSED: AtomicBool = AtomicBool::new(false);

/// Waits for the thread that is using Gmsh, if any, and lets no thread use it again. Call it
/// when the program is about to end: see [`crate::background`].
pub fn shutdown() {
    let _lock = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    CLOSED.store(true, Ordering::SeqCst);
}

/// Waits until no thread is using Gmsh (takes the Gmsh lock and lets go of it again).
///
/// Call it before the program exits: a background thread that is still inside Gmsh or
/// OpenCASCADE when the process shuts down can crash it. It does not start Gmsh and
/// returns at once when Gmsh was never used.
pub fn wait_idle() {
    drop(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
}

fn candidates() -> Vec<PathBuf> {
    let names = library_names();
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(v) = std::env::var_os("SIMPLESIM_GMSH") {
        let p = PathBuf::from(v);
        if p.is_file() {
            out.push(p);
        } else {
            dirs.push(p.clone());
            dirs.push(p.join("lib"));
        }
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        dirs.push(exe_dir.join("gmsh").join("lib"));
        dirs.push(exe_dir.join("gmsh"));
        // A development build in <repo>/target/<profile>[/deps]: find the source tree
        // from the executable, which still works after the repository is moved.
        for up in exe_dir.ancestors().skip(1).take(3) {
            dirs.push(up.join("third_party").join("gmsh").join("lib"));
        }
        dirs.push(exe_dir);
    }
    if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) {
        dirs.push(root.join("third_party").join("gmsh").join("lib"));
    }
    for d in &dirs {
        for n in &names {
            let p = d.join(n);
            if p.is_file() {
                out.push(p);
            }
        }
    }
    // Bare names: let the operating system search its library path.
    out.extend(names.iter().map(PathBuf::from));
    out
}

fn api() -> Result<&'static Api, MeshError> {
    API.get_or_init(|| {
        let mut tried = Vec::new();
        for c in candidates() {
            // SAFETY: the candidates are files named like the Gmsh library.
            match unsafe { Api::load(&c) } {
                Ok(api) => return Ok(api),
                Err(e) => tried.push(e),
            }
        }
        Err(tried.join("; "))
    })
    .as_ref()
    .map_err(|e| MeshError::NotFound(e.clone()))
}

/// Whether the Gmsh library can be loaded.
pub fn is_available() -> bool {
    api().is_ok()
}

/// Path of the loaded Gmsh library.
pub fn library_path() -> Result<PathBuf, MeshError> {
    Ok(api()?.path.clone())
}

/// Turn a Gmsh error code into an error carrying Gmsh's last error message.
fn check(api: &Api, ierr: c_int) -> Result<(), MeshError> {
    if ierr == 0 {
        return Ok(());
    }
    let mut msg: *mut c_char = std::ptr::null_mut();
    let mut e2: c_int = 0;
    // SAFETY: Gmsh allocates the string; `take_string` copies and frees it.
    let text = unsafe {
        (api.last_error)(&mut msg, &mut e2);
        take_string(api, msg)
    };
    Err(MeshError::Gmsh(if text.is_empty() {
        format!("error code {ierr}")
    } else {
        text
    }))
}

/// Copy a Gmsh-allocated C string and free it.
///
/// # Safety
/// `p` is null or a NUL-terminated string allocated by Gmsh.
unsafe fn take_string(api: &Api, p: *mut c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: see the function's contract.
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    // SAFETY: `p` came from Gmsh, whose allocator `gmshFree` matches.
    unsafe { (api.free)(p.cast()) };
    s
}

fn cstr(s: &str) -> Result<CString, MeshError> {
    CString::new(s).map_err(|_| MeshError::Input(format!("text contains a NUL byte: {s:?}")))
}

/// The result of [`Session::occ_fragment`]: every (dim, tag) pair, and what each input
/// became.
pub type Mapped = (Vec<(i32, i32)>, Vec<Vec<(i32, i32)>>);

/// Exclusive access to the (global) Gmsh model. Dropping it releases the lock.
pub struct Session {
    api: &'static Api,
    guard: MutexGuard<'static, State>,
    /// Whether a caller keeps the log.
    logging: bool,
    /// Lines of that log that [`Session::optimise_curved`] has dealt with, by their place.
    dealt_with: BTreeSet<usize>,
}

/// What [`Session::optimise_curved`] makes of the errors that Gmsh logged.
#[derive(Debug, PartialEq)]
enum Logged {
    /// None.
    Nothing,
    /// Only that the optimiser of curved elements did not reach its limit.
    PoorShapes,
    /// Another one: its text, and its place among the lines.
    Failed(String, usize),
}

/// Whether Gmsh optimises curved elements after a mesh.
const OPTIMISE_CURVED: &str = "Mesh.HighOrderOptimize";
/// Gmsh's numbers for tetrahedra with 10 nodes and triangles with 6.
const TET10: i32 = 11;
const TRI6: i32 = 9;

/// Added to the notes of a mesh whose curved elements are poor but can be calculated with.
pub const POOR_SHAPES_NOTE: &str = "Some curved elements have a poor shape, so the results near them are less exact. A smaller \
     element size there gives better ones.";
/// Why a mesh is refused.
pub const FOLDED_ELEMENTS: &str = "Some curved elements would be folded over, because they are too large for the curved faces of \
     the part. Use a smaller element size, or draft elements.";

/// The lines Gmsh writes when its optimiser of curved elements stays below its limit.
const POOR_SHAPES: [&str; 2] = [
    "Failed to reach critical value",
    "Optimization failed (some measures below critical value)",
];
/// The start of the lines of the summary that Gmsh writes as errors after any error.
const SUMMARY: [&str; 3] = ["---", "Mesh generation error summary", "Check the full log"];

/// Whether a line of the log is an error, and its text.
fn error_text(line: &str) -> Option<&str> {
    let text = line.strip_prefix("Error")?;
    Some(text.trim_start_matches([' ', ':']).trim_end())
}

/// What to do with a mesh that the optimiser of curved elements left below its limit, by the smallest Jacobian: a note, or
/// a refusal if an element is folded over somewhere that the solver looks at.
fn judge(smallest: f64) -> Result<&'static str, MeshError> {
    // Also not if it is not a number.
    if smallest > 0.0 {
        Ok(POOR_SHAPES_NOTE)
    } else {
        Err(MeshError::Input(FOLDED_ELEMENTS.into()))
    }
}

fn sort_errors(lines: &[String]) -> Logged {
    let count = |t: &str| {
        // "2 errors", "1 warning"
        let mut words = t.split_whitespace();
        words.next().is_some_and(|w| w.parse::<u32>().is_ok())
            && (words.next()).is_some_and(|w| w.starts_with("error") || w.starts_with("warning"))
            && words.next().is_none()
    };
    let mut first: Option<(&str, usize)> = None;
    let mut poor = false;
    for (i, text) in (lines.iter().enumerate()).filter_map(|(i, l)| Some((i, error_text(l)?))) {
        if POOR_SHAPES.iter().any(|p| text.starts_with(p)) {
            poor = true;
        } else if !(SUMMARY.iter().any(|p| text.starts_with(p)) || count(text)) {
            return Logged::Failed(text.to_owned(), i);
        } else {
            first = first.or(Some((text, i)));
        }
    }
    match first {
        _ if poor => Logged::PoorShapes,
        Some((text, i)) => Logged::Failed(text.to_owned(), i),
        None => Logged::Nothing,
    }
}

impl Session {
    /// Take the Gmsh lock, loading and initialising Gmsh the first time.
    pub fn new() -> Result<Session, MeshError> {
        let api = api()?;
        let mut guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
        if CLOSED.load(Ordering::SeqCst) {
            return Err(MeshError::Gmsh("SimpleSim is closing".into()));
        }
        let first = !guard.initialised;
        if first {
            let mut ierr: c_int = 0;
            // SAFETY: no arguments, don't read config files, don't run the GUI.
            unsafe { (api.initialize)(0, std::ptr::null_mut(), 0, 0, &mut ierr) };
            check(api, ierr)?;
            guard.initialised = true;
        }
        let mut s = Session {
            api,
            guard,
            logging: false,
            dealt_with: BTreeSet::new(),
        };
        if first {
            s.set_number("General.Terminal", 0.0)?;
        }
        Ok(s)
    }

    fn check(&self, ierr: c_int) -> Result<(), MeshError> {
        check(self.api, ierr)
    }

    fn take_string(&self, p: *mut c_char) -> String {
        // SAFETY: every caller passes a pointer Gmsh just returned (or null).
        unsafe { take_string(self.api, p) }
    }

    /// Copy a Gmsh-allocated array and free it.
    ///
    /// # Safety
    /// `p` is null or points to `n` valid `T`s allocated by Gmsh.
    unsafe fn take_vec<T: Copy>(&self, p: *mut T, n: usize) -> Vec<T> {
        if p.is_null() {
            return Vec::new();
        }
        // SAFETY: see the function's contract.
        let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
        // SAFETY: `p` came from Gmsh.
        unsafe { (self.api.free)(p.cast()) };
        v
    }

    /// Shut Gmsh down and start it afresh. Needed after a failed STEP read: the
    /// OpenCASCADE STEP parser keeps its error state and refuses every later file
    /// until Gmsh is re-initialised.
    pub fn reset(&mut self) -> Result<(), MeshError> {
        self.guard.loaded = None;
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter; no model data is kept.
        unsafe { (self.api.finalize)(&mut ierr) };
        self.check(ierr)?;
        // SAFETY: as in `Session::new`.
        unsafe { (self.api.initialize)(0, std::ptr::null_mut(), 0, 0, &mut ierr) };
        self.check(ierr)?;
        self.set_number("General.Terminal", 0.0)
    }

    /// Fingerprint of the CAD file the model holds, if [`Session::set_loaded_key`] said so
    /// and nothing has cleared the model since. Every user of Gmsh clears the model before
    /// loading its own, which is what keeps this honest.
    pub fn loaded_key(&self) -> Option<u64> {
        self.guard.loaded
    }

    /// Records that the model now holds the CAD file with this fingerprint.
    pub fn set_loaded_key(&mut self, key: u64) {
        self.guard.loaded = Some(key);
    }

    /// Position of a CAD corner (dim 0), from the corner itself.
    pub fn point_position(&mut self, tag: i32) -> Result<[f64; 3], MeshError> {
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: no parameters (a point has none); Gmsh fills `p` with `n` doubles.
        unsafe { (self.api.get_value)(0, tag, std::ptr::null(), 0, &mut p, &mut n, &mut ierr) };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        match v.as_slice() {
            [x, y, z, ..] => Ok([*x, *y, *z]),
            _ => Err(MeshError::Gmsh(format!("corner {tag} has no position"))),
        }
    }

    /// Remove the current model.
    pub fn clear(&mut self) -> Result<(), MeshError> {
        self.guard.loaded = None;
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        unsafe { (self.api.clear)(&mut ierr) };
        self.check(ierr)
    }

    /// Open a file (CAD or mesh).
    pub fn open(&mut self, path: &Path) -> Result<(), MeshError> {
        let p = cstr(&path.to_string_lossy())?;
        let mut ierr = 0;
        // SAFETY: `p` is a valid C string for the duration of the call.
        unsafe { (self.api.open)(p.as_ptr(), &mut ierr) };
        self.check(ierr)
    }

    /// Write the model to a file (format from the extension).
    pub fn write(&mut self, path: &Path) -> Result<(), MeshError> {
        let p = cstr(&path.to_string_lossy())?;
        let mut ierr = 0;
        // SAFETY: `p` is a valid C string for the duration of the call.
        unsafe { (self.api.write)(p.as_ptr(), &mut ierr) };
        self.check(ierr)
    }

    /// Set a numeric Gmsh option.
    pub fn set_number(&mut self, name: &str, value: f64) -> Result<(), MeshError> {
        let n = cstr(name)?;
        let mut ierr = 0;
        // SAFETY: `n` is a valid C string for the duration of the call.
        unsafe { (self.api.option_set_number)(n.as_ptr(), value, &mut ierr) };
        self.check(ierr)
    }

    /// Set a text Gmsh option.
    pub fn set_string(&mut self, name: &str, value: &str) -> Result<(), MeshError> {
        let (n, v) = (cstr(name)?, cstr(value)?);
        let mut ierr = 0;
        // SAFETY: both are valid C strings for the duration of the call.
        unsafe { (self.api.option_set_string)(n.as_ptr(), v.as_ptr(), &mut ierr) };
        self.check(ierr)
    }

    /// Read a numeric Gmsh option.
    pub fn option_number(&mut self, name: &str) -> Result<f64, MeshError> {
        let n = cstr(name)?;
        let (mut out, mut ierr) = (0.0, 0);
        // SAFETY: `n` is a valid C string; Gmsh writes one number into `out`.
        unsafe { (self.api.option_get_number)(n.as_ptr(), &mut out, &mut ierr) };
        self.check(ierr)?;
        Ok(out)
    }

    /// Read a text Gmsh option.
    pub fn option_string(&mut self, name: &str) -> Result<String, MeshError> {
        let n = cstr(name)?;
        let mut out: *mut c_char = std::ptr::null_mut();
        let mut ierr = 0;
        // SAFETY: `n` is valid; Gmsh writes a new string into `out`.
        unsafe { (self.api.option_get_string)(n.as_ptr(), &mut out, &mut ierr) };
        let s = self.take_string(out);
        self.check(ierr)?;
        Ok(s)
    }

    /// Model entities of dimension `dim` (-1: all) as (dim, tag) pairs.
    pub fn entities(&mut self, dim: i32) -> Result<Vec<(i32, i32)>, MeshError> {
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: Gmsh fills `p` with an array of `n` ints.
        unsafe { (self.api.get_entities)(&mut p, &mut n, dim, &mut ierr) };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect())
    }

    /// Gmsh's name for the kind of entity ("Plane", "Cylinder", ...).
    pub fn entity_type(&mut self, dim: i32, tag: i32) -> Result<String, MeshError> {
        let (mut p, mut ierr) = (std::ptr::null_mut(), 0);
        // SAFETY: Gmsh writes a new string into `p`.
        unsafe { (self.api.get_type)(dim, tag, &mut p, &mut ierr) };
        let s = self.take_string(p);
        self.check(ierr)?;
        Ok(s)
    }

    /// The name the CAD file gives the entity, with the names of what it is part of before
    /// it ("Shapes/Machine/Plate"); empty when there is none.
    pub fn entity_name(&mut self, dim: i32, tag: i32) -> Result<String, MeshError> {
        let (mut p, mut ierr) = (std::ptr::null_mut(), 0);
        // SAFETY: Gmsh writes a new string into `p`.
        unsafe { (self.api.get_entity_name)(dim, tag, &mut p, &mut ierr) };
        let s = self.take_string(p);
        self.check(ierr)?;
        Ok(s)
    }

    /// Bounding box (min, max) of an entity, or of the whole model with (-1, -1).
    pub fn bounding_box(&mut self, dim: i32, tag: i32) -> Result<([f64; 3], [f64; 3]), MeshError> {
        let mut b = [0.0f64; 6];
        let mut ierr = 0;
        let [x0, y0, z0, x1, y1, z1] = &mut b;
        // SAFETY: six distinct valid f64 out-parameters.
        unsafe { (self.api.get_bounding_box)(dim, tag, x0, y0, z0, x1, y1, z1, &mut ierr) };
        self.check(ierr)?;
        Ok(([b[0], b[1], b[2]], [b[3], b[4], b[5]]))
    }

    /// Generate the mesh up to dimension `dim`. `notes`: gets a plain-English note if curved elements have a poor shape.
    ///
    /// Gmsh raises its errors as C++ exceptions. Its optimiser of curved elements (`Mesh.HighOrderOptimize` 1) does so
    /// inside a parallel loop, which no exception may leave: the whole program was stopped, with one thread too. So the
    /// optimiser is called by itself here, which gives the same mesh, see [`Session::optimise_curved`]. The rest keeps
    /// its exceptions: without them Gmsh goes on for minutes after some errors ("Identical points").
    pub fn generate(&mut self, dim: i32, notes: &mut Vec<String>) -> Result<(), MeshError> {
        let curved = self.option_number("Mesh.ElementOrder")? > 1.0
            && self.option_number(OPTIMISE_CURVED)? == 1.0;
        if curved {
            self.set_number(OPTIMISE_CURVED, 0.0)?;
        }
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        unsafe { (self.api.mesh_generate)(dim, &mut ierr) };
        // First, as another call can change Gmsh's last error.
        let made = self.check(ierr);
        if curved {
            made.and(self.set_number(OPTIMISE_CURVED, 1.0))?;
            return self.optimise_curved(notes);
        }
        made
    }

    /// Gmsh's optimiser of curved elements. During it Gmsh only writes its errors down (`General.AbortOnError` 1), and they
    /// are read from the log here. If it did not reach its limit there is a mesh all the same, and the mesh decides: one with
    /// folded elements is refused ([`crate::quality::smallest_jacobian`]), else a note tells of the poor ones.
    fn optimise_curved(&mut self, notes: &mut Vec<String>) -> Result<(), MeshError> {
        let own_log = !self.logging;
        if own_log {
            self.logger_start()?;
        }
        let before = self.logged().len();
        let result = self.optimise_logged();
        let lines = self.logged().split_off(before);
        let sorted = sort_errors(&lines);
        let kept = match &sorted {
            Logged::Failed(_, i) => Some(*i),
            _ => None,
        };
        let gone = (lines.iter().enumerate())
            .filter(|(i, l)| error_text(l).is_some() && Some(*i) != kept)
            .map(|(i, _)| before + i);
        self.dealt_with.extend(gone);
        if own_log {
            self.logger_take();
        }
        if let Logged::Failed(text, _) = sorted {
            return Err(MeshError::Gmsh(text));
        }
        result?;
        if sorted == Logged::PoorShapes {
            notes.push(judge(self.smallest_jacobian()?)?.to_owned());
        }
        Ok(())
    }

    /// The call itself, with `General.AbortOnError` 1 for it alone.
    fn optimise_logged(&mut self) -> Result<(), MeshError> {
        self.set_number("General.AbortOnError", 1.0)?;
        let mut ierr = 0;
        // SAFETY: the method is a valid C string; no entities are given (all of them), so none are read; `ierr` is an
        // error out-parameter.
        unsafe {
            let method = c"HighOrder".as_ptr();
            (self.api.mesh_optimize)(method, 0, 1, std::ptr::null(), 0, &mut ierr);
        }
        let made = self.check(ierr);
        // 2, an exception, is what the API of Gmsh starts with.
        let back = self.set_number("General.AbortOnError", 2.0);
        made.and(back)
    }

    /// The smallest Jacobian of all curved elements ([`crate::quality::smallest_jacobian`]); not a number if one has none.
    fn smallest_jacobian(&mut self) -> Result<f64, MeshError> {
        let (tags, coords) = self.nodes()?;
        let xyz: HashMap<usize, [f64; 3]> = tags.into_iter().zip(coords).collect();
        let missing = || MeshError::Gmsh("a node of the mesh has no position".into());
        let mut smallest = f64::INFINITY;
        for (element, nodes) in [(TET10, 10), (TRI6, 6)] {
            for e in self.element_nodes(element, -1)?.chunks_exact(nodes) {
                let at = |i: &usize| xyz.get(i).copied();
                let x: Vec<[f64; 3]> =
                    (e.iter().map(at).collect::<Option<_>>()).ok_or_else(missing)?;
                let own = crate::quality::smallest_jacobian(&x).unwrap_or(f64::NAN);
                if own.is_nan() {
                    return Ok(own);
                }
                smallest = smallest.min(own);
            }
        }
        Ok(smallest)
    }

    /// All mesh nodes: (tags, coordinates).
    pub fn nodes(&mut self) -> Result<(Vec<usize>, Vec<[f64; 3]>), MeshError> {
        let (mut tags, mut nt) = (std::ptr::null_mut(), 0usize);
        let (mut xyz, mut nx) = (std::ptr::null_mut(), 0usize);
        let (mut par, mut np) = (std::ptr::null_mut(), 0usize);
        let mut ierr = 0;
        // SAFETY: Gmsh fills the three arrays and their lengths; we free each below.
        unsafe {
            (self.api.mesh_get_nodes)(
                &mut tags, &mut nt, &mut xyz, &mut nx, &mut par, &mut np, -1, -1, 0, 0, &mut ierr,
            )
        };
        // SAFETY: each pointer/length pair was just set by Gmsh.
        let (tags, xyz) = unsafe { (self.take_vec(tags, nt), self.take_vec(xyz, nx)) };
        // SAFETY: as above (parametric coordinates are unused).
        let _ = unsafe { self.take_vec(par, np) };
        self.check(ierr)?;
        Ok((tags, xyz.as_chunks::<3>().0.to_vec()))
    }

    /// Node tags of all elements of `element_type` on entity `tag` (-1: all entities),
    /// flattened (`nodes_per_element` per element).
    pub fn element_nodes(&mut self, element_type: i32, tag: i32) -> Result<Vec<usize>, MeshError> {
        let (mut et, mut ne) = (std::ptr::null_mut(), 0usize);
        let (mut nodes, mut nn) = (std::ptr::null_mut(), 0usize);
        let mut ierr = 0;
        // SAFETY: Gmsh fills both arrays and their lengths; we free each below.
        unsafe {
            (self.api.mesh_get_elements_by_type)(
                element_type,
                &mut et,
                &mut ne,
                &mut nodes,
                &mut nn,
                tag,
                0,
                1,
                &mut ierr,
            )
        };
        // SAFETY: each pointer/length pair was just set by Gmsh.
        let _ = unsafe { self.take_vec(et, ne) };
        // SAFETY: as above.
        let nodes = unsafe { self.take_vec(nodes, nn) };
        self.check(ierr)?;
        Ok(nodes)
    }

    /// Unit normals of surface `tag` at parametric points `uv` (u, v pairs).
    pub fn normals(&mut self, tag: i32, uv: &[[f64; 2]]) -> Result<Vec<[f64; 3]>, MeshError> {
        let flat: Vec<f64> = uv.iter().flatten().copied().collect();
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `flat` is valid for `flat.len()` reads; Gmsh fills `p`/`n`.
        unsafe { (self.api.get_normal)(tag, flat.as_ptr(), flat.len(), &mut p, &mut n, &mut ierr) };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<3>().0.to_vec())
    }

    /// Points of a curve (`dim` 1) with parametric coordinates `t` (one number each).
    pub fn curve_points(&mut self, tag: i32, t: &[f64]) -> Result<Vec<[f64; 3]>, MeshError> {
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `t` is valid for `t.len()` reads; Gmsh fills `p`/`n`.
        unsafe { (self.api.get_value)(1, tag, t.as_ptr(), t.len(), &mut p, &mut n, &mut ierr) };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<3>().0.to_vec())
    }

    /// For each point the nearest one on curve `tag`: its parameter and position.
    pub fn closest_on_curve(
        &mut self,
        tag: i32,
        points: &[[f64; 3]],
    ) -> Result<Vec<(f64, [f64; 3])>, MeshError> {
        let flat = points.as_flattened();
        let (mut p, mut np, mut t, mut nt, mut ierr) = (
            std::ptr::null_mut(),
            0usize,
            std::ptr::null_mut(),
            0usize,
            0,
        );
        // SAFETY: `flat` is valid for `flat.len()` reads; Gmsh fills both arrays and
        // their lengths; we free each below.
        unsafe {
            (self.api.get_closest_point)(
                1,
                tag,
                flat.as_ptr(),
                flat.len(),
                &mut p,
                &mut np,
                &mut t,
                &mut nt,
                &mut ierr,
            )
        };
        // SAFETY: each pointer/length pair was just set by Gmsh.
        let p = unsafe { self.take_vec(p, np) };
        // SAFETY: as above. The parameters are not used: Gmsh 4.13.1 gives the right
        // points of a curve but leaves its parameters unset (found by test).
        let _ = unsafe { self.take_vec(t, nt) };
        self.check(ierr)?;
        let (mut t, mut nt) = (std::ptr::null_mut(), 0usize);
        // SAFETY: `p` is valid for `p.len()` reads; Gmsh fills `t`/`nt`.
        unsafe {
            (self.api.get_parametrization)(1, tag, p.as_ptr(), p.len(), &mut t, &mut nt, &mut ierr)
        };
        // SAFETY: `t`/`nt` were just set by Gmsh.
        let t = unsafe { self.take_vec(t, nt) };
        self.check(ierr)?;
        Ok(t.into_iter()
            .zip(p.as_chunks::<3>().0.iter().copied())
            .collect())
    }

    /// The (u, v) of the points `t` of curve `tag` on `surface`, whose border it is.
    pub fn curve_on_surface(
        &mut self,
        tag: i32,
        t: &[f64],
        surface: i32,
    ) -> Result<Vec<[f64; 2]>, MeshError> {
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `t` is valid for `t.len()` reads; Gmsh fills `p`/`n`.
        unsafe {
            (self.api.reparametrize_on_surface)(
                1,
                tag,
                t.as_ptr(),
                t.len(),
                surface,
                &mut p,
                &mut n,
                0,
                &mut ierr,
            )
        };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<2>().0.to_vec())
    }

    /// The derivative of curve `tag` at parameters `t` (its direction, not a unit vector).
    pub fn curve_directions(&mut self, tag: i32, t: &[f64]) -> Result<Vec<[f64; 3]>, MeshError> {
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `t` is valid for `t.len()` reads; Gmsh fills `p`/`n`.
        unsafe {
            (self.api.get_derivative)(1, tag, t.as_ptr(), t.len(), &mut p, &mut n, &mut ierr)
        };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<3>().0.to_vec())
    }

    /// Parametric range (start, end) of curve `tag`.
    pub fn curve_bounds(&mut self, tag: i32) -> Result<(f64, f64), MeshError> {
        let (mut lo, mut nlo, mut hi, mut nhi, mut ierr) = (
            std::ptr::null_mut(),
            0usize,
            std::ptr::null_mut(),
            0usize,
            0,
        );
        // SAFETY: Gmsh fills both arrays and lengths; we free each below.
        unsafe {
            (self.api.get_parametrization_bounds)(
                1, tag, &mut lo, &mut nlo, &mut hi, &mut nhi, &mut ierr,
            )
        };
        // SAFETY: each pointer/length pair was just set by Gmsh.
        let (lo, hi) = unsafe { (self.take_vec(lo, nlo), self.take_vec(hi, nhi)) };
        self.check(ierr)?;
        match (lo.first(), hi.first()) {
            (Some(a), Some(b)) => Ok((*a, *b)),
            _ => Err(MeshError::Gmsh(
                "Gmsh gave no parametric range for an edge".into(),
            )),
        }
    }

    /// The (dim, tag) entities on the boundary of entity (`dim`, `tag`). With
    /// `oriented`, each tag is negative when the boundary entity is used backwards (a
    /// seam edge on a cylinder appears twice, once each way).
    pub fn boundary(
        &mut self,
        dim: i32,
        tag: i32,
        oriented: bool,
    ) -> Result<Vec<(i32, i32)>, MeshError> {
        let input = [dim, tag];
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `input` holds one (dim, tag) pair; Gmsh fills `p`/`n`.
        unsafe {
            (self.api.get_boundary)(
                input.as_ptr(),
                input.len(),
                &mut p,
                &mut n,
                0,
                c_int::from(oriented),
                0,
                &mut ierr,
            )
        };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect())
    }

    /// Exact shortest distance between two OpenCASCADE entities, with the closest point
    /// on each: (distance, point on the first, point on the second).
    pub fn occ_distance(
        &mut self,
        a: (i32, i32),
        b: (i32, i32),
    ) -> Result<(f64, [f64; 3], [f64; 3]), MeshError> {
        let (mut d, mut ierr) = (0.0, 0);
        let (mut x1, mut y1, mut z1, mut x2, mut y2, mut z2) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        // SAFETY: valid out-parameters.
        unsafe {
            (self.api.occ_get_distance)(
                a.0, a.1, b.0, b.1, &mut d, &mut x1, &mut y1, &mut z1, &mut x2, &mut y2, &mut z2,
                &mut ierr,
            )
        };
        self.check(ierr)?;
        Ok((d, [x1, y1, z1], [x2, y2, z2]))
    }

    /// For each point the nearest one on the surface that face `tag` is a piece of (it can lie
    /// outside the outline of the face: see [`Session::is_on_surface`]).
    pub fn closest_on_surface(
        &mut self,
        tag: i32,
        points: &[[f64; 3]],
    ) -> Result<Vec<[f64; 3]>, MeshError> {
        let flat = points.as_flattened();
        let (mut p, mut np) = (std::ptr::null_mut(), 0usize);
        let (mut t, mut nt, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `flat` is valid for `flat.len()` reads; Gmsh fills both arrays and
        // their lengths; we free each below.
        unsafe {
            (self.api.get_closest_point)(
                2,
                tag,
                flat.as_ptr(),
                flat.len(),
                &mut p,
                &mut np,
                &mut t,
                &mut nt,
                &mut ierr,
            )
        };
        // SAFETY: each pointer/length pair was just set by Gmsh.
        let (p, _) = unsafe { (self.take_vec(p, np), self.take_vec(t, nt)) };
        self.check(ierr)?;
        let out = p.as_chunks::<3>().0.to_vec();
        if out.len() != points.len() {
            return Err(MeshError::Gmsh(
                "the nearest points on a face could not be found".into(),
            ));
        }
        Ok(out)
    }

    /// Parameters (u, v) of points on surface `tag`.
    pub fn surface_parameters(
        &mut self,
        tag: i32,
        points: &[[f64; 3]],
    ) -> Result<Vec<[f64; 2]>, MeshError> {
        let flat = points.as_flattened();
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `flat` is valid for `flat.len()` reads; Gmsh fills `p`/`n`.
        unsafe {
            (self.api.get_parametrization)(
                2,
                tag,
                flat.as_ptr(),
                flat.len(),
                &mut p,
                &mut n,
                &mut ierr,
            )
        };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<2>().0.to_vec())
    }

    /// How much area a unit of parameter area covers at each `uv`: |∂x/∂u × ∂x/∂v|.
    pub fn surface_stretch(&mut self, tag: i32, uv: &[[f64; 2]]) -> Result<Vec<f64>, MeshError> {
        let flat = uv.as_flattened();
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `flat` is valid for `flat.len()` reads; Gmsh fills `p`/`n`.
        unsafe {
            (self.api.get_derivative)(2, tag, flat.as_ptr(), flat.len(), &mut p, &mut n, &mut ierr)
        };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok((v.as_chunks::<6>().0.iter())
            .map(|d| crate::fit::norm(crate::fit::cross([d[0], d[1], d[2]], [d[3], d[4], d[5]])))
            .collect())
    }

    /// Whether `point`, which lies on the surface of face `tag`, is inside its outline.
    pub fn is_on_surface(&mut self, tag: i32, point: [f64; 3]) -> Result<bool, MeshError> {
        let mut ierr = 0;
        // SAFETY: `point` is valid for 3 reads.
        let r = unsafe { (self.api.is_inside)(2, tag, point.as_ptr(), 3, 0, &mut ierr) };
        self.check(ierr)?;
        Ok(r != 0)
    }

    /// Points of surface `tag` at parametric points `uv`.
    pub fn surface_points(
        &mut self,
        tag: i32,
        uv: &[[f64; 2]],
    ) -> Result<Vec<[f64; 3]>, MeshError> {
        let flat: Vec<f64> = uv.iter().flatten().copied().collect();
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `flat` is valid for `flat.len()` reads; Gmsh fills `p`/`n`.
        unsafe {
            (self.api.get_value)(2, tag, flat.as_ptr(), flat.len(), &mut p, &mut n, &mut ierr)
        };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let v = unsafe { self.take_vec(p, n) };
        self.check(ierr)?;
        Ok(v.as_chunks::<3>().0.to_vec())
    }

    /// Parametric bounds of surface `tag`: ((umin, vmin), (umax, vmax)).
    pub fn parametrization_bounds(&mut self, tag: i32) -> Result<([f64; 2], [f64; 2]), MeshError> {
        let (mut lo, mut nlo, mut hi, mut nhi, mut ierr) = (
            std::ptr::null_mut(),
            0usize,
            std::ptr::null_mut(),
            0usize,
            0,
        );
        // SAFETY: Gmsh fills both arrays and lengths; we free each below.
        unsafe {
            (self.api.get_parametrization_bounds)(
                2, tag, &mut lo, &mut nlo, &mut hi, &mut nhi, &mut ierr,
            )
        };
        // SAFETY: each pointer/length pair was just set by Gmsh.
        let (lo, hi) = unsafe { (self.take_vec(lo, nlo), self.take_vec(hi, nhi)) };
        self.check(ierr)?;
        match (lo.as_slice(), hi.as_slice()) {
            ([a, b, ..], [c, d, ..]) => Ok(([*a, *b], [*c, *d])),
            _ => Err(MeshError::Gmsh(
                "Gmsh gave no parametric bounds for a face".into(),
            )),
        }
    }

    /// Whether `point` is inside volume `tag`.
    pub fn is_inside(&mut self, tag: i32, point: [f64; 3]) -> Result<bool, MeshError> {
        let mut ierr = 0;
        // SAFETY: `point` is valid for 3 reads.
        let r = unsafe { (self.api.is_inside)(3, tag, point.as_ptr(), 3, 0, &mut ierr) };
        self.check(ierr)?;
        Ok(r != 0)
    }

    /// Area of a CAD surface (mm² when the model is in mm).
    pub fn occ_mass(&mut self, dim: i32, tag: i32) -> Result<f64, MeshError> {
        let (mut m, mut ierr) = (0.0, 0);
        // SAFETY: valid out-parameters.
        unsafe { (self.api.occ_get_mass)(dim, tag, &mut m, &mut ierr) };
        self.check(ierr)?;
        Ok(m)
    }

    /// Centre of mass (centre of area for a surface) of a CAD entity.
    pub fn occ_center_of_mass(&mut self, dim: i32, tag: i32) -> Result<[f64; 3], MeshError> {
        let (mut x, mut y, mut z, mut ierr) = (0.0, 0.0, 0.0, 0);
        // SAFETY: valid out-parameters.
        unsafe { (self.api.occ_get_center_of_mass)(dim, tag, &mut x, &mut y, &mut z, &mut ierr) };
        self.check(ierr)?;
        Ok([x, y, z])
    }

    /// Add an OpenCASCADE box (used to build test geometry).
    pub fn occ_add_box(&mut self, o: [f64; 3], size: [f64; 3]) -> Result<i32, MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        let t = unsafe {
            (self.api.occ_add_box)(o[0], o[1], o[2], size[0], size[1], size[2], -1, &mut ierr)
        };
        self.check(ierr)?;
        Ok(t)
    }

    /// Add an OpenCASCADE cylinder (used to build test geometry).
    pub fn occ_add_cylinder(
        &mut self,
        base: [f64; 3],
        axis: [f64; 3],
        radius: f64,
    ) -> Result<i32, MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        let t = unsafe {
            (self.api.occ_add_cylinder)(
                base[0],
                base[1],
                base[2],
                axis[0],
                axis[1],
                axis[2],
                radius,
                -1,
                std::f64::consts::TAU,
                &mut ierr,
            )
        };
        self.check(ierr)?;
        Ok(t)
    }

    /// Add an OpenCASCADE sphere (a full sphere: the angle arguments are Gmsh's defaults).
    pub fn occ_add_sphere(&mut self, centre: [f64; 3], radius: f64) -> Result<i32, MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter. `angle1` and `angle2` are the
        // latitude limits (-pi/2, pi/2) and `angle3` the longitude span (2 pi), as in
        // the Gmsh reference manual, `gmsh.model.occ.addSphere`.
        let t = unsafe {
            (self.api.occ_add_sphere)(
                centre[0],
                centre[1],
                centre[2],
                radius,
                -1,
                -std::f64::consts::FRAC_PI_2,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::TAU,
                &mut ierr,
            )
        };
        self.check(ierr)?;
        Ok(t)
    }

    /// Boolean operation of two OpenCASCADE solids: removes both inputs and returns the
    /// tags of the resulting solids (`kind` 0 = cut, 1 = fuse, 2 = intersect, 3 = fragment:
    /// every piece of both shapes).
    pub fn occ_boolean(&mut self, kind: u8, object: i32, tool: i32) -> Result<Vec<i32>, MeshError> {
        let out = self.occ_boolean_entities(kind, &[(3, object)], &[(3, tool)], true, true)?;
        Ok(out
            .into_iter()
            .filter(|(d, _)| *d == 3)
            .map(|(_, t)| t)
            .collect())
    }

    /// Boolean operation of OpenCASCADE entities of any dimension (`kind` as in
    /// [`Session::occ_boolean`]); returns every resulting (dim, tag) pair. The inputs are
    /// removed only when `remove_object` / `remove_tool` say so. For example the common
    /// part of a solid and a flat surface is the piece of the surface inside the solid.
    pub fn occ_boolean_entities(
        &mut self,
        kind: u8,
        objects: &[(i32, i32)],
        tools: &[(i32, i32)],
        remove_object: bool,
        remove_tool: bool,
    ) -> Result<Vec<(i32, i32)>, MeshError> {
        let out = self.occ_boolean_mapped(kind, objects, tools, remove_object, remove_tool)?;
        Ok(out.0)
    }

    /// Every piece of `objects` and `tools` when they cut each other (Gmsh's fragment;
    /// both are removed): the resulting (dim, tag) pairs, and for each input, in order,
    /// what it became. Gmsh's list is only reliable for inputs that really were cut.
    pub fn occ_fragment(
        &mut self,
        objects: &[(i32, i32)],
        tools: &[(i32, i32)],
    ) -> Result<Mapped, MeshError> {
        self.occ_boolean_mapped(3, objects, tools, true, true)
    }

    fn occ_boolean_mapped(
        &mut self,
        kind: u8,
        objects: &[(i32, i32)],
        tools: &[(i32, i32)],
        remove_object: bool,
        remove_tool: bool,
    ) -> Result<Mapped, MeshError> {
        let op = match kind {
            0 => self.api.occ_cut,
            1 => self.api.occ_fuse,
            3 => self.api.occ_fragment,
            _ => self.api.occ_intersect,
        };
        let obj: Vec<c_int> = objects.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let tl: Vec<c_int> = tools.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let mut out: *mut c_int = std::ptr::null_mut();
        let mut out_n: usize = 0;
        let mut map: *mut *mut c_int = std::ptr::null_mut();
        let mut map_n: *mut usize = std::ptr::null_mut();
        let mut map_nn: usize = 0;
        let mut ierr = 0;
        // SAFETY: `obj` and `tl` hold (dim, tag) pairs and outlive the call; the
        // out-pointers are filled by Gmsh and released below.
        unsafe {
            op(
                obj.as_ptr(),
                obj.len(),
                tl.as_ptr(),
                tl.len(),
                &mut out,
                &mut out_n,
                &mut map,
                &mut map_n,
                &mut map_nn,
                -1,
                c_int::from(remove_object),
                c_int::from(remove_tool),
                &mut ierr,
            )
        };
        let pairs_of = |flat: Vec<c_int>| -> Vec<(i32, i32)> {
            flat.as_chunks::<2>()
                .0
                .iter()
                .map(|c| (c[0], c[1]))
                .collect()
        };
        // Copy and release the map first: `map` holds `map_nn` arrays of ints, whose
        // lengths are in `map_n`.
        // SAFETY: Gmsh allocated both arrays with `map_nn` entries (or left them null).
        let (inner, lengths) =
            unsafe { (self.take_vec(map, map_nn), self.take_vec(map_n, map_nn)) };
        let mut became = Vec::with_capacity(inner.len());
        for (p, n) in inner.into_iter().zip(lengths) {
            // SAFETY: Gmsh allocated each inner array with that length.
            became.push(pairs_of(unsafe { self.take_vec(p, n) }));
        }
        // SAFETY: `out`/`out_n` were just set by Gmsh (or are null/0 on error).
        let pairs = unsafe { self.take_vec(out, out_n) };
        self.check(ierr)?;
        Ok((pairs_of(pairs), became))
    }

    /// Add an OpenCASCADE point (mm); returns its tag.
    pub fn occ_add_point(&mut self, p: [f64; 3]) -> Result<i32, MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        let t = unsafe { (self.api.occ_add_point)(p[0], p[1], p[2], 0.0, -1, &mut ierr) };
        self.check(ierr)?;
        Ok(t)
    }

    /// Remove OpenCASCADE entities (and, with `recursive`, everything on their boundary
    /// that nothing else uses).
    pub fn occ_remove(
        &mut self,
        entities: &[(i32, i32)],
        recursive: bool,
    ) -> Result<(), MeshError> {
        let flat: Vec<c_int> = entities.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let mut ierr = 0;
        // SAFETY: `flat` holds (dim, tag) pairs and outlives the call.
        unsafe {
            (self.api.occ_remove)(flat.as_ptr(), flat.len(), c_int::from(recursive), &mut ierr)
        };
        self.check(ierr)
    }

    /// Copy OpenCASCADE entities; the copies are new entities that share nothing with
    /// the originals. Returns the copies' (dim, tag) pairs, in the same order.
    pub fn occ_copy(&mut self, entities: &[(i32, i32)]) -> Result<Vec<(i32, i32)>, MeshError> {
        let flat: Vec<c_int> = entities.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let (mut out, mut out_n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `flat` holds (dim, tag) pairs and outlives the call; Gmsh fills
        // `out`/`out_n`, released by `take_vec`.
        unsafe { (self.api.occ_copy)(flat.as_ptr(), flat.len(), &mut out, &mut out_n, &mut ierr) };
        // SAFETY: `out`/`out_n` were just set by Gmsh (or are null/0 on error).
        let pairs = unsafe { self.take_vec(out, out_n) };
        self.check(ierr)?;
        Ok(pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| (c[0], c[1]))
            .collect())
    }

    /// Add the solids of a CAD file to the model (or, in a file without solids, its shapes of
    /// the highest dimension); returns their (dim, tag) pairs.
    pub fn occ_import_shapes(&mut self, path: &Path) -> Result<Vec<(i32, i32)>, MeshError> {
        let name = cstr(&path.to_string_lossy())?;
        let (mut out, mut out_n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: `name` and the empty format outlive the call; Gmsh fills `out`/`out_n`,
        // released by `take_vec`.
        unsafe {
            (self.api.occ_import_shapes)(
                name.as_ptr(),
                &mut out,
                &mut out_n,
                1,
                c"".as_ptr(),
                &mut ierr,
            )
        };
        // SAFETY: `out`/`out_n` were just set by Gmsh (or are null/0 on error).
        let pairs = unsafe { self.take_vec(out, out_n) };
        self.check(ierr)?;
        let pairs = pairs.as_chunks::<2>().0;
        Ok(pairs.iter().map(|c| (c[0], c[1])).collect())
    }

    /// Move OpenCASCADE entities in place by `by` (mm). Everything on their boundary gets
    /// new tags: the next free ones, in the order of the old tags.
    pub fn occ_translate(
        &mut self,
        entities: &[(i32, i32)],
        by: [f64; 3],
    ) -> Result<(), MeshError> {
        let flat: Vec<c_int> = entities.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let mut ierr = 0;
        // SAFETY: `flat` holds (dim, tag) pairs and outlives the call.
        unsafe {
            (self.api.occ_translate)(flat.as_ptr(), flat.len(), by[0], by[1], by[2], &mut ierr)
        };
        self.check(ierr)
    }

    /// Turn OpenCASCADE entities in place about `axis` through the origin by `angle` (rad,
    /// right-hand rule). Tags change as for [`Session::occ_translate`].
    pub fn occ_rotate(
        &mut self,
        entities: &[(i32, i32)],
        axis: [f64; 3],
        angle: f64,
    ) -> Result<(), MeshError> {
        let flat: Vec<c_int> = entities.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let [x, y, z] = axis;
        let mut ierr = 0;
        // SAFETY: `flat` holds (dim, tag) pairs and outlives the call.
        unsafe {
            (self.api.occ_rotate)(
                flat.as_ptr(),
                flat.len(),
                0.0,
                0.0,
                0.0,
                x,
                y,
                z,
                angle,
                &mut ierr,
            )
        };
        self.check(ierr)
    }

    /// Reflect OpenCASCADE entities in place across the plane a·x + b·y + c·z + d = 0.
    pub fn occ_mirror(
        &mut self,
        entities: &[(i32, i32)],
        plane: [f64; 4],
    ) -> Result<(), MeshError> {
        let flat: Vec<c_int> = entities.iter().flat_map(|(d, t)| [*d, *t]).collect();
        let [a, b, c, d] = plane;
        let mut ierr = 0;
        // SAFETY: `flat` holds (dim, tag) pairs and outlives the call; the plane
        // coefficients are plain numbers.
        unsafe { (self.api.occ_mirror)(flat.as_ptr(), flat.len(), a, b, c, d, &mut ierr) };
        self.check(ierr)
    }

    /// Add a flat OpenCASCADE surface bounded by the closed polygon through `points`
    /// (mm, all on one plane); returns the surface tag.
    pub fn occ_add_polygon_surface(&mut self, points: &[[f64; 3]]) -> Result<i32, MeshError> {
        let loop_tag = self.occ_add_polygon(points, false)?;
        let loops = [loop_tag];
        let mut ierr = 0;
        // SAFETY: `loops` holds one tag that outlives the call.
        let surface = unsafe { (self.api.occ_add_plane_surface)(loops.as_ptr(), 1, -1, &mut ierr) };
        self.check(ierr)?;
        Ok(surface)
    }

    /// Add a closed polygon wire through `points` (mm) in the OpenCASCADE model and
    /// return its curve-loop tag, or its wire tag when `wire` is set (a loft needs wires).
    pub fn occ_add_polygon(&mut self, points: &[[f64; 3]], wire: bool) -> Result<i32, MeshError> {
        let mut ierr = 0;
        let mut ids = Vec::with_capacity(points.len());
        for p in points {
            ids.push(self.occ_add_point(*p)?);
        }
        let mut lines = Vec::with_capacity(points.len());
        for i in 0..ids.len() {
            let (a, b) = (ids[i], ids[(i + 1) % ids.len()]);
            // SAFETY: plain call with an error out-parameter.
            let t = unsafe { (self.api.occ_add_line)(a, b, -1, &mut ierr) };
            self.check(ierr)?;
            lines.push(t);
        }
        // SAFETY: `lines` holds `lines.len()` curve tags that outlive the call.
        let t = unsafe {
            if wire {
                (self.api.occ_add_wire)(lines.as_ptr(), lines.len(), -1, 1, &mut ierr)
            } else {
                (self.api.occ_add_curve_loop)(lines.as_ptr(), lines.len(), -1, &mut ierr)
            }
        };
        self.check(ierr)?;
        Ok(t)
    }

    /// Fill the curve loop `loop_tag` with a plane surface and push it along `by` (mm)
    /// into a solid; returns the solid's tag.
    pub fn occ_extrude_loop(&mut self, loop_tag: i32, by: [f64; 3]) -> Result<i32, MeshError> {
        let mut ierr = 0;
        let loops = [loop_tag];
        // SAFETY: `loops` holds one tag that outlives the call.
        let surface = unsafe { (self.api.occ_add_plane_surface)(loops.as_ptr(), 1, -1, &mut ierr) };
        self.check(ierr)?;
        let dim_tags = [2, surface];
        let mut out: *mut c_int = std::ptr::null_mut();
        let mut out_n: usize = 0;
        // SAFETY: `dim_tags` holds one (dim, tag) pair; empty layer arrays are allowed
        // (null pointers with length 0); the out-pointers are filled by Gmsh.
        unsafe {
            (self.api.occ_extrude)(
                dim_tags.as_ptr(),
                dim_tags.len(),
                by[0],
                by[1],
                by[2],
                &mut out,
                &mut out_n,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                &mut ierr,
            )
        };
        // SAFETY: `out`/`out_n` were just set by Gmsh (or are null/0 on error).
        let pairs = unsafe { self.take_vec(out, out_n) };
        self.check(ierr)?;
        pairs
            .chunks(2)
            .find(|p| p[0] == 3)
            .map(|p| p[1])
            .ok_or_else(|| MeshError::Input("The extrusion produced no solid.".into()))
    }

    /// Smooth (not ruled) loft through the closed `wires`, as a solid with flat end caps;
    /// returns the solid's tag.
    pub fn occ_loft(&mut self, wires: &[i32]) -> Result<i32, MeshError> {
        let mut ierr = 0;
        let empty = cstr("")?;
        let mut out: *mut c_int = std::ptr::null_mut();
        let mut out_n: usize = 0;
        // SAFETY: `wires` holds `wires.len()` wire tags that outlive the call; `empty` is
        // a valid NUL-terminated string (Gmsh's default for both text options).
        unsafe {
            (self.api.occ_add_thru_sections)(
                wires.as_ptr(),
                wires.len(),
                &mut out,
                &mut out_n,
                -1,
                1,
                0,
                -1,
                empty.as_ptr(),
                empty.as_ptr(),
                0,
                &mut ierr,
            )
        };
        // SAFETY: `out`/`out_n` were just set by Gmsh (or are null/0 on error).
        let pairs = unsafe { self.take_vec(out, out_n) };
        self.check(ierr)?;
        pairs
            .chunks(2)
            .find(|p| p[0] == 3)
            .map(|p| p[1])
            .ok_or_else(|| MeshError::Input("The loft produced no solid.".into()))
    }

    /// Round the edges `curves` of the solid `volume` with `radius`; returns the new
    /// solid's tag.
    pub fn occ_fillet(
        &mut self,
        volume: i32,
        curves: &[i32],
        radius: f64,
    ) -> Result<i32, MeshError> {
        let (mut out, mut out_n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: the volume tag, `curves` and the radius outlive the call; Gmsh fills
        // `out`/`out_n`.
        unsafe {
            (self.api.occ_fillet)(
                &volume,
                1,
                curves.as_ptr(),
                curves.len(),
                &radius,
                1,
                &mut out,
                &mut out_n,
                1,
                &mut ierr,
            )
        };
        // SAFETY: `out`/`out_n` were just set by Gmsh (or are null/0 on error).
        let pairs: Vec<c_int> = unsafe { self.take_vec(out, out_n) };
        self.check(ierr)?;
        pairs
            .chunks(2)
            .find(|p| p[0] == 3)
            .map(|p| p[1])
            .ok_or_else(|| MeshError::Input("The rounding produced no solid.".into()))
    }

    /// Copy the OpenCASCADE model to Gmsh's model.
    pub fn occ_synchronize(&mut self) -> Result<(), MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        unsafe { (self.api.occ_synchronize)(&mut ierr) };
        self.check(ierr)
    }

    /// Add a mesh size field of type `kind` (for example `"Distance"`, `"Threshold"`,
    /// `"Min"`); returns its tag. Fields belong to the current model and go with
    /// [`Session::clear`].
    pub fn field_add(&mut self, kind: &str) -> Result<i32, MeshError> {
        let k = cstr(kind)?;
        let mut ierr = 0;
        // SAFETY: `k` is a valid C string for the duration of the call.
        let tag = unsafe { (self.api.field_add)(k.as_ptr(), -1, &mut ierr) };
        self.check(ierr)?;
        Ok(tag)
    }

    /// Set the number option `option` of mesh size field `tag`.
    pub fn field_set_number(
        &mut self,
        tag: i32,
        option: &str,
        value: f64,
    ) -> Result<(), MeshError> {
        let o = cstr(option)?;
        let mut ierr = 0;
        // SAFETY: `o` is a valid C string for the duration of the call.
        unsafe { (self.api.field_set_number)(tag, o.as_ptr(), value, &mut ierr) };
        self.check(ierr)
    }

    /// Set the list option `option` of mesh size field `tag`.
    pub fn field_set_numbers(
        &mut self,
        tag: i32,
        option: &str,
        values: &[f64],
    ) -> Result<(), MeshError> {
        let o = cstr(option)?;
        let mut ierr = 0;
        // SAFETY: `o` is a valid C string and `values` a valid slice for the call.
        unsafe {
            (self.api.field_set_numbers)(tag, o.as_ptr(), values.as_ptr(), values.len(), &mut ierr)
        };
        self.check(ierr)
    }

    /// Use mesh size field `tag` as the background size (the smaller of it and the other
    /// size rules is used).
    pub fn field_set_as_background(&mut self, tag: i32) -> Result<(), MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        unsafe { (self.api.field_set_as_background)(tag, &mut ierr) };
        self.check(ierr)
    }

    /// Add a view that holds a number at every corner of `count` triangles
    /// (`corners` = 3) or tetrahedra (4), linear inside each; returns its tag for a
    /// `PostView` size field. `data` is, per element, the x of every corner, then the y,
    /// the z and the values (Gmsh's list-based data "ST" and "SS"). Views go with
    /// [`Session::clear`].
    pub fn view_of_simplices(
        &mut self,
        name: &str,
        corners: usize,
        count: usize,
        data: &[f64],
    ) -> Result<i32, MeshError> {
        let kind = match corners {
            3 => "ST",
            4 => "SS",
            _ => return Err(MeshError::Gmsh("a view needs 3 or 4 corners".into())),
        };
        if data.len() != count * corners * 4 {
            return Err(MeshError::Gmsh(
                "the view's data has the wrong length".into(),
            ));
        }
        let n = i32::try_from(count)
            .map_err(|_| MeshError::Gmsh("the mesh is too large for a view".into()))?;
        let (label, kind) = (cstr(name)?, cstr(kind)?);
        let mut ierr = 0;
        // SAFETY: `label` is a valid C string for the duration of the call.
        let tag = unsafe { (self.api.view_add)(label.as_ptr(), -1, &mut ierr) };
        self.check(ierr)?;
        // SAFETY: `kind` is a valid C string and `data` a valid slice of the length Gmsh
        // expects for `n` elements of this kind (checked above); Gmsh copies it.
        unsafe {
            (self.api.view_add_list_data)(
                tag,
                kind.as_ptr(),
                n,
                data.as_ptr(),
                data.len(),
                &mut ierr,
            )
        };
        self.check(ierr)?;
        Ok(tag)
    }

    /// Start collecting Gmsh's log messages.
    pub fn logger_start(&mut self) -> Result<(), MeshError> {
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        unsafe { (self.api.logger_start)(&mut ierr) };
        self.check(ierr)?;
        self.logging = true;
        self.dealt_with.clear();
        Ok(())
    }

    /// The messages logged so far; they stay in the log.
    fn logged(&mut self) -> Vec<String> {
        let (mut p, mut n, mut ierr) = (std::ptr::null_mut(), 0usize, 0);
        // SAFETY: Gmsh fills `p` with `n` string pointers.
        unsafe { (self.api.logger_get)(&mut p, &mut n, &mut ierr) };
        // SAFETY: `p`/`n` were just set by Gmsh.
        let ptrs = unsafe { self.take_vec(p, n) };
        ptrs.into_iter().map(|s| self.take_string(s)).collect()
    }

    /// Messages logged since `logger_start`; stops logging. Without the errors that [`Session::optimise_curved`] has dealt with:
    /// those of a mesh that was made after all, and what came after the first one.
    pub fn logger_take(&mut self) -> Vec<String> {
        let lines = self.logged();
        let mut ierr = 0;
        // SAFETY: plain call with an error out-parameter.
        unsafe { (self.api.logger_stop)(&mut ierr) };
        self.logging = false;
        let gone = std::mem::take(&mut self.dealt_with);
        (lines.into_iter().enumerate())
            .filter(|(i, _)| !gone.contains(i))
            .map(|x| x.1)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(all: &[&str]) -> Vec<String> {
        all.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn poor_elements_have_a_note_and_folded_ones_are_refused() {
        assert_eq!(judge(1e-3), Ok(POOR_SHAPES_NOTE));
        for folded in [0.0, -0.2, f64::NAN] {
            assert_eq!(judge(folded), Err(MeshError::Input(FOLDED_ELEMENTS.into())));
        }
        assert!(FOLDED_ELEMENTS.contains("smaller element size, or draft elements"));
    }

    #[test]
    fn errors_in_the_log() {
        let poor = [
            "Info: Meshing 3D...",
            "Warning: Failed to reach target in pass 0",
            "Error: Failed to reach critical value in pass 0 for measure(s): ScaledJac",
            "Error: Optimization failed (some measures below critical value)",
            "Error: ------------------------------",
            "Error: Mesh generation error summary",
            "Error:     2 warnings",
            "Error:     2 errors",
            "Error: Check the full log for details",
            "Error: ------------------------------",
        ];
        assert_eq!(sort_errors(&lines(&poor)), Logged::PoorShapes);
        assert_eq!(sort_errors(&lines(&poor[..2])), Logged::Nothing);
        // Another error counts, wherever it is; a summary alone too.
        let mut both = poor.to_vec();
        both.insert(5, "Error: 2 errors in surface 7");
        let failed = Logged::Failed("2 errors in surface 7".into(), 5);
        assert_eq!(sort_errors(&lines(&both)), failed);
        assert!(matches!(
            sort_errors(&lines(&poor[5..])),
            Logged::Failed(..)
        ));
    }
}
