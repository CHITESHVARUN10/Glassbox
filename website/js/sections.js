// The scroll-linked sections below the opening: the app window, the reader and the agents.
(function () {
  "use strict"

  const calm = matchMedia("(prefers-reduced-motion: reduce)")
  const narrow = matchMedia("(max-width: 759px)")
  const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v))
  const mix = (a, b, t) => a + (b - a) * t
  const span = (v, a, b) => clamp((v - a) / (b - a))
  const ease = t => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2)
  const settle = t => 1 - Math.pow(1 - t, 3)

  /** How far a tall section has scrolled past its sticky view, 0 to 1. */
  function progress(section) {
    const box = section.getBoundingClientRect()
    return clamp(-box.top / Math.max(1, box.height - window.innerHeight))
  }

  // MARK: The app window, from one lit step out to the whole thing

  const app = document.querySelector(".app")
  const frame = app.querySelector(".app-frame")
  const appTitle = app.querySelector("h2")
  const appCaption = app.querySelector("figcaption")

  function updateApp(p) {
    if (narrow.matches) {
      // Too small to shrink: slide along the window instead.
      const room = frame.offsetWidth - window.innerWidth + 40
      frame.style.transform = `translateX(${(-mix(room * 0.24, room, ease(span(p, 0.1, 0.9)))).toFixed(1)}px)`
      appTitle.style.opacity = appCaption.style.opacity = 1
      return
    }
    const out = calm.matches ? 1 : ease(span(p, 0, 0.8))
    frame.style.transform = `scale(${mix(2.7, 1, out).toFixed(4)})`
    appTitle.style.opacity = appCaption.style.opacity = span(out, 0.86, 1).toFixed(3)
  }

  // MARK: The reader: a box drawn around a paragraph becomes its picture

  const reader = document.querySelector(".reader")
  const desk = reader.querySelector(".desk")
  const sheet = reader.querySelector(".sheet")
  const target = reader.querySelector(".clip-target")
  const clip = reader.querySelector(".clip")
  const drawing = clip.querySelector("svg")
  const SVG = "http://www.w3.org/2000/svg"

  // Four waits, drawn as squares: each twice as wide as the one before.
  const waits = [[1, "--blue"], [2, "--teal"], [4, "--orange"], [8, "--purple"]]
  const unit = 31
  const base = 288
  let cursor = 48
  const squares = waits.map(([seconds, color]) => {
    const g = document.createElementNS(SVG, "g")
    const side = seconds * unit
    const small = seconds === 1
    g.innerHTML = `<rect width="${side}" height="${side}" x="0" y="${-side}" rx="${Math.min(12, side * 0.16)}"
      style="fill:var(${color});fill-opacity:.16;stroke:var(${color});stroke-width:2"/>
      <text x="${side / 2}" y="${small ? -side - 11 : -side / 2 + 6}" text-anchor="middle">${seconds} s</text>`
    const x = cursor
    cursor += side
    drawing.append(g)
    return { g, x }
  })
  for (const [x, label, anchor] of [[48, "first failure", "start"], [cursor, "last try", "end"]]) {
    const text = document.createElementNS(SVG, "text")
    text.setAttribute("x", x)
    text.setAttribute("y", base + 27)
    text.setAttribute("class", "small")
    text.setAttribute("text-anchor", anchor)
    text.textContent = label
    drawing.append(text)
  }

  function updateReader(p) {
    const origin = desk.getBoundingClientRect()
    const area = target.getBoundingClientRect()
    const page = sheet.getBoundingClientRect()
    const pad = narrow.matches ? 8 : 14
    const start = { x: area.left - origin.left - pad, y: area.top - origin.top - pad, w: area.width + pad * 2, h: area.height + pad * 2 }
    const width = narrow.matches ? origin.width : Math.min(560, origin.width * 0.74)
    const end = narrow.matches
      ? { x: 0, y: page.bottom - origin.top - width * 0.66 + 24, w: width, h: width * 0.62 }
      : { x: origin.width - width, y: Math.min(start.y + 60, origin.height - width * 0.6 - 40), w: width, h: width * 0.6 }

    const drag = calm.matches ? 1 : settle(span(p, 0.06, 0.38))
    const move = calm.matches ? +(p > 0.3) : ease(span(p, 0.48, 0.76))
    clip.style.opacity = p > 0.06 || calm.matches ? 1 : 0
    clip.style.width = mix(start.w * drag, end.w, move) + "px"
    clip.style.height = mix(start.h * drag, end.h, move) + "px"
    clip.style.transform = `translate(${mix(start.x, end.x, move)}px, ${mix(start.y, end.y, move)}px)`
    clip.style.borderRadius = mix(10, 28, move) + "px"
    const fill = calm.matches ? move : span(p, 0.44, 0.54)
    clip.style.backgroundColor = `rgb(16 22 58 / ${mix(0.07, 1, fill)})`
    drawing.style.opacity = span(move, 0.5, 0.8)
    squares.forEach(({ g, x }, i) => {
      const grow = calm.matches ? 1 : settle(span(p, 0.62 + i * 0.065, 0.74 + i * 0.065))
      g.setAttribute("transform", `translate(${x} ${base}) scale(${Math.max(0.001, grow)})`)
      g.style.opacity = grow > 0.02 ? 1 : 0
    })
  }

  // MARK: The agents' names, each stretched to fill the same width. A name too short to reach
  // the edge at its widest is set larger until it does.

  const agents = document.querySelector(".agents")
  const names = [...agents.querySelectorAll(".names span")]
  let stretches = null

  function fitNames() {
    const block = names[0].parentElement
    const room = block.clientWidth
    stretches = names.map(name => {
      name.style.fontSize = ""
      name.style.fontStretch = "150%"
      const widest = name.offsetWidth
      if (widest < room) {
        name.style.fontSize = parseFloat(getComputedStyle(name).fontSize) * (room / widest) * 0.998 + "px"
        return 150
      }
      let low = 50, high = 150
      for (let i = 0; i < 9; i++) {
        const middle = (low + high) / 2
        name.style.fontStretch = middle + "%"
        if (name.offsetWidth > room) high = middle
        else low = middle
      }
      return low
    })
    updateAgents()
  }

  function updateAgents() {
    if (!stretches) return
    const box = agents.getBoundingClientRect()
    if (box.top > window.innerHeight || box.bottom < 0) return
    names.forEach((name, i) => {
      const line = name.getBoundingClientRect()
      const seen = calm.matches ? 1 : settle(span(window.innerHeight - line.top, window.innerHeight * 0.02, window.innerHeight * 0.34))
      name.style.fontStretch = mix(50, stretches[i], seen).toFixed(1) + "%"
    })
  }

  // MARK: Permission levels

  const levels = [
    ["Explain", ["Yes", "No", "Read-only ones"]],
    ["Ask", ["Yes", "Asks you first", "Asks you first"]],
    ["Auto-edit", ["Yes", "Yes, in the project", "Asks you first"]],
    ["Full access", ["Yes", "Yes", "Yes"]],
  ]
  const group = document.querySelector(".levels")
  const rights = document.querySelector(".rights")
  const answers = ["Read files", "Edit files", "Run commands"].map(name => {
    const row = document.createElement("div")
    row.innerHTML = `<dt>${name}</dt><dd></dd>`
    rights.append(row)
    return row.lastElementChild
  })
  const radios = levels.map(([name], i) => {
    const button = document.createElement("button")
    button.type = "button"
    button.setAttribute("role", "radio")
    button.textContent = name
    button.addEventListener("click", () => choose(i))
    button.addEventListener("keydown", event => {
      const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key]
      if (!by) return
      event.preventDefault()
      const next = (i + by + levels.length) % levels.length
      choose(next)
      radios[next].focus()
    })
    group.append(button)
    return button
  })
  function choose(index) {
    group.style.setProperty("--at", index)
    radios.forEach((radio, i) => {
      radio.setAttribute("aria-checked", i === index)
      radio.tabIndex = i === index ? 0 : -1
    })
    answers.forEach((answer, i) => { answer.textContent = levels[index][1][i] })
  }
  choose(0)

  // MARK: Scroll

  const smooth = { app: null, reader: null }
  let last = 0
  function near(section) {
    const box = section.getBoundingClientRect()
    return box.top < window.innerHeight * 1.2 && box.bottom > -window.innerHeight * 0.2
  }
  function follow(key, goal, dt) {
    const from = smooth[key]
    if (from === null || calm.matches) return (smooth[key] = goal)
    const next = from + (goal - from) * (1 - Math.exp(-dt * 11))
    return (smooth[key] = Math.abs(goal - next) < 0.0003 ? goal : next)
  }
  function tick(now) {
    requestAnimationFrame(tick)
    const dt = Math.min(0.05, (now - last) / 1000)
    last = now
    if (near(app)) updateApp(follow("app", progress(app), dt))
    if (near(reader)) updateReader(follow("reader", progress(reader), dt))
  }
  requestAnimationFrame(tick)

  const pictures = document.querySelector(".pictures")
  function onScroll() {
    if (near(pictures)) window.updatePictures()
    updateAgents()
  }
  window.addEventListener("scroll", onScroll, { passive: true })
  let width = window.innerWidth
  window.addEventListener("resize", () => {
    onScroll()
    if (window.innerWidth === width) return
    width = window.innerWidth
    fitNames()
  })
  document.fonts.load('600 80px "Anybody"').then(fitNames, fitNames)
})()
