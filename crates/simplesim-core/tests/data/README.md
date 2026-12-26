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

`format_v5_sample.ssim` is the record for file format version 5 (written once by SimpleSim
0.9.0 code at format version 5, just before version 6): project "Format 5 sample", one part
"Bracket", steel, 3D studies A, B and C on that part. The material was linked from C onto A
and onto B, and the fixtures (one fixed support "Base") from C onto B, which a version 5
file does not record. The test `format_v5_sample_opens_with_the_stable_rule` in
`tests/format_v6.rs` keeps it opening and checks the stable rule for link directions. Never
regenerate or edit it either.

`zlib_fixed.bin` is a zlib stream made by the zlib library (Python 3 `zlib`, zlib 1.3) with fixed Huffman codes only, from the bytes of `zlib_fixed_input()` in `src/deflate.rs` (noise over 64 values, then copies that use every length and distance code). The test `the_test_inflater_reads_a_stream_made_by_zlib` decodes it with the test inflater (`src/test_png.rs`), which checks that inflater against an independent implementation. It was made with:

```python
import zlib, sys
def noise(n, seed):
    x = seed; out = bytearray()
    for _ in range(n):
        x = (x * 1103515245 + 12345) & 0xffffffff
        out.append((x >> 16) & 0xff)
    return out
data = bytearray(b & 63 for b in noise(33000, 7))
lengths = [3,4,5,6,7,8,9,10,11,12,14,16,18,22,26,30,34,40,50,58,66,80,98,114,130,160,194,226,257,258]
dists = [1,2,3,4,6,8,12,16,24,32,48,64,96,128,192,256,384,512,768,1024,1536,2048,3072,4096,6144,8192,12288,16384,24576,28000]
for i, d in enumerate(dists):
    L = lengths[i % len(lengths)]
    start = len(data) - d
    for k in range(L):
        data.append(data[start + k])
    data.append(noise(1, i + 100)[0])
for i, L in enumerate(lengths):
    start = len(data) - 300 - i
    for k in range(L):
        data.append(data[start + k])
    data.append(noise(1, i + 500)[0])
c = zlib.compressobj(9, zlib.DEFLATED, 15, 9, zlib.Z_FIXED)
z = c.compress(bytes(data)) + c.flush()
open(sys.argv[1], 'wb').write(z)
```

Run as `python3 make.py zlib_fixed.bin`. If `zlib_fixed_input()` changes, make the file again the same way.

`format_v6_sample.ssim` is the record for file format version 6 (written once by SimpleSim
0.9.1 code at format version 6, from `origin/main` just before version 7): project "Format 6
sample", one part "Bracket" (two flat faces, one round face, one straight CAD edge), steel
linked between 3D studies A and B. Study A: fixed support "Base", a set movement "Push" on
the edge (X 0.1, Z -0.2 mm), pressure "Pressure" 0.5 MPa, force "Pull" (0, 0, -500) N.
Study B: hinge "Pin", gravity "Weight", torque "Twist" 1000 N·mm. The test
`format_v6_sample_opens_with_the_same_meaning` in `tests/format_v7.rs` keeps it opening and
checks that every load and fixture is written the same after the migration. Never
regenerate or edit it either.

`format_v8_sample.ssim` is the record for file format version 8 (written once by SimpleSim
0.9.2 code at format version 8, from `origin/main` just before version 9): project "Format 8
sample", one part "Plate" (two flat faces, a round hole, three CAD edges), steel, a coordinate
system "Local", 3D study "Static" (high-quality elements with one mesh control; an equation
pressure, a force per area, a centrifugal load, a force along "Local"; a cylindrical fixture),
2D plane-stress study "Flat" on section "Cut", and design study "Sweep" with one finished
row. `tests/format_v9.rs` keeps it opening, checks that everything in it is written the same
after the migration, and that both studies keep the fingerprints written down when it was
made. Never regenerate or edit it either.

`format_v9_sample.ssim` is the record for file format version 9 (written once by SimpleSim
0.9.3 code at format version 9, just before version 10): project "Format 9 sample", part
"Block" (two flat faces, two CAD edges) with one split line, 2D section "Cut" with one split
point, steel, a coordinate system "Local", 3D study "Solid" (adaptive meshing, a pressure on
one piece, a force along "Local"), 2D plane-stress study "Flat", design study "Sweep" of
"Solid", and a second part "Lid" with a study "Lid only" that shares the material.
`tests/assembly.rs` keeps it opening, checks that everything in it is written the same after
the migration, and that the three studies keep the fingerprints written down when it was
made. Never regenerate or edit it either.

`format_v10_sample.ssim` is the record for file format version 10 (written once by SimpleSim
0.9.4 code at format version 10, just before version 11): project "Format 10 sample", parts
"Base", "Middle" and "Lid" (three bodies of one file, the lid moved up 0.005 mm), steel and
aluminium. 3D study "Together" has all three (the lid with its own material, a gap limit, one
automatic joint and one changed to sliding, a pin, a bolt and a spring to the ground), 3D study
"Base only" one part (typed mesh sizes with one mesh control, a pressure, gravity) with design
study "Sweep" (one finished row), and "Flat" is a plane-stress study on section "Cut".
`tests/fine_model.rs` keeps it opening, checks that everything in it is written the same after
the migration, and that the three studies keep the fingerprints written down when it was made.
Never regenerate or edit it either.

`format_v10_bodies_sample.ssim` is the record for file format version 10 (written once by the 0.9.4
code at format version 10, just before version 12): project "Format 10 sample", three blocks
"Base", "Middle" and "Lid" of one file (the lid moved by 0.005 mm), steel, and aluminium for
"Middle"; assembly study "Static" (own gap limit, joint "Glue" set to Sliding, an automatic
joint, a bolt, a pin, a fixed support, a pressure); a part "Plain" with a study of its own, and
study "One body" of "Base". `tests/shells_and_beams.rs` keeps it opening, checks that everything
in it is written the same after the migration, and that the three studies keep the fingerprints
written down when it was made. Never regenerate or edit it either.

`format_v11_sample.ssim` is the record for file format version 11 (written once by the 0.9.5 code
as merged in `main`, just before version 12): `format_v10_sample.ssim` with two fine models,
"Corner" and "Middle", in study "Base only". `tests/shells_and_beams.rs` keeps it opening, checks
that everything in it is written the same after the migration, and that the study and the fine
models keep the fingerprints written down when it was made. Never regenerate or edit it either.
