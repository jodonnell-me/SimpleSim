# Connectors

A connector joins faces of one part to faces of another part. Add one by right-clicking **Connectors** in the work tree. With one part, right-click the **Part** row to add a spring to the ground (Advanced mode).

## The four kinds

- **Bolt**: click the round edge under the head, then the round edge under the nut, or the hole face for a threaded hole. SimpleSim suggests the size. **Same bolt in all equal holes** copies it.
- **Pin** (Advanced): pick the round holes it goes through. It bends and shears unless you tick fully stiff.
- **Spring** (Advanced): between two parts, or a part and the ground.
- **Rigid link** (Advanced): the two places move as one stiff piece.

## Tightening

Tighten a bolt with a force, or with a torque and a friction factor. A torque gives only an approximate force, about ±25 to 30 %.

## Results

The **Results** tab gives the force in each connector. For a pin or bolt it gives pull, shear, bending, torque and a factor of safety against yield, with the formula and its source.

## Limits you should know

- The check is **not a check to a design code**. Thread stripping, fatigue and slip are not checked.
- There is **no contact**. The pressure on a hole wall, plates that open and load carried by friction cannot be shown.
- The stress within about one hole diameter of a bolt or pin is marked **not reliable**.
- Refused with several parts or a connector: **2D studies**, **split lines** and **design studies**.

A bolt through a bonded joint would do nothing, so the editor offers to make that joint **Sliding**. See [Joints](joints).
