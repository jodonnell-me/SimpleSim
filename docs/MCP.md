# MCP: tools for AI assistants

> **Stub.** Tools arrive in M7. This page will list every tool, its arguments and replies.

## How it will work
- **In the app:** an AI assistant (Claude Desktop, Claude Code, …) connects to the running
  SimpleSim through a local connection (nothing listens on the network). It can **read**
  everything (project, faces, studies, results, screenshots) and **suggest** changes.
  Suggestions appear as pending changes in the Agent tab with a ghost preview; the user
  clicks Apply or Reject. Applied changes are normal undoable commands.
- **Headless** (`simplesim-cli mcp`): full access, so scripts and agents can set up and run
  studies without a window. Used for automated testing and benchmarks.

## Conventions
- Every tool maps to a command in `simplesim-core`.
- Every number carries its unit: `{"value": 50, "unit": "mm"}`,
  `{"x": 0, "y": 0, "z": -500, "unit": "N"}`.
- Replies: `{ ok, message, data }`, with plain-English messages.
