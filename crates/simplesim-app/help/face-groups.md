# Face groups

A face group is a named set of faces. Use it when the same faces take part in more than one place. For example, one group can be both the faces of a support and the faces of a mesh size.

## Make a face group

- Click **Face group** in the toolbar.
- Type a name.
- Click faces on the part in the 3D view. A blue box in the editor lists them. Click a picked face again to remove it.
- Click **OK**. Or click **Cancel** to leave without a change.

OK is one undo step. The group appears in the work tree under **Face groups**.

## Use a face group

In the editor of a support, a load or a mesh size, choose **A face group** instead of **Faces picked in the 3D view**. Then pick the group from the list.

Change the group later and every item that uses it follows. Right-click the group in the work tree to choose **Edit**, **Rename** or **Delete**.

## Delete a face group

A group that a support or a load uses cannot be deleted. The message names the item that uses it. Remove it from that item first.

## Edge groups

In a 2D study, the same button reads **Edge group**. It works the same way, but you pick the edges of the flat shape. See [2D studies](two-d).

## Picking tips

- Click a face to pick it. Inside an editor, a click adds the face and a second click removes it.
- Ctrl-click does the same.
- While an editor is open, Alt-click hides a face that is in the way. You can then reach the face behind it.
- Right-click a face to add a support or a load there, to measure, or to add it to a group.

## Good to know

- If you replace the CAD file, SimpleSim looks for the same faces on the new part. A group that loses all its faces stays in the tree with a warning. Pick its faces again.
- The 3D view shows the faces of a group in a tint while you edit it.

Related: [Supports](supports), [Loads](loads), [Mesh](mesh).
