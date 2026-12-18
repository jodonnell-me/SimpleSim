# Open questions

Decisions still to make. Claude adds to this list; the owner answers.

1. **NAFEMS targets.** LE5 σxx = −108 MPa and LE3 ux = 0.185 m appear in several vendor
   manuals (Abaqus Benchmarks Manual, Ansys Verification Manual, Altair OptiStruct
   verification, ESRD guide) — seen only in search summaries so far; section numbers are
   unverified until someone reads the manuals. Answered in part 2026-12-17: both are tracked, not gated. Still open:
   LE5 point A location across the section and mid-surface vs outer sizes; whether LE3
   has an 18° polar hole (those manual sites are blocked in cloud sessions).
2. ~~**FieldCraft comparison details.**~~ Answered 2026-12-17: nightly, pinned commit,
   time to reach 1 % / 5 % error, Tet10, cantilever + LE10 + bracket.step.
3. ~~**Built-in material list.**~~ Answered 2026-12-18: about 30 materials (metals, plastics,
   3D printing), each with a public source (handbooks, makers' datasheets; not MatWeb).
4. ~~**Icons.**~~ Answered 2026-12-17: Phosphor icons (MIT).
5. **Example tour scripts.** Wording and steps for each guided tour (M8).
6. ~~**Gmsh version.**~~ Answered 2026-12-17: pin 4.13.1.
7. ~~**2D section workflow.**~~ Answered 2026-12-18 (mock-up `docs/ui/m4-2d-section-mockup.png`):
   a plane through the part or a flat face; the user always picks the axis for
   axisymmetric (X/Y/Z through the origin, round face or straight edge); the far half is
   dropped automatically and a shape that crosses the axis is refused; results flat plus
   "Spin into 3D" (Off / Full 360° / ¾ cut-away); Tri3 draft / Tri6 high quality (draft and high-quality triangles); M4 ships
   as 0.4.0; no new dependency.
8. ~~**Study manager, Compare and automatic re-run (M5).**~~ Answered 2026-12-18 (mock-ups
   `docs/ui/m5-study-manager-mockup.png`, `m5-compare-mockup.png`, `m5-auto-rerun-mockup.png`):
   2D and 3D studies share one study manager; **only the Material cell** links or copies
   between a 2D and a 3D study (Geometry, Mesh, Fixtures and Loads only between studies of
   the same kind, 3D with 3D or 2D with 2D); Compare shows 2–4 studies side by side with
   one shared colour scale, linked cameras and the probe read at the same point in every
   pane, 2D and 3D together, **no difference plot**; automatic re-run is **on by default**,
   switched in the Run ▾ menu (personal setting); M5 ships as 0.5.0; no new dependency.
