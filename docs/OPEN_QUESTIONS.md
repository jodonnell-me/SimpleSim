# Open questions

Decisions still to make. Claude adds to this list; the owner answers.

1. **NAFEMS targets.** Confirm reference values for LE5 and LE3 from published sources
   (Claude, M3). Owner to look at the models once built in SolidCraft.
2. **FieldCraft comparison details.** Which models, which mesh sizes, how "same accuracy" is
   measured for the speed goal (Claude proposes in M3).
3. **Built-in material list.** Exact materials and data sources for v1 (Claude proposes in M2).
4. **Icons.** Icon set for the two-row toolbar (Claude proposes in M1; owner approves look).
5. **Example tour scripts.** Wording and steps for each guided tour (M7).
6. **Gmsh version.** Pin 4.13.1 like FEASolver unless a newer one is needed (M1).
7. **2D and axisymmetric studies.** Not yet planned. Plane stress, plane strain and
   axisymmetric studies solve thin plates and round parts (shafts, pressure vessels,
   bushings) far faster than 3D. Needs: a 2D section of the part, a 2D mesh (Gmsh),
   triangle elements, and 2D/axisymmetric loads and supports. Owner to decide where it
   goes on the roadmap (Claude recommends: first item after 1.0).
