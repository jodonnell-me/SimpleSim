# Open questions

Decisions still to make. Claude adds to this list; the owner answers.

1. **NAFEMS targets.** LE5 σxx = −108 MPa and LE3 ux = 0.185 m appear in several vendor
   manuals (Abaqus Benchmarks §4.2.3/§4.2.5, Ansys VMFEBSTA-LE5, Altair OS-V 0030/0040,
   ESRD guide). Answered in part 2026-12-17: both are tracked, not gated. Still open:
   LE5 point A location across the section and mid-surface vs outer sizes; whether LE3
   has an 18° polar hole (those manual sites are blocked in cloud sessions).
2. ~~**FieldCraft comparison details.**~~ Answered 2026-12-17: nightly, pinned commit,
   time to reach 1 % / 5 % error, Tet10, cantilever + LE10 + bracket.step.
3. **Built-in material list.** Exact materials and data sources for v1 (Claude proposes in M2).
4. ~~**Icons.**~~ Answered 2026-12-17: Phosphor icons (MIT).
5. **Example tour scripts.** Wording and steps for each guided tour (M8).
6. ~~**Gmsh version.**~~ Answered 2026-12-17: pin 4.13.1.
7. **2D section workflow.** Exactly how the user picks the 2D section (plane through the
   part, flat face, which side of the axis) — Claude proposes a mock-up in M4.
