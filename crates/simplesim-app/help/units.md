# Units

SimpleSim works in **mm, N and MPa** inside. Mass is in tonnes (t) and time in seconds. The Z axis points up.

## What the units mean

- Length: millimetre (mm).
- Force: newton (N).
- Stress and pressure: megapascal (MPa). One MPa is one N per square mm.
- Density: tonne per cubic mm (t/mm³).

With these units, the numbers fit together. You do not need to convert anything.

## Display units

Each project has display units. The values you type and read use them. There are three sets:

- **mm, N, MPa** (the default),
- **inch, pound-force, psi**,
- **metre, newton, pascal**.

The label next to each field names the unit, for example "Force (N)" or "Pressure (MPa)". The colour bar shows the unit of the plot. Strain has no unit.

The set is stored in the project file. A new project starts with mm, N and MPa. The window has no switch for the set yet. SimpleSim converts only at the edge, when you type or read a value. The solver always works in mm, N and MPa.

## Conversions

SimpleSim uses the exact factors of NIST SP 811: 1 inch is 25.4 mm, and 1 lbf is 4.4482216152605 N.

## Mass

Mass shows in kg (mm and metre sets) or lb (the inch set).

## Gravity

Gravity is a multiple of g. 1 g is 9806.65 mm/s². The material needs a density. See [Loads](loads).

## Good to know

- Typing a value in the wrong unit is the most common mistake. Look at the label next to the field.
- Results exported to CSV use the display units. The column titles name them.
- The AI assistant gives every number with its unit. See [The AI assistant](ai-assistant).
