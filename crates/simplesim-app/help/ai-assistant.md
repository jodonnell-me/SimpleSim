# The AI assistant

An AI program, such as Claude Desktop or Claude Code, can connect to SimpleSim while it is open. The AI can read your project and suggest changes. It cannot make a change by itself. You decide.

Nothing uses the network. The connection is a private pipe on your own computer.

## Connect

Open the **Agent** tab. The top line says "No AI connected" or "Claude connected". When no AI is connected, the panel **How to connect Claude** shows two text boxes. Each has a **Copy** button.

- Follow the steps in the panel. The text starts SimpleSim's small helper program, `simplesim-bridge`.
- Restart Claude. The line "Claude connected" turns green.

Only one SimpleSim window can hold the connection.

## What the AI may do

- **Read** the project, the latest results and your questions. Reading changes nothing.
- **Suggest** changes. Each suggestion has a one-line summary, the reason from the AI and a ghost preview in the 3D view. Click a suggestion to see its ghost.
- **Ask for a run.** It starts only after you click **Apply**.
- **See a picture** of the 3D view.

The AI cannot move the view or change the plot, section or Iso / clip. It cannot create, open or save projects, import parts, or undo.

## Apply or reject

- **Apply** makes the change. It is one normal undo step. `Ctrl+Z` undoes it.
- **Reject** tells the AI no.
- **Apply all** applies every pending suggestion.

New suggestions put a badge on the **Agent** tab and show a small note, for example "Claude suggests 3 changes". Click the note to open the tab. Nothing else opens.

## The log

The log lists what happened: applied, rejected, run started, could not apply, withdrawn and dropped. An applied change has **Undo**. It works only while that change is the newest step.

## Ask AI about this

Right-click a work tree item, a result plot, a warning or a hot spot. Choose **Ask AI about this**. SimpleSim adds the item to **Questions for the AI**. It also copies a ready-made question. Paste it into Claude. Each question shows whether Claude has read it. **Remove** deletes it.

## Good to know

Suggestions, questions and the log belong to the open window. They are not saved in the project. A new or another project clears them.
