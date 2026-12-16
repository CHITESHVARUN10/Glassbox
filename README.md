<p align="center"><img src="logo.png" width="160" alt="Glassbox icon"></p>

# Glassbox

**See inside your software.**

Glassbox is a native macOS app that explains codebases. It doesn't stop at text answers: it
*shows* you how a system works, with animated architecture and request-flow diagrams linked both
ways to the exact lines of code responsible. Under the hood it uses the coding agents you already
have: Codex, Claude Code, Antigravity and OpenCode.

> 🚧 **Status: early development (all 5 roadmap phases done).** You can open or clone projects,
> edit code with syntax highlighting, and chat about it with Codex, Claude Code, Antigravity or
> OpenCode: streaming answers,
> clickable `path:line` references, selection-aware questions, sticky sessions, permission levels,
> usage limits and context meter. Answers include **animated, interactive diagrams** (flows,
> sequence diagrams, state machines, layer stacks, timelines, mind maps, topic cards) that open large in the explain canvas, play step by
> step and link both ways to the code. Agents can point at code and open diagrams themselves
> through Glassbox's MCP tools, every agent edit can be reviewed and reverted, and a run panel runs
> commands in the project. Compare two git versions side by side, continue chats you started in
> the terminal, and watch packets get encrypted, hashed, fragmented or dropped as they move.

---

## Why

Ask any coding agent "how does this work?" and you get a numbered list of steps. That helps, but
it's still a wall of text you have to map back onto the code yourself.

Glassbox goes further. Ask *"walk me through what happens when a request comes in"* and you get:

- a **diagram** of the components involved,
- an **animation** of the request moving through them (parsing, auth, encryption, fragmentation,
  whatever your system actually does),
- the **matching code highlighted** in the editor as each step plays,
- **two-way links**: click a box in the diagram to jump to its code, or click code to see where it
  sits in the system.

## Features (planned)

- **Projects:** open any local folder (git or not) or clone a repository.
- **Native code editor:** syntax highlighting for Swift, Rust, TypeScript/JavaScript (incl.
  React), Python, Go, Java and Kotlin. Edit code yourself or let the agent tweak it.
- **Selection-aware questions:** highlight some lines and ask "what is this?"
- **Diagrams in every answer:** flows with loops and decisions, sequence diagrams and topic
  cards, drawn natively and animated. A diagram in an answer opens large in the **explain
  canvas** with a walkthrough beside it: each step's explanation and its actual code. Playing it
  highlights each step's code, clicking a box jumps to its code, and moving the cursor lights up
  the box for that code. Show the editor under the diagram with the **Code** toggle.
- **Seven diagram kinds:** the agent picks the picture that fits the question. **State
  machines** you click through event by event (with undo), **layer stacks** that wrap a packet
  in each layer's header on the way down and unwrap it on the way up, **timelines** with a time
  axis, lanes and a playhead you scrub by hovering, **mind maps** whose branches fold and unfold,
  plus flows, sequence diagrams and topic cards.
- **Interact, don't just watch:** hovering a box highlights its neighbours, a diagram can offer
  **scenarios** (alternative walkthroughs such as "cache hit" vs "cache miss") to switch between,
  and **Quiz Me** hides what comes next and asks you to click the box the next step reaches.
  Pinch to zoom in the canvas.
