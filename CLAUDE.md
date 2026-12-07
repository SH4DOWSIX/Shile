# CLAUDE.md

**Shile**: a personal Windows file manager (Windows 10 and 11) in Rust + GPUI, inspired by Arke (ideas only: Arke is AGPL, so
never copy its code).

## Start every session here
1. Read [docs/PLAN.md](docs/PLAN.md), especially §3 Safety rules and §12 Status.
2. [docs/DESIGN.md](docs/DESIGN.md) is the visual spec (colours, sizes, fonts): build UI exactly to it.
   [docs/RESEARCH.md](docs/RESEARCH.md) has the background (Arke's techniques, the ecosystem, and
   the feature research).
3. Continue with the next unchecked task in the current phase. Update §12 Status (and §10
   Decisions) before ending.

## Working with the owner
- The owner does **not** write or read code. Claude writes all of it.
- Explain progress and test steps in plain language, without jargon.
- The owner tests by using the app (in a sandbox folder for anything that writes files) and
  reports what they see, often with screenshots. Claude can't see the UI, so ask for
  screenshots when layout or visuals matter.
- When the owner says "no code just talk", discuss only: don't edit source files.
- **Say when to start a fresh conversation.** Long sessions use up the owner's usage window and
  get slower. Suggest a new conversation at natural break points (a task committed, context getting
  long), after updating PLAN.md §12 so the next session can pick up cleanly.

## Keep the code organised (owner's standing request)
The owner wants the code easy to change and extend. Every session keeps to this:
- **One job per module.** Each file does one clearly named thing. Split files before they grow
  unwieldy (aim for under ~800 lines), and keep tests next to the code they test.
- **Respect the crate layers** (PLAN.md §5.1): `core` (pure logic, no UI or Windows calls) →
  `platform` (all Windows calls) → `ui` (theme and shared components) → `app` (glue and screens).
  Dependencies only point downward. Never put Windows calls or UI code in `core`.
- **Features are self-contained.** A new feature gets its own module or folder, with its own
  documentation comment saying what it does. Add features beside existing ones rather than
  tangling them into unrelated code.
- **Shared things live in one place.** Colours and sizes come from the theme, UI text from one
  strings place, and reused controls from `ui` components. Never copy-paste a second version.
- **Every module starts with a short `//!` comment** explaining its purpose, so a new session can
  find its way without reading everything.
- **Run `cargo fmt`, `cargo clippy` and `cargo test` before calling work done.** No new warnings.
- When structure changes, update PLAN.md §5 so the documented layout matches the code.

## Hard rules
- The safety rules in PLAN.md §3 are binding. Any change that writes, moves or deletes files needs
  tests on the fake file system and a review pass before it's called done.
- The UI thread never does I/O.
- Shile's code goes public. Nothing personal about the owner or their PC (name, folders, drives, apps, hardware) goes
  into files, tests or commit messages. Never make anything public, or publish a version, without the owner saying so
  at that moment (PLAN.md, Phase 7 task 8).
- Keep GPUI pinned. Upgrading it is a separate, deliberate task.
