# Glassbox: Vision (working draft)

> A native macOS app that doesn't just *answer* questions about a codebase. It **shows** how the
> system works: animated architecture and request-flow diagrams, linked both ways to the exact
> lines of code responsible, driven by the coding agents you already use.

Status: milestones 1–5 done. License: **Apache-2.0**.

---

## 1. Who it's for

- First user: me. Then friends and other developers. Free, distributed as a signed + notarized **DMG**
  (not the Mac App Store: the sandbox would block launching the `claude` / `codex` / `agy` CLIs).
- macOS **26+** only, so we can use the native Liquid Glass APIs.
- The model is *bring your own agent*: the app has no AI backend or API keys of its own. It drives
  the user's installed, signed-in harnesses, the same way T3 Code does.

## 2. Core experience

1. **Home screen:** recent projects, plus *Add project* → (a) choose a local folder (git or not), or
   (b) clone a GitHub/Git URL.
2. **Workspace:** file tree | native code editor | chat panel | explain canvas.
3. Ask anything ("how does a request flow through auth?"), or **select lines** and ask "what is this?".
4. The agent answers in text **and** drives the UI:
   - draws an architecture or flow diagram on the canvas and animates it (a "packet" travelling
     through components; steps such as encrypt → fragment → send),
   - highlights the matching code ranges in the editor as each step plays,
   - clicking a diagram node jumps to its code; clicking code reveals its node.
5. Sessions are sticky: tomorrow's question continues today's context. Context % and usage limits
   are always visible, and you can compact on demand.
6. **Tweak & observe:** change something (e.g. a loop bound or a constant) yourself in the editor,
   or ask the selected agent to make the change. The edit shows up as an inline diff that you can
   undo, and the agent re-explains how the behaviour changes, updating the diagram and, if it is
   allowed to run commands, showing the real program output.

## 3. Feature pillars

### 3.1 Projects
- Local folder (with or without git) or git clone.
- Several chat threads per project, like T3 Code.
- Git-aware explanations: "how did this flow change between commit A and B?", with diagrams of
  both versions side by side (**Compare Versions**).

### 3.2 Native editor
- SwiftUI shell + TextKit 2 view, with **tree-sitter** (in Rust) for highlighting, folding and
  symbol outline.
- Day-one languages: Swift, Rust, TypeScript/TSX, JavaScript/JSX, Python, Go, Java, Kotlin
  (+ JSON, YAML, TOML, Markdown, HTML/CSS as cheap extras).
- Editable: tabs, find/replace, multi-file, dirty state, file watching for edits the agent makes.
- Selection is a first-class context object (`file`, `range`, `symbol`) sent with each question.
- v1 non-goals: LSP, debugger, extensions. It's an *explain-first* editor, not a VS Code replacement.

### 3.3 Agents (providers)

Rule: for each provider, use the **richest officially supported** integration; otherwise fall back to ACP.

| Provider | v1? | Integration | Why |
|---|---|---|---|
| Codex | ✅ | `codex app-server` (JSON-RPC over stdio) | OpenAI's documented integration surface (what T3 Code uses): `thread/start/resume/fork`, approvals, rate limits |
| Claude Code | ✅ | user's own `claude` CLI in headless stream-json mode (the same engine the Agent SDK drives) | `--resume`, `--permission-mode`, `--mcp-config`, permission prompts routed to our MCP server. **Terms need checking, see below.** |
| Antigravity | ✅ | `agy acp` | official ACP since agy v1.5.0 (Nov 2026) |
| OpenCode | ✅ | `opencode acp` | native ACP; models from `opencode models`, permissions through `OPENCODE_CONFIG_CONTENT` |

- Rust `Provider` trait so the UI never knows which protocol is underneath.
- **We never touch credentials.** Each CLI uses its own login. Glassbox only launches the binary
  the user has installed.
- ⚠️ **Claude terms are unsettled.** Anthropic's rules on third-party apps using a Claude
  subscription have changed several times in 2026 (Feb ban → SDK credit → changes paused in June).
  Before shipping to other people, re-check the current Claude Code legal page and the help-center
  article on using the Agent SDK with a Claude plan. An API-key option is the fallback.

### 3.3.1 Permission levels (per thread, switchable any time)

