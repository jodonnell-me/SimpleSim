# Joints

A joint says how two parts hold each other where their faces meet.

## Found for you

SimpleSim finds the faces that touch and lists a joint for each pair of parts in the **Joints** folder of the work tree. It looks again after every change that could matter.

## Three types

- **Bonded**: the faces move as one. This is the start.
- **Sliding** (Advanced mode): the faces can slide, with no friction. They cannot separate or go into each other. A warning shows where the joint pulls, because real faces would open there.
- **Not joined**: the faces do not hold each other.

Click a joint to change it. Right-click the folder to add one by picking faces on two parts.

## Gap and overlap

A gap of up to 0.01 mm, or 0.01 % of the assembly size if that is larger, counts as touching. In Advanced mode you can type a larger gap. Parts that overlap by more than that stop the run.

## Limits you should know

- There is **no contact**. Faces cannot open, press or rub.
- Where two faces could not share one mesh, they are tied by calculation. The results name the joint. The stress within one or two elements of it is less exact.
- The stress at the edge of a joint can keep rising with a finer mesh. The results mark it "not reliable" and also give the highest stress away from joints and connectors.

See [Connectors](connectors) and [How accurate SimpleSim is](accuracy).
