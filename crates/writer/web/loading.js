// Downloads the program with a progress bar, then starts it.
import init from "./rustytext.js";

const loading = document.getElementById("loading");
const progress = document.getElementById("progress");
const status = document.getElementById("status");
// Written by packaging/web.sh: Content-Length is that of the compressed transfer, not of what is read.
const size = Number(loading.dataset.size) || 0;

async function download() {
  const response = await fetch("rustytext_bg.wasm");
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  let received = 0;
  const counter = new TransformStream({
    transform(chunk, controller) {
      received += chunk.byteLength;
      if (size) {
        progress.value = Math.min(received / size, 1);
        status.textContent = `Chargement… ${Math.round(progress.value * 100)} %`;
      }
      controller.enqueue(chunk);
    },
    flush() {
      status.textContent = "Démarrage…";
    },
  });
  return new Response(response.body.pipeThrough(counter), { headers: { "Content-Type": "application/wasm" } });
}

try {
  await init({ module_or_path: download() });
  loading.remove();
} catch (error) {
  loading.classList.add("failed");
  status.textContent = `RustyText n’a pas pu démarrer : ${error}`;
}

// The application marks the page while work is unsaved.
window.addEventListener("beforeunload", (event) => {
  if (document.documentElement.dataset.unsaved === "yes") {
    event.preventDefault();
    event.returnValue = "";
  }
});