| Level | Reads | File edits | Shell commands |
|---|---|---|---|
| **Explain** (read-only) | auto | denied | denied |
| **Ask** | auto | ask (shown as a diff) | ask |
| **Auto-edit** (default for Tweak) | auto | auto, inside the project | ask, unless on the allowlist |
| **Full access** | auto | auto | auto |

- "Always allow" rules per project (e.g. `cargo test`, `npm run *`) so routine actions stop
  prompting.
- Every agent edit is checkpointed: an inline diff in the editor plus one-click revert, even when
  it was auto-approved.
- Maps onto each provider's native settings: Claude permission modes, Codex approval policy +
  sandbox mode, ACP permission requests for agy.

### 3.4 Explain canvas (the main differentiator)
- The app runs its own **MCP server** and attaches it to every agent session (ACP passes MCP
  servers through `session/new`). Tools:
  - `render_scene(scene)`: draw or update a diagram
  - `play_flow(scene_id, steps)`: animate a request or data flow
  - `highlight_code(file, range, label, color)`: highlight lines in the editor
  - `get_selection()` / `get_open_files()`: what the user is looking at
- **Scene format:** structured JSON (nodes, groups, edges, animated steps, `file:line` anchors)
  that *our* renderer draws. That keeps diagrams consistent, on-theme, safe to render and
  saveable. *As built (milestone 3):* agents write it as a ```` ```glassbox ```` fenced block in
  their answer, so it works with every provider and is saved with the transcript; the Rust core
  parses it leniently and computes the layout (layered flow with side-lane loops, sequence, cards,
  state machines, layer stacks, timelines on a time axis, radial mind maps);
  SwiftUI draws and animates it natively rather than in a WKWebView.
  A sandboxed freeform-HTML mode is the fallback for unusual visuals.
- Diagrams are saved per project/thread and can be replayed later, exported (PNG, SVG,
  interactive HTML), and keep pointing at the right lines as the code changes.

### 3.5 Sessions & context
- Source of truth = **the provider's own session store** (`~/.codex/sessions`,
  `~/.claude/projects/...`). We only store a *resume cursor* (the provider's session/thread id)
  per thread in SQLite, which is how T3 Code does it. So a thread started in the app can also be
  resumed from the terminal (`codex resume`, `claude --resume`), and the other way round.
- **Continue a terminal session:** list each agent's sessions for the folder (Codex `thread/list`,
  Claude Code's `~/.claude/projects` files, ACP `session/list`), import one's history, and keep
  going in the same session.
- If resume fails, offer a fresh session seeded with a summary.
- Show context-window usage and a **Compact** button (where the provider supports it).

### 3.6 Usage limits
- Per provider: 5-hour and weekly windows, % used, reset time. Best effort, kept in each
  provider's adapter.

### 3.7 Look & feel
- Dark by default. Liquid Glass panels, a light theme, and several preset themes (accent +
  editor color scheme). The diagram canvas follows the theme.

## 4. Architecture

```
SwiftUI app (macOS 26+)
  Home · FileTree · Editor (TextKit 2) · Chat · Canvas (WKWebView) · Settings/Themes
        │  UniFFI-generated Swift bindings (async + callbacks for streaming)
Rust core (static lib / xcframework)
  ├─ providers/   ACP client (agent-client-protocol crate) + native adapters
  ├─ mcp/         built-in "explain tools" MCP server → events to the UI
  ├─ scene/       scene format types + validation
  ├─ index/       tree-sitter parsing, symbols, file watching (notify)
  ├─ vcs/         git CLI: clone, history, changed files, file at a commit
  └─ store/       SQLite: projects, threads, resume cursors, scenes, usage snapshots
```

## 5. Milestones

1. ✅ **Basics:** Xcode project + Cargo workspace + UniFFI bridge; home screen; local folder / clone;
   file tree; native editor with tree-sitter highlighting; dark glass theme.
2. ✅ **Agents:** Codex (app-server), Claude Code (headless CLI, stream-json), agy (ACP); chat with
   streaming, tool-call and diff display, threads, resume cursors, permission levels, usage limits,
   context meter, compaction, selection-aware questions. Edit checkpoints moved to milestone 4.
3. ✅ **Visuals:** scene format (```` ```glassbox ```` blocks in answers, laid out in Rust), native
   animated diagrams (flow, sequence, cards) inline in chat, the explain canvas above the editor
   with step playback that highlights code, and two-way diagram ↔ code linking. Theme families,
   custom themes and typography settings landed here too. The MCP server moved to milestone 4.
