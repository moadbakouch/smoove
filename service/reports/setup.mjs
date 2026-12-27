// Puts the service on your own Cloudflare account. Run it again after a change, nothing is made twice:
//   node setup.mjs <path of smoove.exe>
// It asks Cloudflare who you are in your browser. The key that reads the reports is made by Smoove, stays on this computer,
// encrypted for your Windows user, and is never shown; Cloudflare only gets its SHA-256.
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const NAME = "smoove-reports";
const smoove = process.argv[2];
const stop = (why) => {
  console.error(`\n${why}`);
  process.exit(1);
};
if (!smoove || !existsSync(smoove)) stop("Which smoove.exe? node setup.mjs <path of smoove.exe>");

/** `show`: somebody has to see it, or to answer. */
function wrangler(args, { input, show = false, may = false, env = {} } = {}) {
  const r = spawnSync("npx", ["--yes", "wrangler@4", ...args], { cwd: here, shell: true, encoding: "utf8", input, env: { ...process.env, ...env }, stdio: show ? "inherit" : [input === undefined ? "inherit" : "pipe", "pipe", "pipe"] });
  if (r.status !== 0 && !may) stop(`wrangler ${args.join(" ")} did not work:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
  return { ok: r.status === 0, out: r.stdout ?? "" };
}
const json = (s) => JSON.parse(s.slice(s.search(/^[[{]/m)));

console.log("1/5  Who are you?");
if (!wrangler(["whoami", "--json"], { may: true }).ok) wrangler(["login"], { show: true });

console.log("2/5  A place for the words and one for the files");
const db = () => json(wrangler(["d1", "list", "--json"]).out).find((d) => d.name === NAME)?.uuid;
const kv = () => json(wrangler(["kv", "namespace", "list"]).out).find((n) => n.title === NAME)?.id;
if (!db()) wrangler(["d1", "create", NAME]);
if (!kv()) wrangler(["kv", "namespace", "create", NAME]);
const [dbId, kvId] = [db(), kv()];
if (!dbId || !kvId) stop("Cloudflare did not say where they are.");
writeFileSync(join(here, "wrangler.toml"), readFileSync(join(here, "wrangler.example.toml"), "utf8").replace("<database>", dbId).replace("<files>", kvId));
wrangler(["d1", "execute", NAME, "--remote", "--yes", "--file", "schema.sql"]);

console.log("3/5  The service itself");
const dir = mkdtempSync(join(tmpdir(), "smoove-"));
const said = join(dir, "said.json");
wrangler(["deploy"], { show: true, env: { WRANGLER_OUTPUT_FILE_PATH: said } });
const url = existsSync(said) && readFileSync(said, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).flatMap((e) => e.targets ?? []).find((t) => t.startsWith("https://"));
rmSync(dir, { recursive: true, force: true });

console.log("4/5  The key");
const key = spawnSync(smoove, ["--owner-key"], { encoding: "utf8" });
const sum = key.stdout?.trim();
if (key.status !== 0 || !/^[0-9a-f]{64}$/.test(sum ?? "")) stop(`Smoove made no key: ${key.stderr}`);
wrangler(["secret", "put", "OWNER"], { input: sum });
const secrets = json(wrangler(["secret", "list"]).out).map((s) => s.name);
if (!secrets.includes("SALT")) wrangler(["secret", "put", "SALT"], { input: randomBytes(32).toString("hex") });

console.log("5/5  Is it there?");
if (!url) stop("It is set up, but its address was not found. It is in the lines above: https://….workers.dev");
writeFileSync(join(here, "address.txt"), url + "\n");
console.log(`\nDone. Reports go to ${url}`);
