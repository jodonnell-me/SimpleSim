# Shells and beams

A part can be calculated in three ways. All three use the same materials and give stress and movement.

- **Solid**: the whole shape is filled with small elements. Use it for chunky parts.
- **Shell**: a thin part is calculated as a surface with a thickness. Use it for sheet metal, tanks and thin walls.
- **Beam**: a long part is calculated as a line with a cross-section. Use it for structures made of tubes, bars and profiles.

A sheet or bar that is thin for its size needs a very large solid mesh. A shell or a beam is far quicker and, for thin parts, about as accurate.

## Which one

- Thin, and wide in two directions: **shell**.
- Thin in two directions, and long: **beam**.
- Neither: **solid**.

As a rule, a shell wants a part at least 10 times as long as it is thick. A beam wants a length at least 10 times the height of its cross-section. See [Limits of shells and beams](thin-limits).

## Mixing them

Beams and shells work together in one study, and shells work with solids. Beams cannot be joined to solids. Stress close to a joint between a shell and a solid is less exact, and the results say so.

Shells and beams work in 3D studies only.

## Read next

- [Shells](shells): how to make one.
- [Beams](beams): how to draw one.
- [Forces along a beam](beam-graphs): the graphs and what their signs mean.

The two examples **Sheet metal bracket** and **Small tube frame** on the Start page show both.
