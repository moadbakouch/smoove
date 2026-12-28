// Reports about Smoove. Anybody may send one. Only the owner of the key can read, fetch or delete them: this service knows
// nothing but the SHA-256 of that key. It keeps no address of anybody.
//
//   POST   /reports                 { name, text, about, files: [{ name, size }] }  ->  { id, upload }
//   PUT    /reports/<id>/files/<n>  the file; header X-Upload
//   GET    /reports?before=<n>      owner
//   POST   /reports/<id>/seen       owner
//   GET    /reports/<id>/files/<n>  owner
//   DELETE /reports/<id>            owner
//
// Once a day it deletes what is older than 180 days.
//
// Bindings: DB (D1), FILES (KV), OWNER (secret: the SHA-256 of the key, in hexadecimal letters), SALT (secret: anything).

export const LIMITS = {
  name: 80,
  text: 8000,
  about: 2000,
  files: 3,
  // The store takes no more than 25 MiB for one.
  file: 20 * 1024 * 1024,
  body: 64 * 1024,
  perHour: 5,
  perDay: 200,
  // The free store holds 1 GB; what is left is for the last ones on their way.
  room: 900 * 1024 * 1024,
  page: 50,
  // PRIVACY.md may say so once this is online.
  keepDays: 180,
};
// Nothing that runs when it is opened.
const KINDS = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "webm", "txt", "log"];
const HOUR = 3600, DAY = 86400;

