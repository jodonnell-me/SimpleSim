# Test data

`format_v1_sample.ssim` is a project saved by SimpleSim file format version 1: one
bracket and one washer part, a 3D study, a plane-stress study and an axisymmetric study.

**Never regenerate or edit this file.** It is the record of what version 1 looked like.
When the file format changes, a migration must keep it opening, and the test
`format_v1_sample_opens` in `tests/file.rs` proves that. For a new format version, add a
new sample file next to this one instead.

`format_v2_sample.ssim` is the same kind of record for file format version 2 (the
`full()` project of `tests/file.rs` as it was in version 2, named "Format 2 sample"),
written once by SimpleSim at format version 2. The test `format_v2_sample_opens` keeps it
opening. Never regenerate or edit it either.

`format_v3_sample.ssim` is the record for file format version 3: the `full()` project of
`tests/file.rs` as it was in version 3, named "Format 3 sample", with a compressive
strength of 600 MPa on the steel and a remote load "Remote pull" added to the 3D load
cell. It was written once by SimpleSim at format version 3 (just before version 4). The
test `format_v3_sample_opens` keeps it opening. Never regenerate or edit it either.
