# Test data

`format_v1_sample.ssim` is a project saved by SimpleSim file format version 1: one
bracket and one washer part, a 3D study, a plane-stress study and an axisymmetric study.

**Never regenerate or edit this file.** It is the record of what version 1 looked like.
When the file format changes, a migration must keep it opening, and the test
`format_v1_sample_opens` in `tests/file.rs` proves that. For a new format version, add a
new sample file next to this one instead.
