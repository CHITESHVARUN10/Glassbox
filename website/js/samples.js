// The small project this page explains. The code wall, the walkthrough and the app screenshot
// all use these same files, so every line number on the page is real.
(function () {
  "use strict"

  const files = {
    "server.ts": `import { allow } from "./limit"
import { readSession } from "./session"
import { getProfile } from "./cache"

export async function handle(req: Request) {
  const url = new URL(req.url)
  const handle = url.pathname.slice(3)

  if (!allow(clientIp(req))) {
    return new Response("Slow down", { status: 429 })
  }

  const session = await readSession(req)
  if (!session) {
    return new Response("Sign in", { status: 401 })
  }

  const profile = await getProfile(handle)
  return Response.json(profile)
}

function clientIp(req: Request) {
  return req.headers.get("x-real-ip") ?? "unknown"
}`,
    "limit.ts": `const LIMIT = 60
const REFILL = LIMIT / 60_000

type Bucket = { tokens: number; at: number }
const buckets = new Map<string, Bucket>()

export function allow(ip: string) {
  const now = Date.now()
  const b = buckets.get(ip) ?? { tokens: LIMIT, at: now }

  b.tokens += (now - b.at) * REFILL
  b.tokens = Math.min(LIMIT, b.tokens)
  b.at = now
  buckets.set(ip, b)

  if (b.tokens < 1) return false
  b.tokens -= 1
  return true
}`,
    "session.ts": `import { hmac, safeEqual } from "./crypto"

export async function readSession(req: Request) {
  const token = cookie(req, "session")
  if (!token) return null

  const [body, signature] = token.split(".")
  const expected = await hmac(body, SECRET)
  if (!safeEqual(signature, expected)) return null

  const session = JSON.parse(atob(body))
  return session.expires > Date.now() ? session : null
}

function cookie(req: Request, name: string) {
  const all = req.headers.get("cookie") ?? ""
  const hit = all.split("; ").find(c => c.startsWith(name + "="))
  return hit?.slice(name.length + 1)
}`,
    "cache.ts": `import { findProfile } from "./profiles"
import { redis } from "./redis"

const TTL = 300

export async function getProfile(handle: string) {
  const key = \`profile:\${handle}\`

  const hit = await redis.get(key)
  if (hit) return JSON.parse(hit)

  const profile = await findProfile(handle)
  await redis.set(key, JSON.stringify(profile), { ex: TTL })
  return profile
}

export function forget(handle: string) {
  return redis.del(\`profile:\${handle}\`)
}`,
    "profiles.ts": `import { sql } from "./db"

export type Profile = {
  handle: string
  name: string
  joined: Date
}

export async function findProfile(handle: string) {
  const [row] = await sql<Profile[]>\`
    SELECT handle, name, joined
    FROM profiles
    WHERE handle = \${handle}
  \`
  return row ?? null
}`,
  }

  const rules = [
    ["comment", /\/\/.*/y],
    ["string", /"(?:[^"\\]|\\.)*"/y],
    ["string", /`[^`]*`?/y],
    ["number", /\b\d[\d_]*\b/y],
    ["keyword", /\b(?:import|from|export|async|await|function|const|if|return|new|type|null|true|false|SELECT|FROM|WHERE)\b/y],
    ["type", /\b[A-Z][A-Za-z]*\b/y],
    ["function", /\b[a-z][A-Za-z]*(?=[(<])/y],
    ["name", /\b\w+\b/y],
    ["space", /\s+/y],
    ["punctuation", /[^\w\s]/y],
  ]

  /** Splits one line into [kind, text] pairs. */
  function tokenize(line) {
    const out = []
    let at = 0
    while (at < line.length) {
      for (const [kind, rule] of rules) {
        rule.lastIndex = at
        const match = rule.exec(line)
        if (!match) continue
        out.push([kind, match[0]])
        at += match[0].length
        break
      }
    }
    return out
  }

  window.Samples = { files, tokenize }
})()