class Refusal extends Error {
  constructor(status, what) {
    super(what);
    this.status = status;
  }
}
const answer = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json", "cache-control": "no-store" } });
const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
const sha = async (s) => hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)));
const random = (n) => hex(crypto.getRandomValues(new Uint8Array(n)));
/** Takes as long for a wrong one as for the right one. */
function same(a, b) {
  if (a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return d === 0;
}

/** Text from outside: no control characters except line breaks where they belong. */
function clean(v, most, lines) {
  if (typeof v !== "string") throw new Refusal(400, "text expected");
  const s = v.replace(/\r\n?/g, "\n").replace(lines ? /[\u0000-\u0009\u000b-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g : /[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g, " ").trim();
  if ([...s].length > most) throw new Refusal(413, "too long");
  return s;
}
function fileList(v) {
  if (v === undefined) return [];
  if (!Array.isArray(v) || v.length > LIMITS.files) throw new Refusal(400, "too many files");
  return v.map((f) => {
    const name = clean(f?.name, 120, false).replace(/[\\/:*?"<>|]/g, "_");
    const kind = name.includes(".") ? name.split(".").pop().toLowerCase() : "";
    if (!KINDS.includes(kind)) throw new Refusal(415, "this kind of file is not accepted");
    if (!Number.isInteger(f.size) || f.size < 1 || f.size > LIMITS.file) throw new Refusal(413, "file too large");
    return { name, size: f.size };
  });
}

async function owner(request, env) {
  const given = /^Bearer ([\w-]{20,200})$/.exec(request.headers.get("authorization") ?? "")?.[1];
  if (!given || !env.OWNER || !same(await sha(given), env.OWNER.trim().toLowerCase())) throw new Refusal(401, "not yours");
}

/** Counts this visit, unless there were too many already. */
async function welcome(request, env, now) {
  const from = request.headers.get("cf-connecting-ip") ?? "";
  const day = Math.floor(now / DAY);
  const place = (await sha(`${env.SALT}|${day}|${from}`)).slice(0, 32);
  await env.DB.prepare("DELETE FROM visits WHERE at < ?").bind(now - DAY).run();
  // In one statement, so that several at once cannot slip through together.
  const mine = await env.DB.prepare(
    "INSERT INTO visits (place, at, count) VALUES (?1, ?2, 1) ON CONFLICT (place) DO UPDATE SET count = CASE WHEN at < ?2 - ?3 THEN 1 ELSE count + 1 END, at = CASE WHEN at < ?2 - ?3 THEN ?2 ELSE at END RETURNING count",
  ).bind(place, now, HOUR).first();
  if (mine.count > LIMITS.perHour) throw new Refusal(429, "too many reports for now");
  const today = await env.DB.prepare("SELECT COUNT(*) AS n FROM reports WHERE at > ?").bind(now - DAY).first();
  if (today.n >= LIMITS.perDay) throw new Refusal(429, "too many reports for now");
}

async function take(request, env, now) {
  if (Number(request.headers.get("content-length") ?? 0) > LIMITS.body) throw new Refusal(413, "too long");
  const raw = await request.text();
  if (raw.length > LIMITS.body) throw new Refusal(413, "too long");
  let r;
  try {
    r = JSON.parse(raw);
  } catch {
    throw new Refusal(400, "not JSON");
  }
  if (!r || typeof r !== "object") throw new Refusal(400, "not a report");
  const [name, text, about, files] = [clean(r.name ?? "", LIMITS.name, false), clean(r.text, LIMITS.text, true), clean(r.about ?? "", LIMITS.about, true), fileList(r.files)];
  if (!text) throw new Refusal(400, "nothing written");
  await welcome(request, env, now);
  if (files.length) {
    const used = await env.DB.prepare("SELECT COALESCE(SUM(json_extract(f.value, '$.size')), 0) AS n FROM reports, json_each(reports.files) AS f").first();
    if (used.n + files.reduce((n, f) => n + f.size, 0) > LIMITS.room) throw new Refusal(507, "no room for files");
  }
  const [id, upload] = [random(16), random(24)];
  await env.DB.prepare("INSERT INTO reports (id, at, name, text, about, files, upload) VALUES (?, ?, ?, ?, ?, ?, ?)").bind(id, now, name, text, about, JSON.stringify(files), await sha(upload)).run();
  return answer({ id, upload }, 201);
}

async function report(env, id) {
  const r = await env.DB.prepare("SELECT * FROM reports WHERE id = ?").bind(id).first();
  if (!r) throw new Refusal(404, "no such report");
  return { ...r, files: JSON.parse(r.files) };
}
async function put(request, env, id, n, now) {
  const r = await report(env, id);
  if (!same(await sha(request.headers.get("x-upload") ?? ""), r.upload)) throw new Refusal(401, "not yours");
  const f = r.files[n];
  // Each file once, and not long after the report.
  if (!f || r.arrived & (1 << n) || now - r.at > HOUR) throw new Refusal(409, "not expected");
  if (Number(request.headers.get("content-length")) !== f.size || !request.body) throw new Refusal(400, "not the size that was announced");
  await env.FILES.put(`${id}/${n}`, request.body);
  await env.DB.prepare("UPDATE reports SET arrived = arrived | ? WHERE id = ?").bind(1 << n, id).run();
  return answer({});
}
async function list(url, env) {
  const before = Number(url.searchParams.get("before")) || Number.MAX_SAFE_INTEGER;
  const { results } = await env.DB.prepare("SELECT rowid AS n, * FROM reports WHERE rowid < ? ORDER BY rowid DESC LIMIT ?").bind(before, LIMITS.page).all();
  const fresh = await env.DB.prepare("SELECT COUNT(*) AS n FROM reports WHERE seen = 0").first();
  return answer({
    unseen: fresh.n,
    reports: results.map((r) => ({
      n: r.n, id: r.id, at: r.at, name: r.name, text: r.text, about: r.about, seen: !!r.seen,
      files: JSON.parse(r.files).map((f, n) => ({ ...f, arrived: !!(r.arrived & (1 << n)) })),
    })),
  });
}
async function fetchFile(env, id, n) {
  const r = await report(env, id);
  const body = r.files[n] && r.arrived & (1 << n) ? await env.FILES.get(`${id}/${n}`, "stream") : null;
  if (!body) throw new Refusal(404, "no such file");
  return new Response(body, { headers: { "content-type": "application/octet-stream", "content-length": String(r.files[n].size), "cache-control": "no-store", "x-content-type-options": "nosniff" } });
}
async function remove(env, id) {
  const r = await report(env, id);
  await Promise.all(r.files.map((_, n) => env.FILES.delete(`${id}/${n}`)));
  await env.DB.prepare("DELETE FROM reports WHERE id = ?").bind(id).run();
  return answer({});
}

export async function handle(request, env, now = Math.floor(Date.now() / 1000)) {
  const url = new URL(request.url);
  const m = /^\/reports(?:\/([0-9a-f]{32})(?:\/(seen|files\/([0-2])))?)?$/.exec(url.pathname);
  if (!m) throw new Refusal(404, "nothing here");
  const [, id, part, n] = m;
  const what = `${request.method} ${id ? (n !== undefined ? "file" : part ?? "one") : "all"}`;
  if (what === "POST all") return take(request, env, now);
  if (what === "PUT file") return put(request, env, id, Number(n), now);
  await owner(request, env);
  switch (what) {
    case "GET all": return list(url, env);
    case "GET file": return fetchFile(env, id, Number(n));
    case "DELETE one": return remove(env, id);
    case "POST seen":
      await env.DB.prepare("UPDATE reports SET seen = 1 WHERE id = ?").bind(id).run();
      return answer({});
  }
  throw new Refusal(405, "not like that");
}

/** Once a day: reports that are too old go with their files, and so does the count of visits. */
export async function tidy(env, now = Math.floor(Date.now() / 1000)) {
  await env.DB.prepare("DELETE FROM visits WHERE at < ?").bind(now - DAY).run();
  const { results } = await env.DB.prepare("SELECT id FROM reports WHERE at < ?").bind(now - LIMITS.keepDays * DAY).all();
  // One that does not go must not keep the others.
  const gone = await Promise.allSettled(results.map((r) => remove(env, r.id)));
  const bad = gone.find((g) => g.status === "rejected");
  if (bad) throw bad.reason;
}

export default {
  scheduled: (_, env, ctx) => ctx.waitUntil(tidy(env)),
  async fetch(request, env) {
    try {
      return await handle(request, env);
    } catch (e) {
      if (e instanceof Refusal) return answer({ error: e.message }, e.status);
      // Nothing about the inside gets out.
      console.error(e);
      return answer({ error: "something went wrong" }, 500);
    }
  },
};
