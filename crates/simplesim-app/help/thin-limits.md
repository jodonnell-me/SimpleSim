# Limits of shells and beams

Shells and beams are simpler than solids. They are only good for thin parts.

## Thick parts

- Below about **10 times** (length against thickness for a sheet, or against section height for a beam) the run goes on with a warning.
- Below about **3 times** it stops. Use a solid.

Small tabs and stubs give one note and do not stop the run.

## Stress that can be higher than shown

- **Twisted beams with an open section** (I, channel) held at an end get extra stress there. SimpleSim does not calculate it. The results name the beam and give an **estimate**.
- **Corners of thin-walled frames** can give way, so the frame moves more than shown. The results say so, with a number where there is one.
- **Inside corners** of beam sections count in the highest stress and factor of safety, for a normal rounding.

Simple mode shows a warning when more than about 10 % is missing. Advanced mode shows all of them.

## Not in this version

- Beams joined to solids.
- Buckling: a thin part that is pushed on can fold long before its stress is high. Check that yourself.
- Iso and clip plots for studies with shells or beams.
- A middle surface made from a thin solid by itself, standard steel profiles, and a table of beams.
