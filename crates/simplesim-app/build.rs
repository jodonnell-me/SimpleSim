//! Lists the guided tour files in `tours/` so that a new tour is one new file.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let tours = manifest.join("tours");
    println!("cargo:rerun-if-changed=tours");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&tours)
        .map(|dir| {
            dir.filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut code = String::from(
        "/// Every file in `tours/`, as (file stem, text).\npub const FILES: &[(&str, &str)] = &[\n",
    );
    for file in &files {
        let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned());
        if let Some(stem) = stem {
            let _ = writeln!(
                code,
                "    ({stem:?}, include_str!({:?})),",
                file.to_string_lossy()
            );
        }
    }
    code.push_str("];\n");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rustc-env=SIMPLESIM_BUILD_DATE={}", build_date());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("tour_files.rs");
    if let Err(error) = std::fs::write(&out, code) {
        panic!("cannot write {}: {error}", out.display());
    }
}

/// Today (UTC) as year-month-day. `SOURCE_DATE_EPOCH` (seconds) wins when it is set, so a
/// build can be made again with the same date.
fn build_date() -> String {
    let seconds = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_secs()).ok())
        })
        .unwrap_or(0);
    let (y, m, d) = civil_from_days(seconds.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 to (year, month, day). Source: Howard Hinnant, "chrono-Compatible
/// Low-Level Date Algorithms" (civil_from_days).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}
