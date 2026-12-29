// Optional check of the web build in a headless Chromium (npm install playwright; npx playwright install chromium-headless-shell).
// Usage: node web-check.mjs <web build folder> <folder for pictures>
import { chromium } from "playwright";
import http from "node:http";
import { readFile } from "node:fs/promises";
import path from "node:path";

const [root, out] = process.argv.slice(2);
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
const server = http.createServer(async (request, response) => {
  const name = path.basename(new URL(request.url, "http://x").pathname) || "index.html";
  try {
    const body = await readFile(path.join(root, name));
    response.writeHead(200, { "content-type": types[path.extname(name)] ?? "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(404);
    response.end();
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const url = `http://127.0.0.1:${server.address().port}/`;

const browser = await chromium.launch({ args: ["--use-gl=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
const errors = [];
page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
page.on("pageerror", (e) => errors.push(e.message));
await page.goto(url);
await page.waitForTimeout(8000);
await page.screenshot({ path: `${out}/web-01-welcome.png` });
await page.keyboard.press("Escape");
await page.waitForTimeout(1000);
await page.mouse.click(500, 300);
await page.keyboard.type("Bonjour depuis le navigateur, été comme hiver.", { delay: 30 });
await page.waitForTimeout(14000);
await page.screenshot({ path: `${out}/web-02-typed.png` });
console.log("unsaved mark:", await page.evaluate(() => document.documentElement.dataset.unsaved));
page.on("dialog", (d) => d.accept());
await page.reload();
await page.waitForTimeout(8000);
await page.screenshot({ path: `${out}/web-03-after-reload.png` });
console.log("errors:", errors.length ? errors.slice(0, 5) : "none");
await browser.close();
server.close();
