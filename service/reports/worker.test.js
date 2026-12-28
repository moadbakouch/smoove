// node --test
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import worker, { handle, tidy, LIMITS } from "./worker.js";

const KEY = "k".repeat(43);
const hash = (s) => createHash("sha256").update(s).digest("hex");
/** D1 and KV, as far as they are used, on the SQLite that comes with Node. */
function service() {
  const db = new DatabaseSync(":memory:");
  db.exec(readFileSync(new URL("./schema.sql", import.meta.url), "utf8"));
  const prepare = (sql) => {
    let args = [];
    // Numbered places get their values by number, as D1 does it.
    const all = () => {
      const s = db.prepare(sql);
      return /\?\d/.test(sql) ? s.all(Object.fromEntries(args.map((v, i) => [`?${i + 1}`, v]))) : s.all(...args);
    };
    const self = { bind: (...a) => ((args = a), self), run: async () => all(), first: async () => all()[0] ?? null, all: async () => ({ results: all() }) };
    return self;
  };
  const files = new Map();
  const FILES = {
    put: async (k, v) => void files.set(k, new Uint8Array(await new Response(v).arrayBuffer())),
    get: async (k) => (files.has(k) ? new Response(files.get(k)).body : null),
    delete: async (k) => void files.delete(k),
  };
  return { DB: { prepare }, FILES, OWNER: hash(KEY), SALT: "salt", db, files };
}
const ask = (env, method, path, { body, headers = {}, key, ip = "1.2.3.4", now } = {}) => {
  const h = { "cf-connecting-ip": ip, ...(key ? { authorization: `Bearer ${key}` } : {}), ...headers };
  if (body !== undefined) h["content-length"] ??= String(body.length);
  const r = new Request(`https://x.example${path}`, { method, headers: h, body, duplex: "half" });
  return now === undefined ? worker.fetch(r, env) : handle(r, env, now).catch((e) => new Response(e.message, { status: e.status ?? 599 }));
};
const send = (env, r, o) => ask(env, "POST", "/reports", { body: JSON.stringify(r), ...o });
const reports = async (env) => (await ask(env, "GET", "/reports", { key: KEY })).json();

