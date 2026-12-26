// Draws the outside world (the code wall) with a slab of glass lying on it. The middle of the
// slab is a hole: whatever sits under the canvas shows through. Its rounded edge bends the code
// beneath it and splits it into colours, the way a thick piece of glass does.
(function () {
  "use strict"

  const vertex = `
    attribute vec2 a;
    void main() { gl_Position = vec4(a, 0.0, 1.0); }`

  const fragment = `
    precision highp float;
    uniform vec2 uSize;        // canvas size in CSS pixels
    uniform float uDpr;
    uniform vec4 uPane;        // centre x, centre y, half width, half height
    uniform float uRadius;
    uniform float uBevel;
    uniform vec2 uLight;       // direction the light comes from
    uniform sampler2D uWall;   // the code
    uniform sampler2D uFull;   // the code plus the headline, for the refraction
    uniform vec3 uGround;
    uniform vec3 uInk;

    float box(vec2 p, vec2 half_, float r) {
      vec2 q = abs(p) - half_ + r;
      return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
    }
    vec3 wall(vec2 p) { return texture2D(uWall, p / uSize).rgb; }
    vec3 full(vec2 p) { return texture2D(uFull, clamp(p / uSize, 0.0, 1.0)).rgb; }

    void main() {
      vec2 p = vec2(gl_FragCoord.x, uSize.y * uDpr - gl_FragCoord.y) / uDpr;
      vec2 q = p - uPane.xy;
      float d = box(q, uPane.zw, uRadius);
      vec2 e = vec2(0.75, 0.0);
      vec2 n = normalize(vec2(
        box(q + e.xy, uPane.zw, uRadius) - box(q - e.xy, uPane.zw, uRadius),
        box(q + e.yx, uPane.zw, uRadius) - box(q - e.yx, uPane.zw, uRadius)) + 1e-5);

      // Outside: the wall, and the slab's shadow in the colour of the glass.
      vec3 outside = wall(p);
      float s = box(q - vec2(-uLight.x, -uLight.y) * 22.0, uPane.zw - 4.0, uRadius);
      float shade = exp(-max(s, 0.0) / 20.0) * 0.42 + exp(-max(d, 0.0) / 3.0) * 0.30;
      outside *= mix(vec3(1.0), vec3(0.36, 0.56, 0.56), clamp(shade, 0.0, 0.8));

      // The edge, from 0 at the rim to 1 where the flat glass starts. A rounded edge bends hardest
      // at the rim, so the code there is squeezed and its colours come apart.
      float t = clamp(-d / uBevel, 0.0, 1.0);
      float slope = 1.0 - t;
      float bend = uBevel * (0.15 + 1.9 * slope * slope);
      float split = 0.05 + 0.12 * slope;
      vec3 bent = vec3(
        full(p - n * bend * (1.0 - split)).r,
        full(p - n * bend).g,
        full(p - n * bend * (1.0 + split)).b);
      float facing = dot(n, uLight);
      float lit = max(facing, 0.0), far = max(-facing, 0.0);

      vec3 rim = bent * mix(vec3(0.88, 0.97, 0.96), vec3(0.66, 0.84, 0.82), t);
      rim *= 1.0 - 0.30 * far * smoothstep(0.0, 0.5, slope);
      // Hard highlights: one along the lit rim, one thrown onto the far side from inside.
      rim += vec3(1.0) * pow(lit, 1.5) * smoothstep(0.09, 0.02, abs(t - 0.15)) * 0.9;
      rim += vec3(0.86, 1.0, 0.96) * pow(far, 1.5) * smoothstep(0.12, 0.0, abs(t - 0.78)) * 0.45;
      rim += vec3(0.9, 1.0, 0.98) * smoothstep(1.3, 0.0, abs(d + 0.8)) * (0.25 + 0.5 * lit);
      // The dark line where the edge meets the flat.
      rim = mix(rim, uInk, smoothstep(3.2, 0.4, uBevel + d) * 0.85);

      float aa = clamp(0.5 - d * uDpr, 0.0, 1.0);
      float cover = clamp((uBevel + d) * uDpr + 0.5, 0.0, 1.0);
      vec4 glass = vec4(rim * cover, cover);
      gl_FragColor = mix(vec4(outside, 1.0), glass, aa);
    }`

  function compile(gl, type, source) {
    const shader = gl.createShader(type)
    gl.shaderSource(shader, source)
    gl.compileShader(shader)
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader))
    return shader
  }

  function hexToRgb(hex) {
    const v = parseInt(hex.replace("#", ""), 16)
    return [((v >> 16) & 255) / 255, ((v >> 8) & 255) / 255, (v & 255) / 255]
  }

  /** WebGL renderer, or null when WebGL isn't available. */
  function createGL(canvas) {
    const gl = canvas.getContext("webgl", { alpha: true, premultipliedAlpha: true, antialias: false })
    if (!gl) return null
    const program = gl.createProgram()
    try {
      gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vertex))
      gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fragment))
    } catch (error) {
      console.warn("Glass shader failed, using the flat version.", error)
      return null
    }
    gl.linkProgram(program)
    gl.useProgram(program)
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW)
    const position = gl.getAttribLocation(program, "a")
    gl.enableVertexAttribArray(position)
    gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0)

    const at = {}
    for (const name of ["uSize", "uDpr", "uPane", "uRadius", "uBevel", "uLight", "uWall", "uFull", "uGround", "uInk"]) {
      at[name] = gl.getUniformLocation(program, name)
    }
    const textures = [0, 1].map(unit => {
      const texture = gl.createTexture()
      gl.activeTexture(gl.TEXTURE0 + unit)
      gl.bindTexture(gl.TEXTURE_2D, texture)
      for (const [key, value] of [
        [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
        [gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      ]) gl.texParameteri(gl.TEXTURE_2D, key, value)
      return texture
    })
    gl.uniform1i(at.uWall, 0)
    gl.uniform1i(at.uFull, 1)

    let size = { w: 1, h: 1, dpr: 1 }
    return {
      setWorld(world, colors) {
        size = world
        canvas.width = Math.round(world.w * world.dpr)
        canvas.height = Math.round(world.h * world.dpr)
        gl.viewport(0, 0, canvas.width, canvas.height)
        ;[world.wall, world.full].forEach((source, unit) => {
          gl.activeTexture(gl.TEXTURE0 + unit)
          gl.bindTexture(gl.TEXTURE_2D, textures[unit])
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, source)
        })
        gl.uniform2f(at.uSize, canvas.width / world.dpr, canvas.height / world.dpr)
        gl.uniform1f(at.uDpr, world.dpr)
        gl.uniform3fv(at.uGround, hexToRgb(colors.ground))
        gl.uniform3fv(at.uInk, hexToRgb(colors.ink))
      },
      draw(pane) {
        gl.uniform4f(at.uPane, pane.x + pane.w / 2, pane.y + pane.h / 2, pane.w / 2, pane.h / 2)
        gl.uniform1f(at.uRadius, pane.radius)
        gl.uniform1f(at.uBevel, pane.bevel)
        gl.uniform2f(at.uLight, pane.light[0], pane.light[1])
        gl.drawArrays(gl.TRIANGLES, 0, 3)
      },
    }
  }

  /** The same picture without refraction, for browsers with no WebGL. */
  function createFlat(canvas) {
    const ctx = canvas.getContext("2d")
    let world = null
    return {
      setWorld(next) {
        world = next
        canvas.width = Math.round(world.w * world.dpr)
        canvas.height = Math.round(world.h * world.dpr)
      },
      draw(pane) {
        ctx.setTransform(1, 0, 0, 1, 0, 0)
        ctx.globalCompositeOperation = "source-over"
        ctx.drawImage(world.wall, 0, 0)
        ctx.scale(world.dpr, world.dpr)
        ctx.beginPath()
        ctx.roundRect(pane.x, pane.y, pane.w, pane.h, pane.radius)
        ctx.globalCompositeOperation = "destination-out"
        ctx.fill()
        ctx.globalCompositeOperation = "source-over"
        ctx.lineWidth = 2
        ctx.strokeStyle = "#fff"
        ctx.stroke()
      },
    }
  }

  window.Glass = {
    /** Returns { canvas, setWorld, draw }. A canvas that already gave out a WebGL context can't
        give out a 2D one, so the fallback swaps in a fresh copy. */
    create(canvas) {
      const renderer = createGL(canvas)
      if (renderer) return { canvas, ...renderer }
      const copy = canvas.cloneNode()
      canvas.replaceWith(copy)
      return { canvas: copy, ...createFlat(copy) }
    },
  }
})()
