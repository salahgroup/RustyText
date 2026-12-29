// Opens the web build in a headless Chrome, types, saves, and keeps screenshots and the saved file.
// Usage: node packaging/web-test.mjs <chrome> [web folder] [output folder]   (Node 22 or later, no package)
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";

const [chrome, site = "target/web", out = "target/web-test"] = process.argv.slice(2);
if (!chrome) throw new Error("usage: node packaging/web-test.mjs <chrome> [web folder] [output folder]");
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".css": "text/css",
  ".svg": "image/svg+xml", ".png": "image/png", ".webmanifest": "application/manifest+json" };
const downloads = resolve(out, "downloads");
await rm(downloads, { recursive: true, force: true });
await mkdir(downloads, { recursive: true });

const server = createServer(async (request, response) => {
  const name = new URL(request.url, "http://localhost").pathname.slice(1) || "index.html";
  try {
    if (name.includes("..")) throw new Error("outside the folder");
    const body = await readFile(join(site, name));
    response.writeHead(200, { "Content-Type": TYPES[extname(name)] ?? "application/octet-stream" }).end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));

const profile = await mkdtemp(join(tmpdir(), "rt-chrome-"));
const browser = spawn(chrome, ["--headless", "--no-sandbox", "--remote-debugging-port=0", `--user-data-dir=${profile}`,
  "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--window-size=1280,800", "about:blank"]);
const endpoint = await new Promise((found, failed) => {
  setTimeout(() => failed(new Error("Chrome did not start")), 60_000).unref();
  let log = "";
  browser.stderr.on("data", (chunk) => {
    log += chunk;
    const match = log.match(/ws:\/\/127\.0\.0\.1:(\d+)\//);
    if (match) found(match[1]);
  });
});
const targets = await (await fetch(`http://127.0.0.1:${endpoint}/json/list`)).json();
const socket = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
await new Promise((done) => socket.addEventListener("open", done, { once: true }));

let next = 0;
const waiting = new Map();
const errors = [];
socket.addEventListener("message", ({ data }) => {
  const message = JSON.parse(data);
  if (message.id) waiting.get(message.id)?.(message);
  if (message.method === "Runtime.exceptionThrown") errors.push(message.params.exceptionDetails.exception?.description);
  if (message.method === "Runtime.consoleAPICalled" && message.params.type === "error")
    errors.push(message.params.args.map((a) => a.value ?? a.description).join(" "));
});
function send(method, params = {}) {
  const id = ++next;
  socket.send(JSON.stringify({ id, method, params }));
  return new Promise((done, failed) => {
    const timer = setTimeout(() => failed(new Error(`${method} timed out`)), 120_000);
    waiting.set(id, ({ result, error }) => {
      clearTimeout(timer);
      if (error) failed(new Error(`${method}: ${error.message}`));
      else done(result);
    });
  });
}
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const evaluate = async (expression) => (await send("Runtime.evaluate", { expression, returnByValue: true })).result.value;
async function until(what, expression) {
  for (let i = 0; i < 600; i++) {
    if (await evaluate(expression)) return;
    await pause(200);
  }
  throw new Error(`never happened: ${what}\n${errors.join("\n")}`);
}
async function shot(name) {
  await pause(1500);
  const { data } = await send("Page.captureScreenshot");
  await writeFile(join(out, `${name}.png`), Buffer.from(data, "base64"));
}
async function click(x, y) {
  for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
    await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    await pause(100);
  }
}
async function key(name, code, virtual, modifiers = 0, text = "") {
  const event = { key: name, code, windowsVirtualKeyCode: virtual, modifiers };
  await send("Input.dispatchKeyEvent", { type: "keyDown", ...event, text });
  await send("Input.dispatchKeyEvent", { type: "keyUp", ...event });
}
async function type(sentence) {
  for (const c of sentence) {
    const upper = c.toUpperCase();
    await key(c, c === " " ? "Space" : `Key${upper}`, upper.charCodeAt(0), 0, c);
  }
}

let failed = false;
try {
  await send("Runtime.enable");
  await send("Page.enable");
  await send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: downloads });
  const started = Date.now();
  await send("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/` });
  await until("the application starts", "location.protocol === 'http:' && !document.getElementById('loading')");
  console.log(`started in ${Date.now() - started} ms`);
  await shot("01-open");
  await key("Escape", "Escape", 27);
  await click(500, 400);
  await type("Bonjour depuis le navigateur");
  await shot("02-typed");
  await key("s", "KeyS", 83, 2);
  await shot("03-save");
  // Saving on the web shows a link to the file, in HTML over the canvas.
  await until("the download link", "!!document.getElementById('rfd-output')");
  await evaluate("document.getElementById('rfd-output').click()");
  await pause(2000);
  await shot("04-download");
  await evaluate("document.querySelector('.rfd-button')?.click()");
  await pause(2000);
  await shot("05-saved");
  const saved = await readdir(downloads);
  if (!saved.length) throw new Error("nothing was downloaded");
  console.log("downloaded:", saved.join(", "));
} catch (error) {
  failed = true;
  console.error(error.message);
  await shot("failure").catch(() => {});
} finally {
  if (errors.length) console.error("page errors:\n" + errors.join("\n"));
  socket.close();
  browser.kill();
  server.close();
  await new Promise((done) => browser.once("exit", done));
  await rm(profile, { recursive: true, force: true });
}
process.exit(failed || errors.length ? 1 : 0);
