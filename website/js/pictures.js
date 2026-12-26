// One set of boxes, seven pictures. Choosing a question moves the same boxes into the layout
// that answers it.
(function () {
  "use strict"

  const SVG = "http://www.w3.org/2000/svg"
  const calm = matchMedia("(prefers-reduced-motion: reduce)")
  const narrow = matchMedia("(max-width: 759px)")

  // A box is [centre x, centre y, width, height, corner, colour, label, options].
  // A line is [path, options]; `at` places its label.
  const pictures = [
    {
      ask: "What path does a request take?", kind: "Flow",
      boxes: [
        [220, 74, 170, 66, 12, "blue", "Router"],
        [220, 210, 170, 66, 12, "orange", "Rate limit"],
        [220, 346, 170, 66, 12, "purple", "Session"],
        [220, 482, 170, 66, 12, "yellow", "Cache"],
        [474, 482, 150, 66, 12, "green", "Postgres"],
        [474, 210, 110, 48, 24, "red", "429"],
        [474, 346, 110, 48, 24, "red", "401"],
      ],
      lines: [
        ["M220 107V175", { tip: 1 }], ["M220 243V311", { tip: 1 }], ["M220 379V447", { tip: 1 }],
        ["M305 482H397", { tip: 1, label: "miss", at: [351, 470] }],
        ["M305 210H417", { tip: 1 }], ["M305 346H417", { tip: 1 }],
      ],
    },
    {
      ask: "Who talks to whom?", kind: "Sequence",
      boxes: [
        [92, 60, 126, 50, 10, "gray", "Browser"],
        [244, 60, 126, 50, 10, "blue", "Router"],
        [396, 60, 126, 50, 10, "yellow", "Cache"],
        [548, 60, 126, 50, 10, "green", "Postgres"],
        [244, 304, 14, 330, 5, "blue", ""],
        [396, 304, 14, 214, 5, "yellow", ""],
        [548, 304, 14, 98, 5, "green", ""],
      ],
      lines: [
        ["M92 85V510", { thin: 1 }], ["M244 85V510", { thin: 1 }], ["M396 85V510", { thin: 1 }], ["M548 85V510", { thin: 1 }],
        ["M92 146H235", { tip: 1, label: "GET", at: [165, 134] }],
        ["M251 204H387", { tip: 1, label: "get", at: [319, 192] }],
        ["M403 262H539", { tip: 1, label: "SELECT", at: [471, 250] }],
        ["M541 346H405", { tip: 1, label: "row", at: [473, 334] }],
        ["M389 404H253", { tip: 1, label: "profile", at: [321, 392] }],
        ["M237 462H94", { tip: 1, label: "200", at: [167, 450] }],
      ],
    },
    {
      ask: "What can a session turn into?", kind: "State machine",
      boxes: [
        [320, 78, 170, 60, 30, "gray", "Signed out"],
        [320, 268, 170, 60, 30, "green", "Active"],
        [128, 458, 160, 60, 30, "orange", "Expired"],
        [512, 458, 160, 60, 30, "red", "Revoked"],
      ],
      lines: [
        ["M320 108V236", { tip: 1, label: "sign in", at: [360, 178] }],
        ["M235 258C150 262 118 320 122 426", { tip: 1, label: "times out", at: [78, 292] }],
        ["M166 428C182 372 220 322 266 300", { tip: 1, label: "renew", at: [258, 392] }],
        ["M405 268C490 272 516 330 512 426", { tip: 1, label: "log out", at: [462, 392] }],
      ],
    },
    {
      ask: "What wraps it on the way out?", kind: "Layers",
      boxes: [
        [320, 78, 230, 76, 12, "blue", "HTTP", { sub: "the request" }],
        [320, 179, 314, 76, 12, "purple", "TLS", { sub: "encrypts it" }],
        [320, 280, 398, 76, 12, "teal", "TCP", { sub: "keeps it in order" }],
        [320, 381, 482, 76, 12, "orange", "IP", { sub: "addresses it" }],
        [320, 482, 566, 76, 12, "gray", "Ethernet", { sub: "puts it on the wire" }],
      ],
      lines: [["M320 118V138", {}], ["M320 219V239", {}], ["M320 320V340", {}], ["M320 421V441", {}]],
    },
    {
      ask: "Where do the 84 milliseconds go?", kind: "Timeline",
      boxes: [
        [163, 84, 10, 34, 5, "orange", "Rate limit", { side: 1, value: "1" }],
        [184, 152, 37, 34, 7, "purple", "Session", { side: 1, value: "7" }],
        [210, 220, 16, 34, 6, "yellow", "Cache", { side: 1, value: "3" }],
        [376, 288, 317, 34, 7, "green", "Postgres", { side: 1, value: "61" }],
        [542, 356, 16, 34, 6, "yellow", "Save", { side: 1, value: "3" }],
        [573, 424, 47, 34, 7, "blue", "Reply", { side: 1, value: "9" }],
      ],
      lines: [
        ["M160 52V476", { thin: 1, label: "0", at: [160, 506] }], ["M264 52V476", { thin: 1, label: "20", at: [264, 506] }],
        ["M368 52V476", { thin: 1, label: "40", at: [368, 506] }], ["M472 52V476", { thin: 1, label: "60", at: [472, 506] }],
        ["M576 52V476", { thin: 1, label: "80 ms", at: [576, 506] }],
      ],
    },
    {
      ask: "What is this project made of?", kind: "Mind map",
      boxes: [
        [320, 280, 156, 70, 35, "gray", "Profiles"],
        [116, 96, 150, 56, 12, "blue", "Routing"],
        [100, 280, 150, 56, 12, "orange", "Limits"],
        [116, 464, 150, 56, 12, "purple", "Sign-in"],
        [524, 96, 150, 56, 12, "yellow", "Cache"],
        [540, 280, 150, 56, 12, "green", "Database"],
        [524, 464, 150, 56, 12, "teal", "Types"],
      ],
      lines: [
        ["M262 256C230 200 240 96 191 96", {}], ["M242 280H175", {}], ["M262 304C230 360 240 464 191 464", {}],
        ["M378 256C410 200 400 96 449 96", {}], ["M398 280H465", {}], ["M378 304C410 360 400 464 449 464", {}],
      ],
    },
    {
      ask: "What does each file do?", kind: "Cards",
      boxes: [
        [320, 72, 580, 72, 14, "gray", "Five files"],
        [171, 208, 282, 128, 14, "blue", "server.ts", { sub: "answers requests" }],
        [469, 208, 282, 128, 14, "orange", "limit.ts", { sub: "counts them" }],
        [171, 352, 282, 128, 14, "purple", "session.ts", { sub: "checks who is asking" }],
        [469, 352, 282, 128, 14, "yellow", "cache.ts", { sub: "remembers answers" }],
        [320, 482, 580, 100, 14, "green", "profiles.ts", { sub: "asks the database" }],
      ],
      lines: [],
    },
  ]

  const list = document.querySelector(".asks")
  const svg = document.querySelector(".picture")
  svg.setAttribute("viewBox", "0 0 640 560")

  function make(tag, attributes, parent) {
    const el = document.createElementNS(SVG, tag)
    for (const key in attributes) el.setAttribute(key, attributes[key])
    parent.append(el)
    return el
  }

  const under = make("g", {}, svg)
  const boxes = Array.from({ length: 7 }, () => {
    const g = make("g", {}, svg)
    return {
      g,
      rect: make("rect", { class: "box" }, g),
      label: make("text", {}, g),
      sub: make("text", { class: "small" }, g),
      now: [320, 280, 0, 0, 0], from: null, to: null, alpha: 0, fromAlpha: 0, toAlpha: 0,
    }
  })

  function drawLines(picture) {
    const old = under.lastElementChild
    if (old) {
      old.classList.add("leaving")
      setTimeout(() => old.remove(), 180)
    }
    const group = make("g", { class: "lines" }, under)
    picture.lines.forEach(([d, options], i) => {
      const delay = calm.matches ? 0 : 420 + i * 45
      const line = make("path", { d, pathLength: 1, class: options.thin ? "line thin" : "line" }, group)
      const appear = (el, frames, duration) =>
        el.animate(frames, { duration: calm.matches ? 0 : duration, delay, easing: "ease-out", fill: "backwards" })
      line.style.strokeDasharray = 1
      appear(line, [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], 320)
      if (options.tip) {
        const length = line.getTotalLength()
        const end = line.getPointAtLength(length)
        const before = line.getPointAtLength(length - 6)
        const angle = Math.atan2(end.y - before.y, end.x - before.x) * 180 / Math.PI
        const tip = make("path", { d: "M-9 -5L0 0L-9 5", class: "line", transform: `translate(${end.x} ${end.y}) rotate(${angle})` }, group)
        appear(tip, [{ opacity: 0 }, { opacity: 0, offset: 0.7 }, { opacity: 1 }], 380)
      }
      if (options.label) {
        const text = make("text", { x: options.at[0], y: options.at[1], class: "label" }, group)
        text.textContent = options.label
        appear(text, [{ opacity: 0 }, { opacity: 1 }], 380)
      }
    })
  }

  function write(box, spec) {
    box.g.style.setProperty("--c", `var(--${spec[5]})`)
    const options = spec[7] || {}
    box.side = options.side
    box.label.textContent = spec[6]
    box.sub.textContent = options.sub || options.value || ""
    box.label.setAttribute("class", options.side ? "start" : "")
    box.sub.setAttribute("class", options.side ? "small start" : "small")
  }

  function place(box, textAlpha) {
    const [x, y, w, h, r] = box.now
    box.rect.setAttribute("x", x - w / 2)
    box.rect.setAttribute("y", y - h / 2)
    box.rect.setAttribute("width", Math.max(0, w))
    box.rect.setAttribute("height", Math.max(0, h))
    box.rect.setAttribute("rx", r)
    const gap = narrow.matches ? 15 : 12
    const pair = box.sub.textContent && !box.side
    box.label.setAttribute("x", box.side ? 24 : x)
    box.label.setAttribute("y", y + 6 - (pair ? gap : 0))
    box.sub.setAttribute("x", box.side ? x + w / 2 + 9 : x)
    box.sub.setAttribute("y", y + (box.side ? 5 : gap + 6))
    box.label.style.opacity = box.sub.style.opacity = textAlpha
    box.g.style.opacity = box.alpha
  }

  let shown = -1
  let run = 0
  function show(index) {
    if (index === shown) return
    shown = index
    const picture = pictures[index]
    buttons.forEach((button, i) => button.setAttribute("aria-current", i === index))
    svg.setAttribute("aria-label", `${picture.kind}: ${picture.ask}`)
    drawLines(picture)
    boxes.forEach((box, i) => {
      const spec = picture.boxes[i]
      box.from = box.now.slice()
      box.fromAlpha = box.alpha
      box.spec = spec
      box.toAlpha = spec ? 1 : 0
      box.to = spec ? spec.slice(0, 5) : [box.now[0], box.now[1], box.now[2] * 0.6, box.now[3] * 0.6, box.now[4]]
      box.written = false
    })
    const id = ++run
    const start = performance.now()
    const duration = calm.matches ? 1 : 720
    requestAnimationFrame(function step(now) {
      if (id !== run) return
      const t = Math.min(1, Math.max(0, (now - start) / duration))
      const e = 1 - Math.pow(1 - t, 4)
      for (const box of boxes) {
        if (t > 0.22 && !box.written) {
          box.written = true
          if (box.spec) write(box, box.spec)
        }
        box.now = box.from.map((v, i) => v + (box.to[i] - v) * e)
        box.alpha = box.fromAlpha + (box.toAlpha - box.fromAlpha) * Math.min(1, t * 2.5)
        place(box, t < 0.22 ? 1 - t / 0.22 : Math.max(0, (t - 0.35) / 0.4))
      }
      if (t < 1) requestAnimationFrame(step)
    })
  }

  const buttons = pictures.map((picture, i) => {
    const item = document.createElement("li")
    const button = document.createElement("button")
    button.type = "button"
    button.textContent = picture.ask
    button.addEventListener("click", () => {
      const box = button.getBoundingClientRect()
      window.scrollBy({ top: box.top + box.height / 2 - focusLine(), behavior: calm.matches ? "auto" : "smooth" })
      show(i)
    })
    item.append(button)
    list.append(item)
    return button
  })

  const focusLine = () => window.innerHeight * (narrow.matches ? 0.68 : 0.5)

  /** The question nearest the reading line is the one on show. */
  window.updatePictures = function () {
    const line = focusLine()
    let best = 0, distance = Infinity
    buttons.forEach((button, i) => {
      const box = button.getBoundingClientRect()
      const d = Math.abs(box.top + box.height / 2 - line)
      if (d < distance) [best, distance] = [i, d]
    })
    show(best)
  }
  window.updatePictures()
})()