test("a report with files gets to the owner, and is gone after that", async () => {
  const env = service();
  const file = new Uint8Array([1, 2, 3, 4]);
  const r = await send(env, { name: " Ada ", text: "It broke.\r\nTwice.", about: "Smoove 0.5.0", files: [{ name: "a/b.PNG", size: 4 }, { name: "log.txt", size: 9 }] });
  assert.equal(r.status, 201);
  const { id, upload } = await r.json();
  assert.equal((await ask(env, "PUT", `/reports/${id}/files/0`, { body: file, headers: { "x-upload": upload } })).status, 200);
  const all = await reports(env);
  assert.equal(all.unseen, 1);
  const [one] = all.reports;
  assert.deepEqual([one.name, one.text, one.about, one.seen], ["Ada", "It broke.\nTwice.", "Smoove 0.5.0", false]);
  assert.deepEqual(one.files, [{ name: "a_b.PNG", size: 4, arrived: true }, { name: "log.txt", size: 9, arrived: false }]);
  assert.ok(!("upload" in one));
  const back = await ask(env, "GET", `/reports/${id}/files/0`, { key: KEY });
  assert.deepEqual(new Uint8Array(await back.arrayBuffer()), file);
  assert.equal((await ask(env, "GET", `/reports/${id}/files/1`, { key: KEY })).status, 404);
  await ask(env, "POST", `/reports/${id}/seen`, { key: KEY });
  assert.equal((await reports(env)).unseen, 0);
  assert.equal((await ask(env, "DELETE", `/reports/${id}`, { key: KEY })).status, 200);
  assert.equal((await reports(env)).reports.length, 0);
  assert.equal(env.files.size, 0);
});
test("nobody else reads, fetches or deletes", async () => {
  const env = service();
  const { id } = await (await send(env, { text: "secret", files: [{ name: "a.png", size: 1 }] })).json();
  for (const key of [undefined, "x".repeat(43), hash(KEY), KEY + "x"]) {
    for (const [m, p] of [["GET", "/reports"], ["GET", `/reports/${id}/files/0`], ["DELETE", `/reports/${id}`], ["POST", `/reports/${id}/seen`]]) {
      const r = await ask(env, m, p, { key });
      assert.equal(r.status, 401, `${m} ${p}`);
      assert.ok(!(await r.text()).includes("secret"));
    }
  }
  // Without a key set up, there is no owner at all.
  assert.equal((await ask({ ...env, OWNER: "" }, "GET", "/reports", { key: KEY })).status, 401);
  assert.equal((await reports(env)).reports.length, 1);
});
test("files only from whoever wrote, once, and as announced", async () => {
  const env = service();
  const { id, upload } = await (await send(env, { text: "x", files: [{ name: "a.png", size: 3 }] })).json();
  const put = (n, body, token) => ask(env, "PUT", `/reports/${id}/files/${n}`, { body: new Uint8Array(body), headers: { "x-upload": token } });
  assert.equal((await put(0, 3, "wrong")).status, 401);
  assert.equal((await put(0, 4, upload)).status, 400);
  assert.equal((await put(1, 3, upload)).status, 409);
  assert.equal((await put(0, 3, upload)).status, 200);
  assert.equal((await put(0, 3, upload)).status, 409);
  const late = Math.floor(Date.now() / 1000) + 7200;
  const other = await (await send(env, { text: "x", files: [{ name: "a.png", size: 3 }] })).json();
  assert.equal((await ask(env, "PUT", `/reports/${other.id}/files/0`, { body: new Uint8Array(3), headers: { "x-upload": other.upload }, now: late })).status, 409);
});
test("what makes no sense is refused", async () => {
  const env = service();
  const bad = [
    [{ text: "" }, 400], [{ text: "  \n " }, 400], [{}, 400], [{ text: 5 }, 400], [{ text: "x".repeat(LIMITS.text + 1) }, 413], [{ text: "x", name: "n".repeat(81) }, 413],
    [{ text: "x", files: Array(4).fill({ name: "a.png", size: 1 }) }, 400], [{ text: "x", files: [{ name: "a.exe", size: 1 }] }, 415], [{ text: "x", files: [{ name: "png", size: 1 }] }, 415],
    [{ text: "x", files: [{ name: "a.png", size: LIMITS.file + 1 }] }, 413], [{ text: "x", files: [{ name: "a.png", size: -1 }] }, 413], [{ text: "x", files: [null] }, 400], [null, 400],
  ];
  for (const [r, status] of bad) assert.equal((await send(env, r)).status, status, JSON.stringify(r)?.slice(0, 60));
  assert.equal((await ask(env, "POST", "/reports", { body: "{" })).status, 400);
  assert.equal((await ask(env, "POST", "/reports", { body: "x".repeat(LIMITS.body + 1) })).status, 413);
  assert.equal((await ask(env, "GET", "/")).status, 404);
  assert.equal((await ask(env, "PATCH", "/reports", { body: "", key: KEY })).status, 405);
  assert.equal((await reports(env)).reports.length, 0);
});
test("text cannot pretend to be something else", async () => {
  const env = service();
  await send(env, { text: "a\u202egnp.exe\u0000b\tc", name: "x\ny'); DROP TABLE reports;--" });
  const [r] = (await reports(env)).reports;
  assert.equal(r.text, "a gnp.exe b c");
  assert.equal(r.name, "x y'); DROP TABLE reports;--");
});
test("not too many from one place, and no address is kept", async () => {
  const env = service();
  const now = 1_800_000_000;
  const one = (ip, at) => send(env, { text: "x" }, { ip, now: at });
  for (let i = 0; i < LIMITS.perHour; i++) assert.equal((await one("9.9.9.9", now + i)).status, 201);
  assert.equal((await one("9.9.9.9", now + 60)).status, 429);
  assert.equal((await one("8.8.8.8", now + 60)).status, 201);
  assert.equal((await one("9.9.9.9", now + 3700)).status, 201, "an hour later");
  assert.ok(!JSON.stringify(env.db.prepare("SELECT * FROM visits").all()).includes("9.9.9.9"));
  await one("7.7.7.7", now + 3 * 86400);
  assert.equal(env.db.prepare("SELECT COUNT(*) AS n FROM visits").get().n, 1, "the old ones are forgotten");
});
test("not too many in a day, and never more than there is room for", async () => {
  const env = service();
  const now = 1_800_000_000;
  for (let i = 0; i < LIMITS.perDay; i++) assert.equal((await send(env, { text: "x" }, { ip: `ip${i}`, now })).status, 201);
  assert.equal((await send(env, { text: "x" }, { ip: "new", now })).status, 429);
  const full = service();
  full.db.prepare("INSERT INTO reports VALUES ('a', 1, '', 'x', '', ?, 0, '', 0)").run(JSON.stringify([{ name: "a.png", size: LIMITS.room - 5 }]));
  assert.equal((await send(full, { text: "x", files: [{ name: "a.png", size: 6 }] })).status, 507);
  assert.equal((await send(full, { text: "x" })).status, 201, "words always fit");
});
test("page by page, the newest first", async () => {
  const env = service();
  for (let i = 0; i < 60; i++) await send(env, { text: `n${i}` }, { ip: `ip${i}`, now: 1000 + Math.floor(i / 7) });
  const first = (await reports(env)).reports;
  assert.deepEqual([first.length, first[0].text], [50, "n59"]);
  const next = await (await ask(env, "GET", `/reports?before=${first.at(-1).n}`, { key: KEY })).json();
  assert.deepEqual([next.reports.length, next.reports.at(-1).text], [10, "n0"]);
});
test("what is older than 180 days goes with its files, and nothing else", async () => {
  const env = service();
  const day = 86400, now = 1_800_000_000;
  const old = { text: "old", files: [{ name: "a.png", size: 1 }] };
  for (const [ago, text] of [[181, "old"], [180.5, "old too"], [179, "young"], [0, "new"]]) {
    const at = Math.floor(now - ago * day);
    const { id, upload } = await (await send(env, { ...old, text }, { now: at, ip: `1.1.1.${text.length}` })).json();
    assert.equal((await ask(env, "PUT", `/reports/${id}/files/0`, { body: new Uint8Array(1), headers: { "x-upload": upload }, now: at })).status, 200);
  }
  await tidy(env, now);
  assert.deepEqual((await reports(env)).reports.map((r) => r.text), ["new", "young"]);
  assert.equal(env.files.size, 2);
  assert.equal(env.db.prepare("SELECT COUNT(*) AS n FROM visits").get().n, 1);
  // One that cannot go does not keep the others, and is tried again the next day.
  const del = env.FILES.delete;
  let first = true;
  env.FILES.delete = async (k) => { if (first) { first = false; throw new Error("busy"); } return del(k); };
  await assert.rejects(tidy(env, now + 181 * day));
  assert.equal((await reports(env)).reports.length, 1);
  await tidy(env, now + 181 * day);
  assert.equal((await reports(env)).reports.length, 0);
  assert.equal(env.files.size, 0);
});