4. ✅ **Polish:** edit checkpoints + one-click revert (shadow git repo per project), "always
   allow" command rules, read-only commands allowed in Explain, run/output panel, the Glassbox MCP
   server (`highlight_code`, `get_selection`, `get_open_files`, `check_diagram`, `show_diagram`,
   served over local streamable HTTP to all three agents), the explain canvas as the main view
   with a walkthrough column, grouped tool activity, a usage gauge, and DMG packaging.
   Auto-update (Sparkle) is deferred until there's a Developer ID, notarization and a place to
   host the appcast.
5. ✅ **More:** OpenCode over ACP (model list, model/effort/plan-mode config options, permission
   levels through inline config); **Compare Versions** (pick two commits or a commit and the
   working tree; the agent reads the diff and writes a `{"before": …, "after": …}` diagram that
   Rust lays out side by side or stacked to fit the canvas, marks added/removed/changed nodes and
   edges, and walks through the changes; anchors on the old side open the file at that commit);
   **Continue a Terminal Session** for Codex, Claude Code, Antigravity and OpenCode; and domain
   templates: node `role` presets (client, server, database, cache, queue, key, hash, router, …)
   and step packets (`payload` → `result`) with 19 animated effects (encrypt, hash, sign, verify,
   compress, fragment, reassemble, drop, retry, query, cache hit/miss, ack, broadcast, …).
   Then **diagram variety and interaction**: `state`, `layers`, `timeline` and `mindmap` layouts
   (the prompt tells agents to pick the picture that fits the question); clickable state-machine
   simulation; layer stacks that wrap and unwrap a packet; timelines with lanes, ticks and a
   hover-scrubbed playhead; mind maps with colored, foldable branches; `scenarios` (alternative
   walkthroughs of one diagram); hover-to-highlight neighbours; and a Quiz Me mode that asks the
   reader to predict each next step.
6. ✅ **Hardening and connections:** fixes from an outside review. The read-only command check
   no longer strips redirects by substring and rejects flags that run programs or write files
   (`sed` trailing flags, `file -C`, `rg --pre`, `sort -o`, `tree -o`, `git --output`/`-O`). The
   MCP server times out idle and slow connections and refuses `Origin: null`. Shadow repos lock
   per project, leave out files over 10 MB, pack themselves, and are deleted with the project.
   File access refuses symlinks that lead out of the project. Highlighting reuses a per-thread
   tree-sitter highlighter, can be cancelled, and only recolors runs that changed. Streaming text
   is batched every 50 ms. New: **diagram export** (PNG through WebKit, SVG, and a standalone
   interactive HTML page); **run errors on the canvas** (the run panel parses compiler errors
   and stack traces into project locations, marks the editor gutter and rings the diagram boxes
   they land in); **anchors that follow the code** (each agent-drawn diagram records its thread
   and time; line references are mapped through `git diff -U0` from the snapshot after that turn
   to the working tree, with Explain turns that draw a diagram taking a reference snapshot);
   and **live file watching** (FSEvents) with a reload-or-keep bar for files edited on both sides.
7. ✅ **Reading:** a reader beside the assistant for engineering blogs, articles and papers
   (WebKit for pages, PDFKit for PDFs, including PDF links). A clipping tool (⇧⌘X) captures a
   region as a PNG (WebKit snapshot, or the PDF pages drawn directly) along with the text under
   it (a page script in an isolated world keeps the words whose centre is inside the box), the
   heading trail above it (or the PDF outline entry and page) and the paragraphs around it. A
   card then asks what the reader wants (explain, interactive diagram, simplify, quiz, or a
   question). Clips travel as a `ReadingClip` on the user message: providers get the image natively
   (Claude Code base64 content blocks, Codex `localImage`, ACP `image` blocks when the agent
   advertises `promptCapabilities.image`) and a `<reading-clip>` context block that asks for
   article-level answers and interactive diagrams. Diagrams open on a canvas above the article.
   "Read an Article…" on the home screen opens a reading space (Application Support/Glassbox/
   Reading) so no project is needed.

## 6. Open questions
- See the latest chat.
