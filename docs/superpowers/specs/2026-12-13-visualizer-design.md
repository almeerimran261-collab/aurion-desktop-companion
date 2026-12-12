# 2D visualizer design (2026-12-13)

Status: approved by the team on 2026-12-13.

## Intent
Roadmap item "2D visualizer (linked list, sorting)". Our reading of why: a student watches how these work, step by step, and the demo has something to show.

## Goals
- Sorting (bubble, selection, insertion) and a singly linked list (insert front, end, at a position; delete at a position; search), each as a sequence of steps.
- Every step has one plain sentence. Play, pause, step forward and back, restart, jump to end, speed, "Step N of M".
- Open by typing or saying `open visualizer`, `show (me) sorting`, `show (me) bubble|selection|insertion sort`, `show (me) linked list`, or from the tray menu.
- Deterministic: the same input gives the same steps. Works offline.

## Non-goals
Trees, graphs, memory diagrams, merge and quick sort, reading code from an editor, running user code, spoken narration of steps, saving inputs.

## Anti-goals
Any LLM involvement; any user code executed; the visualizer window able to run commands or change settings.

## Constraints and decisions
- Its own resizable window (label `visualizer`, 900x640, minimum 640x480), like Settings. The island (340 wide) is too small.
- A spoken or typed request goes through router -> safety -> action and is audited like other commands. The cloud model is never asked for it and cannot suggest it.
- The window is granted only what it needs to learn which view to show and to close.
- Sorting input: 2 to 20 whole numbers from 0 to 999, typed (commas or spaces) or random. Linked list: at most 12 nodes, values 0 to 999. Bad input shows a message and changes nothing.
- Keyboard: Space plays or pauses, Left and Right step. Reduced-motion is respected. Light and dark follow Windows, as Settings does.
- Compared or changed items are marked by more than colour (outline and label), so colour blindness does not hide them.

## Approaches
1. **Step lists made in the UI (TypeScript), picked.** Pure functions turn an input into steps; React draws one step. Easy to test, no new backend calls.
2. Steps made in Rust and sent to the window: more types and commands for no benefit.
3. A library or recorded animations: not deterministic on the user's own input, and adds a dependency.

## Left to the builder
Exact layout and sentence wording; how the window learns its view.