- **Diagrams that follow the code:** a diagram an agent drew remembers when it was drawn. When
  the code moves afterwards (your edits, an agent's, a `git pull`), its line references follow
  through the shadow git history, and a note says how many moved and which lines were edited or
  removed since.
- **Reader:** read engineering blog posts, articles and papers inside Glassbox. Paste a link,
  open or drop a PDF (PDF links open in PDFKit), and press **Clip** (⇧⌘X) to drag a box over any
  part: a paragraph, a figure, an equation, a code sample. Glassbox captures a picture of it plus
  its text, section heading and surrounding paragraphs, and asks what you want: **Explain**,
  **Interactive Diagram**, **Simplify** or **Quiz Me**, or your own question. The agent gets the
  clip as a real image (Claude Code, Codex, Antigravity and OpenCode all accept images) and
  answers with diagrams you can step through, which open on the canvas above the article. Ask
  about the whole article too. **Read an Article…** on the home screen opens a reading space
  that needs no project.
- **Export:** save any diagram as PNG, SVG or a standalone interactive HTML page (light and dark,
  with the walkthrough, Play, arrow keys and scenarios), or copy it as an image.
- **Domain templates:** nodes take a `role` (client, server, database, cache, queue, gateway,
  load balancer, key, hash, certificate, router, …) that picks a fitting icon, shape and color.
  Steps can carry a **packet** (`payload` → `result`) with an effect (encrypt, decrypt, hash,
  sign, verify, compress, encode, fragment, reassemble, drop, retry, query, write, cache hit/miss,
  ack, broadcast) that animates along the edge.
- **Compare versions:** pick two commits (or a commit and your working tree) and ask how a flow
  changed. The agent reads the diff and draws both versions side by side; added, removed and
  changed parts are marked and walked through, and code anchors open the file as it was.
- **Agents that point:** Glassbox runs a local MCP server for each agent session with
  `highlight_code` (tint lines and show a note), `get_selection`, `get_open_files`,
  `check_diagram` (validate a diagram before answering) and `show_diagram` (open it in the canvas).
- **Calm activity:** file reads, searches and commands fold into one live progress row
  ("Reading main.py · 12 files · 3 searches"); expand it to see every step.
- **Tweak & observe:** change a value (yourself or through the agent), see the inline diff, and
  get an explanation of how the behaviour changes.
- **Bring your own agent:** Codex, Claude Code, Antigravity (`agy`) and OpenCode, using your own
  installed and signed-in CLIs. Glassbox never handles your credentials.
- **Sticky sessions:** conversations pick up where you left off and stay in sync with each
  agent's own session history, so you can continue a thread from the terminal too.
  **Continue a terminal session** imports a chat you started in a terminal for this folder and
  keeps going in the same session.
- **Usage at a glance:** context-window usage, a 5-hour/weekly usage gauge (click it for every
  agent's limits and reset times), and on-demand compaction.
- **Permission levels:** from read-only *Explain* mode through *Ask* and *Auto-edit* to *Full
  access*. Explain still lets agents explore with read-only commands (`find`, `ls`, `grep`, `rg`,
  `cat`, `git log`, …). "Always allow" command rules per project (`cargo test *`), editable from
  the permission menu.
- **Checkpoints:** every turn that changes files gets a card with the diff and one-click revert
  (whole turn or single files), kept in a shadow git repo outside your project. Explain turns
  take no checkpoints.
- **Run panel:** run commands in the project (⌃\`) with streamed output, history, Stop, and
  "Ask the Agent" about the output. Shell snippets in answers get a ▶︎ button. Errors and stack
  frames in the output (Rust, Python, TypeScript/JavaScript, JVM, `path:line:col`) become chips
  that open the file at that line, marks in the editor's gutter, and red rings on the diagram
  boxes whose code failed (callers in blue).
- **Live files:** the project is watched, so changes from a terminal, git or an agent show up in
  the tree and open files right away. If a file you're editing changes on disk, a bar lets you
  reload it or keep your edits.
- **Looks at home on macOS:** dark by default, Liquid Glass, System/Light/Dark, nine theme
  families plus your own, and settings for contrast, glass tint, chat and code fonts and word wrap.

## How it's built

```
SwiftUI app (macOS 26+)
  Home · File tree · Editor · Chat · Explain canvas · Settings
        │  UniFFI (Swift ⇄ Rust)
Rust core
  ├─ providers   Codex app-server · Claude Code (headless) · agy and OpenCode (ACP)
  ├─ diagram     scene format: lenient parsing; flow, sequence, state, layers, timeline,
  │              radial and cards layouts; orthogonal edge routing
  ├─ index       tree-sitter parsing, symbols, file watching
  ├─ vcs         git (clone, history, diff)
  └─ store       SQLite: projects, threads, session cursors, diagrams
```

The key idea: agents describe diagrams in a small JSON **scene format** (a ```` ```glassbox ````
block in their answer: nodes, edges, groups, steps and `path:line` anchors). The Rust core lays it
out, and the app draws and animates it natively, on-theme. This works the same with every agent,
and diagrams are saved with the conversation.

See [`docs/VISION.md`](docs/VISION.md) for the full design.

## Requirements

- macOS 26 or later
- At least one supported agent CLI installed and signed in:
  [Codex](https://developers.openai.com/codex),
  [Claude Code](https://code.claude.com),
  [Antigravity CLI](https://antigravity.google),
  [OpenCode](https://opencode.ai)

Distributed as a signed, notarized DMG (not through the Mac App Store).

## Building from source

You need Xcode 26+, Rust (via [rustup](https://rustup.rs)) and
[XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).

```sh
make bootstrap   # build the Rust core → xcframework + Swift bindings, generate the Xcode project
make run         # build and launch the app
make open        # …or work in Xcode
make test        # Rust + Swift tests
make lint        # rustfmt + clippy
make install     # universal Release build → /Applications/Glassbox.app
make dmg         # …or package it as frontend/build/dist/Glassbox-<version>.dmg
```

Release builds are universal (Apple silicon + Intel), so they need the Intel Rust target once:
`rustup target add x86_64-apple-darwin`. Local builds are ad-hoc signed; Developer ID signing and
notarization come with the first public release.

After changing Rust code, run `make core` (or `make core-debug` for faster builds) before building
in Xcode. For development you can open a project directly:
`open frontend/build/DerivedData/Build/Products/Debug/Glassbox.app --args --open ~/code/app --file src/main.rs`.
Add `--ask "How does startup work?" --provider claude_code --model haiku` (or `codex` / `antigravity` / `opencode`, any model id, plus `--effort low`) to start a chat, and `--preview` to render a Markdown `--file`.
`--canvas` opens the first diagram in that file in the canvas (`--play` plays it, `--quiz` starts
a quiz, `--simulate` steps through a state machine, `--scenario N` plays scenario N), and `--settings`
(with `--settings-section typography`) opens Settings. `--level explain|ask|auto_edit|full_access`
sets the chat's permission level, `--run "<command>"` runs a command in the run panel, and
`--review` opens the latest checkpoint's changes. `--compare <sha> [--to <sha>] [--focus "login"]`
starts a version comparison (no `--to` means the working tree), `--compare-sheet` and `--sessions`
open the Compare Versions and Continue a Terminal Session sheets, and `--import-session <id>`
imports an agent session by id. `--export <file.png|svg|html>` exports the `--canvas` diagram
(add `--dark` for the dark appearance). `--read <link or PDF>` opens it in the reader (without
`--open`, in the reading space); add `--clip x,y,w,h` (points in the reader) or `--clip-article`
to clip it once loaded, and `--clip-ask "<question>"` (with `--provider`/`--model`) to ask.

Agents need their CLIs installed and signed in: `codex`, `claude`, `agy` ≥ 1.5 (run `agy update`
for ACP support) and `opencode`. Live protocol tests run against your real accounts:
`cd core && cargo test -p glassbox-agents --test live -- --ignored`.

### Repository layout

```
core/                         Rust workspace
  crates/glassbox-core/       engine: projects, file system, tree-sitter highlighting, SQLite, diagram layout
  crates/glassbox-agents/     agent hub: Codex app-server, Claude Code stream-json, ACP (agy, OpenCode); permissions, session import
  crates/glassbox-ffi/        UniFFI layer exposing the engine to Swift (no logic of its own)
  crates/uniffi-bindgen/      version-locked bindings generator
frontend/                     SwiftUI app
  project.yml                 XcodeGen spec (the .xcodeproj is generated, not committed)
  Glassbox/                   app sources: App/, Core/, Theme/, Features/{Home,Workspace,FileTree,Editor,Assistant,Diagram,Settings}
  GlassboxTests/              Swift tests (Rust bridge, assistant, diagrams, themes)
  Packages/GlassboxCore/      local Swift package wrapping the generated xcframework + bindings
scripts/build-core.sh         cargo → xcframework + Swift bindings
docs/VISION.md                product vision and design
```

## Roadmap

1. ✅ **Basics:** app shell, Rust core, project picker, file tree, native editor, theming
2. ✅ **Agents:** Codex, Claude Code and agy; chat, sticky sessions, permissions, usage limits, context
   meter, compaction
3. ✅ **Visuals:** scene format, animated diagrams in answers, explain canvas, diagram ↔ code linking
4. ✅ **Polish:** edit checkpoints + revert, command rules, run panel, Glassbox MCP server, DMG
   (auto-update waits for Developer ID signing)
5. ✅ **More:** OpenCode, git version comparison with side-by-side diagrams, continuing terminal
   sessions, domain animation templates (networking, crypto, databases), state machine, layer,
   timeline and mind map diagrams with scenarios, simulation and quizzes
6. ✅ **Hardening:** stricter read-only command checks, MCP timeouts, bounded snapshot storage,
   symlink-safe file access, faster highlighting and streaming; diagram export, run errors on the
   canvas and in the gutter, diagrams that follow code edits, live file watching
7. ✅ **Reading:** a reader for articles, blogs and PDFs with a clipping tool; clips go to the
   agent as images with their text and context and come back as interactive diagrams

## License

[Apache License 2.0](LICENSE)
