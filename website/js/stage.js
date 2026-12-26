// The opening: a slab of glass on a wall of code. Scrolling pushes the reader through the glass,
// then walks one request along its path, step by step, with the code for each step beside it.
(function () {
  "use strict"

  const { files, tokenize } = window.Samples
  const SVG = "http://www.w3.org/2000/svg"
  const calm = matchMedia("(prefers-reduced-motion: reduce)")
  const css = getComputedStyle(document.documentElement)
  const token = name => css.getPropertyValue(name).trim()

  const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v))
  const mix = (a, b, t) => a + (b - a) * t
  const span = (v, a, b) => clamp((v - a) / (b - a))
  const easeInOut = t => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2)
  const easeOut = t => 1 - Math.pow(1 - t, 4)

  const nodes = [
    { id: "browser", label: "Browser", color: "--gray", step: 0 },
    { id: "router", label: "Router", color: "--blue", step: 0 },
    { id: "limit", label: "Rate limit", color: "--orange", step: 1 },
    { id: "session", label: "Session", color: "--purple", step: 2 },
    { id: "cache", label: "Cache", color: "--yellow", step: 3, drum: true },
    { id: "db", label: "Postgres", color: "--green", step: 4, drum: true },
  ]
  const steps = [
    { to: 1, title: "A request arrives.", detail: "The router takes the handle out of the URL.",
      file: "server.ts", lines: [5, 7], packet: "GET /u/ada", color: "--blue" },
    { to: 2, title: "The limiter takes a token.", detail: "Sixty a minute for each address. Run out and you get a 429.",
      file: "limit.ts", lines: [16, 18], packet: "GET /u/ada", color: "--orange" },
    { to: 3, title: "The cookie is checked.", detail: "Its signature is worked out again and compared. A mismatch is a 401.",
      file: "session.ts", lines: [7, 9], packet: "cookie", after: "signature ok", color: "--purple" },
    { to: 4, title: "The cache has nothing.", detail: "So the request goes on to the database.",
      file: "cache.ts", lines: [9, 10], packet: "profile:ada", after: "miss", color: "--yellow" },
    { to: 5, title: "Postgres finds the row.", detail: "One query, one row, straight back to the cache.",
      file: "profiles.ts", lines: [10, 14], packet: "SELECT", after: "1 row", color: "--green" },
    { to: 0, title: "The answer goes home.", detail: "A copy stays in the cache for five minutes.",
      file: "cache.ts", lines: [13, 14], packet: "200 JSON", color: "--gray" },
  ]

  // Scroll distances, in screen heights.
  const PUSH = 1.0, PAUSE = 0.12, STEP = 0.62, REST = 0.3
  const TOTAL = PUSH + PAUSE + steps.length * STEP + REST

  const stage = document.querySelector(".stage")
  const view = stage.querySelector(".stage-view")
  const outside = stage.querySelector(".outside")
  const pitch = stage.querySelector(".pitch")
  const question = stage.querySelector(".question")
  const flow = stage.querySelector(".flow")
  const caption = stage.querySelector(".caption")
  const source = stage.querySelector(".source")
  const glass = window.Glass.create(stage.querySelector(".glass"))
  stage.style.height = `calc(100svh * ${(1 + TOTAL).toFixed(2)})`

  function make(tag, attributes, parent) {
    const el = document.createElementNS(SVG, tag)
    for (const key in attributes) el.setAttribute(key, attributes[key])
    if (parent) parent.append(el)
    return el
  }

  // MARK: Captions and code

  const captions = steps.map(step => {
    const el = document.createElement("div")
    el.className = "step"
    el.innerHTML = `<h2>${step.title}</h2><p>${step.detail}</p>`
    caption.append(el)
    return el
  })

  const LINE = 24
  const tabs = document.createElement("div")
  tabs.className = "tabs"
  const code = document.createElement("div")
  code.className = "code"
  source.append(tabs, code)
  const sheets = {}
  for (const name in files) {
    const tab = document.createElement("span")
    tab.textContent = name
    tabs.append(tab)
    const pre = document.createElement("pre")
    const lines = files[name].split("\n").map((text, i) => {
      const row = document.createElement("div")
      const number = document.createElement("i")
      number.textContent = i + 1
      row.append(number)
      for (const [kind, part] of tokenize(text)) {
        const piece = document.createElement("b")
        piece.className = kind
        piece.textContent = part
        row.append(piece)
      }
      pre.append(row)
      return row
    })
    code.append(pre)
    sheets[name] = { tab, pre, lines }
  }

  let shownStep = -2
  function showStep(index) {
    if (index === shownStep) return
    shownStep = index
    captions.forEach((el, i) => el.classList.toggle("on", i === index))
    const step = steps[Math.max(index, 0)]
    for (const name in sheets) {
      const { tab, pre, lines } = sheets[name]
      const current = name === step.file
      tab.classList.toggle("on", current)
      pre.classList.toggle("on", current)
      if (!current) continue
      const [from, to] = step.lines
      lines.forEach((row, i) => row.classList.toggle("on", index >= 0 && i + 1 >= from && i + 1 <= to))
      const middle = ((from + to - 1) / 2) * LINE
      const most = Math.max(0, lines.length * LINE - code.clientHeight + 24)
      pre.style.transform = `translateY(${-clamp(middle - code.clientHeight / 2 + 12, 0, most)}px)`
    }
    source.style.setProperty("--mark", `var(${step.color})`)
  }

  // MARK: Geometry

  let G = null
  function measure() {
    const w = view.clientWidth
    const h = view.clientHeight
    const narrow = w < 760
    const margin = narrow ? 20 : clamp(w * 0.028, 28, 56)
    const usable = Math.min(w - margin * 2, 1500)
    const left = (w - usable) / 2
    const nodeW = narrow ? Math.min(104, (usable - 48) / 3) : clamp(usable / 6 * 0.68, 104, 168)
    const nodeH = narrow ? 68 : nodeW * 0.62
    const pitchX = narrow ? (usable - nodeW) / 2 : (usable - nodeW) / 5
    const pitchY = 146
    const y = narrow ? 190 : clamp(h * 0.345, 196, 360)
    const place = narrow
      ? [[0, 0], [1, 0], [2, 0], [2, 1], [1, 1], [0, 1]]
      : nodes.map((_, i) => [i, 0])
    const at = place.map(([cx, cy]) => ({ x: left + nodeW / 2 + cx * pitchX, y: y + cy * pitchY }))
    const flowMiddle = narrow ? y + pitchY / 2 : y

    const pitchBox = pitch.getBoundingClientRect()
    const wallTop = pitchBox.bottom - view.getBoundingClientRect().top + (narrow ? 30 : 44)
    const rest = narrow
      ? { x: margin - 8, w: w - margin * 2 + 16, y: wallTop + 26, h: 296 }
      : { x: w * 0.3, w: w * 0.7 - margin, y: wallTop + 38, h: clamp(h - wallTop - 38 - 62, 230, 420) }

    // Resting on the wall, the slab shows the path from the router on: the request comes in from
    // the code beside it.
    const bevel = narrow ? 20 : 30
    const room = rest.w - (bevel + (narrow ? 16 : 34)) * 2
    const first = narrow ? at[0].x : at[1].x
    const tall = narrow ? 0 : nodeH + 166
    const small = Math.min(1, room / (at[narrow ? 2 : 5].x - first + nodeW), narrow ? 1 : (rest.h - bevel * 2 - 20) / tall)
    const lift = {
      scale: small,
      x: rest.x + rest.w / 2 - small * (first + at[narrow ? 2 : 5].x) / 2,
      y: rest.y + rest.h / 2 - small * (flowMiddle - (narrow ? 18 : 5)),
    }
    if (!narrow) {
      // The code panel takes what the diagram leaves.
      const below = h - (y + nodeH / 2 + 68) - parseFloat(getComputedStyle(source).bottom) - 26
      source.style.setProperty("--tall", clamp(below - 40, 150, 260) + "px")
    } else {
      source.style.removeProperty("--tall")
    }
    G = { bevel, lift, w, h, narrow, margin, nodeW, nodeH, at, y, flowMiddle, wallTop, rest, loopY: y - nodeH / 2 - 78 }
  }

  // MARK: Diagram

  const parts = { nodes: [], edges: [], exits: [] }

  function rounded(points, r = 14) {
    let d = `M${points[0]}`
    for (let i = 1; i < points.length - 1; i++) {
      const [a, b, c] = [points[i - 1], points[i], points[i + 1]]
      const toward = (p, q) => {
        const length = Math.hypot(q[0] - p[0], q[1] - p[1])
        const k = Math.min(r, length / 2) / length
        return [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k]
      }
      d += `L${toward(b, a)}Q${b} ${toward(b, c)}`
    }
    return d + `L${points[points.length - 1]}`
  }

  function buildFlow() {
    flow.replaceChildren()
    flow.setAttribute("viewBox", `0 0 ${G.w} ${G.h}`)
    const root = make("g", {}, flow)
    parts.root = root
    const { at, nodeW: W, nodeH: H, narrow, loopY } = G

    // Edges, clipped to the gaps between boxes, plus the full path the packet follows.
    parts.edges = steps.map((step, i) => {
      const from = at[i === 5 ? 4 : i]
      const to = at[step.to]
      let line, track
      if (i === 5 && !narrow) {
        line = [[from.x, from.y - H / 2], [from.x, loopY], [to.x, loopY], [to.x, to.y - H / 2]]
        track = [[from.x, from.y], ...line.slice(1, 3), [to.x, to.y]]
      } else if (i === 5) {
        const mid = (from.y + to.y) / 2
        line = [[from.x, from.y - H / 2], [from.x, mid], [to.x, mid], [to.x, to.y + H / 2]]
        track = [[from.x, from.y], ...line.slice(1, 3), [to.x, to.y]]
      } else {
        const dx = Math.sign(to.x - from.x), dy = Math.sign(to.y - from.y)
        line = [[from.x + dx * W / 2, from.y + dy * H / 2], [to.x - dx * W / 2, to.y - dy * H / 2]]
        track = [[from.x, from.y], [to.x, to.y]]
      }
      const g = make("g", { class: "edge" }, root)
      const d = rounded(line)
      make("path", { class: "base", d }, g)
      const lit = make("path", { class: "lit", d, pathLength: 1, style: `stroke:var(${step.color})` }, g)
      const [p, q] = line.slice(-2)
      const angle = Math.atan2(q[1] - p[1], q[0] - p[0]) * 180 / Math.PI
      const tip = make("path", { class: "tip", d: "M-9 -5L0 0L-9 5", transform: `translate(${q}) rotate(${angle})` }, g)
      const path = make("path", { d: rounded(track), fill: "none", stroke: "none" }, g)
      return { g, lit, tip, path, length: path.getTotalLength() }
    })

    // The two ways out: too many requests, or no valid session.
    parts.exits = narrow ? [] : [[2, "429"], [3, "401"]].map(([i, label]) => {
      const { x, y } = at[i]
      const g = make("g", { class: "exit" }, root)
      const top = y + H / 2
      make("path", { d: `M${x} ${top}V${top + 34}` }, g)
      make("path", { d: "M-9 -5L0 0L-9 5", transform: `translate(${x} ${top + 34}) rotate(90)` }, g)
      make("rect", { x: x - 32, y: top + 36, width: 64, height: 32, rx: 16 }, g)
      make("text", { x, y: top + 57.5 }, g).textContent = label
      return g
    })

    const packet = make("g", { class: "packet" }, root)

    parts.nodes = nodes.map((node, i) => {
      const { x, y } = at[i]
      const g = make("g", {
        class: "node", transform: `translate(${x} ${y})`, tabindex: 0, role: "button",
        "aria-label": `${node.label}: show this step`, style: `--c:var(${node.color})`,
      }, root)
      const [hw, hh] = [W / 2, H / 2]
      if (node.drum) {
        const cap = narrow ? 6 : 9
        const body = `M${-hw} ${-hh}V${hh - cap / 2}A${hw} ${cap} 0 0 0 ${hw} ${hh - cap / 2}V${-hh}`
        make("path", { class: "solid", d: `${body}A${hw} ${cap} 0 0 0 ${-hw} ${-hh}Z` }, g)
        make("path", { class: "shape", d: body }, g)
        make("ellipse", { class: "shape", cx: 0, cy: -hh, rx: hw, ry: cap }, g)
      } else {
        make("rect", { class: "solid", x: -hw, y: -hh, width: W, height: H, rx: 13 }, g)
        make("rect", { class: "shape", x: -hw, y: -hh, width: W, height: H, rx: 13 }, g)
      }
      const icon = narrow ? 22 : Math.min(32, H * 0.34)
      const drop = node.drum ? 5 : 0
      make("use", { href: `#i-${node.id}`, x: -icon / 2, y: -hh + H * 0.17 + drop, width: icon, height: icon }, g)
      make("text", { y: hh - H * 0.17 }, g).textContent = node.label
      g.addEventListener("click", () => goTo(node.step))
      g.addEventListener("keydown", event => {
        if (event.key !== "Enter" && event.key !== " ") return
        event.preventDefault()
        goTo(node.step)
      })
      return g
    })

    parts.stem = make("path", { class: "stem" }, packet)
    parts.dot = make("circle", { r: narrow ? 6 : 7 }, packet)
    parts.tag = make("g", { class: "tag" }, packet)
    parts.tagBox = make("rect", { height: 30, y: -15, rx: 8 }, parts.tag)
    parts.tagText = make("text", { y: 4.5 }, parts.tag)
    parts.packet = packet
    parts.tagLabel = null
  }

  const opacity = (el, value) => { el.style.opacity = value.toFixed(3) }

  /** Draws the request at `u` (0–1) of `index`. `focus` dims what the request hasn't reached. */
  function drawFlow(index, u, focus, presence) {
    const step = steps[index]
    const travel = easeInOut(span(u, 0.04, 0.56))
    // The database step goes there and back.
    const there = index === 4 ? (travel < 0.5 ? travel * 2 : 2 - travel * 2) : travel
    const arrived = index === 4 ? travel > 0.46 : travel > 0.9

    parts.edges.forEach((edge, i) => {
      const amount = i < index ? 1 : i > index ? 0 : index === 4 ? Math.min(1, travel * 2) : travel
      edge.lit.style.strokeDashoffset = (1 - amount).toFixed(4)
      edge.lit.style.visibility = amount > 0.002 ? "visible" : "hidden"
      edge.tip.style.stroke = amount > 0.95 ? `var(${steps[i].color})` : ""
      opacity(edge.g, mix(1, i < index ? 0.6 : i === index ? 1 : 0.4, focus))
    })
    parts.nodes.forEach((g, i) => {
      const reached = i === 0 || i <= index || (i === step.to && arrived)
      const here = index === 5 ? (arrived ? i === 0 : i === 4) : arrived ? i === step.to : i === index
      g.classList.toggle("here", here && presence > 0.5)
      opacity(g, mix(1, here ? 1 : reached ? 0.72 : 0.34, focus))
    })
    parts.exits.forEach((g, i) => opacity(g, mix(1, index === i + 1 ? 1 : 0.3, focus)))

    const edge = parts.edges[index]
    const point = edge.path.getPointAtLength(edge.length * there)
    const label = step.after && arrived ? step.after : step.packet
    if (label !== parts.tagLabel) {
      parts.tagLabel = label
      parts.tagText.textContent = label
      const width = parts.tagText.getComputedTextLength() + 24
      parts.tagBox.setAttribute("x", -width / 2)
      parts.tagBox.setAttribute("width", width)
      parts.tagWidth = width
      parts.tag.classList.toggle("miss", label === "miss")
      parts.tag.classList.toggle("ok", label === "signature ok" || label === "1 row")
    }
    // The label rides above the boxes; on the way home it sits on the line itself.
    const raise = index === 5 ? mix(1, 0, span(travel, 0, 0.12)) * (1 - span(travel, 0.9, 1)) + span(travel, 0.9, 1) : 1
    const tagY = point.y - raise * (G.nodeH / 2 + 34)
    const half = parts.tagWidth / 2 + 8
    const tagX = clamp(point.x, half, G.w - half)
    parts.dot.setAttribute("cx", point.x)
    parts.dot.setAttribute("cy", point.y)
    parts.tag.setAttribute("transform", `translate(${tagX.toFixed(1)} ${tagY.toFixed(1)})`)
    parts.stem.setAttribute("d", `M${point.x.toFixed(1)} ${point.y.toFixed(1)}V${tagY.toFixed(1)}`)
    parts.packet.style.setProperty("--c", `var(${step.color})`)
    opacity(parts.packet, presence)
  }

  // MARK: The wall

  const stretch = { "75%": "condensed", "87.5%": "semi-condensed", "100%": "normal", "112.5%": "semi-expanded", "125%": "expanded" }

  function surface() {
    const canvas = document.createElement("canvas")
    canvas.width = Math.round(G.w * G.dpr)
    canvas.height = Math.round(G.h * G.dpr)
    const ctx = canvas.getContext("2d", { alpha: false })
    return { canvas, ctx }
  }

  function paintWall() {
    const { canvas, ctx } = surface()
    ctx.scale(G.dpr, G.dpr)
    ctx.fillStyle = token("--glass")
    ctx.fillRect(0, 0, G.w, G.h)
    const size = G.narrow ? 11 : clamp(G.w / 100, 12.5, 17)
    const leading = size * 1.62
    ctx.font = `condensed 400 ${size}px "Martian Mono"`
    ctx.textBaseline = "top"
    const column = ctx.measureText("0").width * 70
    const order = ["server.ts", "session.ts", "cache.ts", "limit.ts", "profiles.ts"]
    ctx.fillStyle = token("--wall")
    for (let c = 0, x = G.margin; x < G.w; c++, x += column) {
      const text = [0, 1, 2].map(k => files[order[(c + k * 2) % order.length]]).join("\n\n").split("\n")
      text.forEach((line, i) => {
        const y = G.wallTop + i * leading
        if (y < G.h + leading) ctx.fillText(line, x, y)
      })
    }
    return canvas
  }

  /** The wall with the headline, links and button painted on, for the glass to bend. */
  function paintFull(wall) {
    const { canvas, ctx } = surface()
    ctx.drawImage(wall, 0, 0)
    ctx.scale(G.dpr, G.dpr)
    ctx.textBaseline = "alphabetic"
    const origin = view.getBoundingClientRect()
    for (const el of outside.querySelectorAll("[data-paint]")) {
      const style = getComputedStyle(el)
      const box = el.getBoundingClientRect()
      if (style.backgroundColor !== "rgba(0, 0, 0, 0)") {
        ctx.fillStyle = style.backgroundColor
        ctx.beginPath()
        ctx.roundRect(box.left - origin.left, box.top - origin.top, box.width, box.height, parseFloat(style.borderRadius) || 0)
        ctx.fill()
      }
      const image = el.querySelector("img")
      // Opened straight from disk, an image would lock the canvas and WebGL would refuse it.
      if (image && image.naturalWidth && location.protocol !== "file:") {
        const r = image.getBoundingClientRect()
        ctx.drawImage(image, r.left - origin.left, r.top - origin.top, r.width, r.height)
      }
      ctx.fillStyle = style.color
      ctx.font = `${stretch[style.fontStretch] || "normal"} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
      if ("letterSpacing" in ctx) ctx.letterSpacing = style.letterSpacing === "normal" ? "0px" : style.letterSpacing
      const ascent = ctx.measureText("x").fontBoundingBoxAscent
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
      const range = document.createRange()
      while (walker.nextNode()) {
        const node = walker.currentNode
        for (const word of node.data.matchAll(/\S+/g)) {
          range.setStart(node, word.index)
          range.setEnd(node, word.index + word[0].length)
          const r = range.getBoundingClientRect()
          ctx.fillText(word[0], r.left - origin.left, r.top - origin.top + ascent)
        }
      }
    }
    return canvas
  }

  // MARK: Frame loop

  let entrance = calm.matches ? 1 : 0
  let entranceStart = 0
  let scroll = null
  let last = 0
  let ready = false
  let asleep = false
  const pointer = { x: 0, y: 0, tx: 0, ty: 0 }

  function target() {
    return clamp(-stage.getBoundingClientRect().top / G.h, 0, TOTAL)
  }

  function goTo(step) {
    const top = stage.getBoundingClientRect().top + window.scrollY
    window.scrollTo({ top: top + (PUSH + PAUSE + (step + 0.72) * STEP) * G.h, behavior: calm.matches ? "auto" : "smooth" })
  }

  function frame(now) {
    requestAnimationFrame(frame)
    if (!ready) return
    const dt = Math.min(0.05, (now - last) / 1000)
    last = now
    const goal = target()
    if (scroll === null || calm.matches) scroll = goal
    scroll += (goal - scroll) * (1 - Math.exp(-dt * 11))
    if (Math.abs(goal - scroll) < 0.0004) scroll = goal

    // Nothing to do once the section has left the screen.
    const gone = stage.getBoundingClientRect().bottom < 0
    if (gone && asleep) return
    asleep = gone

    if (entrance < 1) entrance = clamp((now - entranceStart) / 1700)
    const push = clamp(scroll / PUSH)
    const open = easeInOut(push)
    const arrive = easeOut(entrance)

    // The slab follows the pointer a little while it rests on the wall.
    const ease = 1 - Math.exp(-dt * 5)
    pointer.x += (pointer.tx - pointer.x) * ease
    pointer.y += (pointer.ty - pointer.y) * ease
    const { rest } = G
    const { bevel } = G
    const over = bevel + 40
    const loose = 1 - open
    const pane = {
      x: mix(rest.x + pointer.x * G.w * 0.045, -over, open) + (1 - arrive) * (G.w - rest.x + 60),
      y: mix(rest.y + pointer.y * 16, -over, open),
      w: mix(rest.w, G.w + over * 2, open),
      h: mix(rest.h, G.h + over * 2, open),
      bevel: bevel * (1 + 0.7 * Math.sin(open * Math.PI)),
    }
    pane.radius = pane.bevel + (G.narrow ? 16 : 20)
    const angle = -2.2 + pointer.x * 0.9 * loose
    pane.light = [Math.cos(angle), Math.sin(angle)]

    if (push < 1) {
      glass.canvas.style.visibility = "visible"
      glass.draw(pane)
      const { x, y, w, h, radius: r } = pane
      outside.style.clipPath = `path(evenodd,"M0 0H${G.w}V${G.h}H0ZM${x + r} ${y}H${x + w - r}A${r} ${r} 0 0 1 ${x + w} ${y + r}V${y + h - r}A${r} ${r} 0 0 1 ${x + w - r} ${y + h}H${x + r}A${r} ${r} 0 0 1 ${x} ${y + h - r}V${y + r}A${r} ${r} 0 0 1 ${x + r} ${y}Z")`
    } else if (glass.canvas.style.visibility !== "hidden") {
      glass.canvas.style.visibility = "hidden"
      outside.style.clipPath = "inset(0 0 100% 0)"
    }

    // Inside.
    parts.root.setAttribute("transform", `translate(${mix(G.lift.x, 0, open).toFixed(2)} ${mix(G.lift.y, 0, open).toFixed(2)}) scale(${mix(G.lift.scale, 1, open).toFixed(4)})`)
    const reveal = span(push, 0.72, 1)
    for (const el of [question, caption, source]) {
      opacity(el, reveal)
      el.style.visibility = reveal > 0 ? "visible" : "hidden"
    }
    const walk = (scroll - PUSH - PAUSE) / STEP
    if (scroll < PUSH) {
      // Resting on the wall: one request runs by itself.
      const beat = calm.matches ? 2.7 : (Math.max(0, now - entranceStart - 900) / 1900) % (steps.length + 0.6)
      const index = Math.min(steps.length - 1, Math.floor(beat))
      drawFlow(index, clamp(beat - index), 0, clamp(1 - push * 5))
      if (push < 0.5) showStep(-1)
      else showStep(0)
    }
    if (scroll >= PUSH) {
      const index = clamp(Math.floor(walk), 0, steps.length - 1)
      drawFlow(index, clamp(walk - index), span(scroll, PUSH, PUSH + PAUSE), span(scroll, PUSH, PUSH + PAUSE * 0.6))
      showStep(index)
    }
  }

  function rebuild() {
    measure()
    G.dpr = Math.min(window.devicePixelRatio || 1, 2)
    buildFlow()
    const wall = paintWall()
    glass.setWorld({ w: G.w, h: G.h, dpr: G.dpr, wall, full: paintFull(wall) }, { ground: token("--glass"), ink: token("--ink") })
    shownStep = -2
  }

  if (matchMedia("(hover: hover)").matches && !calm.matches) {
    view.addEventListener("pointermove", event => {
      pointer.tx = (event.clientX / G.w - 0.5) * 2
      pointer.ty = (event.clientY / G.h - 0.5) * 2
    })
    document.documentElement.addEventListener("pointerleave", () => { pointer.tx = pointer.ty = 0 })
  }
  // Tabbing back to the header brings its page position back too.
  outside.addEventListener("focusin", () => { if (target() > 0.05) window.scrollTo({ top: 0 }) })
  flow.addEventListener("focusin", event => {
    const index = parts.nodes.indexOf(event.target)
    if (index >= 0 && event.target.matches(":focus-visible")) goTo(nodes[index].step)
  })

  let pending = 0
  window.addEventListener("resize", () => {
    // Phones resize the window as their toolbars hide; only the width matters there.
    if (!G || (view.clientWidth === G.w && view.clientHeight === G.h)) return
    clearTimeout(pending)
    pending = setTimeout(rebuild, 120)
  })

  Promise.all([
    document.fonts.load('600 80px "Anybody"'),
    document.fonts.load('400 14px "Martian Mono"'),
    document.fonts.load('400 18px "Schibsted Grotesk"'),
    document.fonts.load('600 18px "Schibsted Grotesk"'),
    stage.querySelector(".brand img").decode().catch(() => {}),
  ]).finally(() => {
    rebuild()
    entranceStart = performance.now()
    ready = true
    view.classList.add("ready")
    requestAnimationFrame(frame)
  })
})()
