"use strict";

// The server streams rendered pixels as binary frames: a little-endian u32
// pixel count followed by that many records of u32 pixel index + RGB bytes.

const FEATURES = [
  "diffuse",
  "shadows",
  "soft_shadows",
  "reflections",
  "refraction",
  "gamma",
  "anti_aliasing",
  "depth_of_field",
];

const editor = document.getElementById("scene-editor");
const aaSamplesInput = document.getElementById("aa-samples");
const maxDepthInput = document.getElementById("max-depth");
const renderButton = document.getElementById("render");
const stopButton = document.getElementById("stop");
const sceneSelect = document.getElementById("scene-select");
const loadButton = document.getElementById("load-scene");
const saveButton = document.getElementById("save-scene");
const saveAsButton = document.getElementById("save-as-scene");
const statusEl = document.getElementById("status");
const previewCanvas = document.getElementById("preview");
const placeholder = document.getElementById("placeholder");
const downloadLink = document.getElementById("download");

const checkboxes = Object.fromEntries(
  FEATURES.map((key) => [
    key,
    document.getElementById(`feature-${key.replace(/_/g, "-")}`),
  ]),
);

let currentObjectUrl = null;
let currentFileName = "scene.yaml";
let rendering = false;
// The active render's fetch controller and server-side render id, used to
// stop it from the Stop button.
let currentAbortController = null;
let currentRenderId = null;

function setStatus(message, kind = "") {
  statusEl.textContent = message;
  statusEl.title = message;
  statusEl.className = kind ? `status ${kind}` : "status";
}

function setBusy(busy) {
  rendering = busy;
  renderButton.disabled = busy;
  renderButton.textContent = busy ? "Rendering…" : "Render";
  stopButton.disabled = !busy;
}

function syncAntiAliasingFromSamples() {
  const samples = Math.max(1, Math.floor(Number(aaSamplesInput.value) || 1));
  aaSamplesInput.value = String(samples);
  checkboxes.anti_aliasing.checked = samples > 1;
}

function syncMaxDepth() {
  const depth = Math.min(32, Math.max(1, Math.floor(Number(maxDepthInput.value) || 1)));
  maxDepthInput.value = String(depth);
}

function collectOptions() {
  const features = {};
  for (const key of FEATURES) {
    features[key] = checkboxes[key].checked;
  }
  return {
    aa_samples: Number(aaSamplesInput.value),
    max_depth: Number(maxDepthInput.value),
    features,
  };
}

// Incremented whenever a render starts or is stopped so stale responses and
// scheduled canvas draws are ignored.
let renderGeneration = 0;

async function renderScene() {
  if (rendering) return;
  const generation = ++renderGeneration;
  const controller = new AbortController();
  currentAbortController = controller;
  currentRenderId = null;
  setBusy(true);
  setStatus("Rendering… 0%");

  const startedAt = performance.now();
  try {
    const response = await fetch("/api/render", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ scene: editor.value, options: collectOptions() }),
      signal: controller.signal,
    });
    if (!response.ok) {
      const message = (await response.text()).trim();
      throw new Error(message || `Render failed (HTTP ${response.status})`);
    }
    if (!response.body) {
      throw new Error("Streaming responses are not supported by this browser");
    }

    currentRenderId = response.headers.get("X-Render-Id");

    const width = Number(response.headers.get("X-Image-Width"));
    const height = Number(response.headers.get("X-Image-Height"));
    if (!width || !height) {
      throw new Error("Server did not report the image size");
    }

    previewCanvas.width = width;
    previewCanvas.height = height;
    const context = previewCanvas.getContext("2d");
    const imageData = context.createImageData(width, height);
    previewCanvas.hidden = false;
    placeholder.hidden = true;
    downloadLink.classList.add("disabled");
    downloadLink.removeAttribute("href");
    downloadLink.setAttribute("aria-disabled", "true");

    const total = width * height;
    let received = 0;
    let lastPercent = -1;
    let pending = new Uint8Array(0);
    let drawScheduled = false;
    let finished = false;

    const draw = () => {
      drawScheduled = false;
      if (finished || generation !== renderGeneration) return;
      context.putImageData(imageData, 0, 0);
      const percent = Math.floor((received / total) * 100);
      if (percent !== lastPercent) {
        lastPercent = percent;
        setStatus(`Rendering… ${percent}%`);
      }
    };

    const scheduleDraw = () => {
      if (finished || drawScheduled) return;
      drawScheduled = true;
      requestAnimationFrame(draw);
    };

    const reader = response.body.getReader();
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (generation !== renderGeneration) {
        await reader.cancel();
        return;
      }

      const merged = new Uint8Array(pending.length + value.length);
      merged.set(pending);
      merged.set(value, pending.length);
      pending = merged;

      // Decode as many complete frames as the buffered bytes contain.
      let offset = 0;
      while (pending.length - offset >= 4) {
        const view = new DataView(pending.buffer, pending.byteOffset + offset, 4);
        const count = view.getUint32(0, true);
        const frameSize = 4 + count * 7;
        if (pending.length - offset < frameSize) break;

        let cursor = offset + 4;
        for (let i = 0; i < count; i += 1) {
          const index =
            (pending[cursor] |
              (pending[cursor + 1] << 8) |
              (pending[cursor + 2] << 16) |
              (pending[cursor + 3] << 24)) >>> 0;
          const target = index * 4;
          imageData.data[target] = pending[cursor + 4];
          imageData.data[target + 1] = pending[cursor + 5];
          imageData.data[target + 2] = pending[cursor + 6];
          imageData.data[target + 3] = 255;
          cursor += 7;
        }
        received += count;
        offset += frameSize;
      }

      if (offset > 0) {
        pending = pending.slice(offset);
        scheduleDraw();
      }
    }

    if (generation !== renderGeneration) return;
    finished = true;
    context.putImageData(imageData, 0, 0);
    const elapsed = performance.now() - startedAt;
    setStatus(`Rendered ${width}×${height} in ${elapsed.toFixed(0)} ms`, "success");

    previewCanvas.toBlob((blob) => {
      if (!blob || generation !== renderGeneration) return;
      const url = URL.createObjectURL(blob);
      if (currentObjectUrl) URL.revokeObjectURL(currentObjectUrl);
      currentObjectUrl = url;
      downloadLink.href = url;
      downloadLink.classList.remove("disabled");
      downloadLink.setAttribute("aria-disabled", "false");
    }, "image/png");
  } catch (error) {
    if (generation === renderGeneration) {
      if (error.name === "AbortError") {
        setStatus("Render stopped");
      } else {
        setStatus(error.message, "error");
      }
    }
  } finally {
    if (generation === renderGeneration) {
      currentAbortController = null;
      currentRenderId = null;
      setBusy(false);
    }
  }
}

// Ask the server to cancel the active render, abort the streaming fetch, and
// reset the UI immediately.
function stopRender() {
  if (!rendering) return;
  renderGeneration += 1;
  const renderId = currentRenderId;
  currentRenderId = null;
  if (renderId) {
    fetch("/api/cancel", {
      method: "POST",
      headers: { "Content-Type": "text/plain" },
      body: renderId,
    }).catch(() => {});
  }
  if (currentAbortController) {
    currentAbortController.abort();
    currentAbortController = null;
  }
  setBusy(false);
  setStatus("Render stopped");
}

async function refreshSceneList(selectedName) {
  try {
    const response = await fetch("/api/scenes");
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const text = await response.text();
    const names = text
      .split("\n")
      .map((name) => name.trim())
      .filter(Boolean);
    if (selectedName && !names.includes(selectedName)) {
      names.unshift(selectedName);
    }
    sceneSelect.replaceChildren(
      ...names.map((name) => {
        const option = document.createElement("option");
        option.value = name;
        option.textContent = name;
        return option;
      }),
    );
    if (selectedName && names.includes(selectedName)) {
      sceneSelect.value = selectedName;
    } else if (names.length > 0) {
      sceneSelect.value = names[0];
    }
  } catch (error) {
    setStatus(`Could not list scenes: ${error.message}`, "error");
  }
}

async function loadScene(name) {
  try {
    const response = await fetch(`/api/scenes/${encodeURIComponent(name)}`);
    if (!response.ok) {
      const message = (await response.text()).trim();
      throw new Error(message || `HTTP ${response.status}`);
    }
    editor.value = await response.text();
    currentFileName = name;
    sceneSelect.value = name;
    setStatus(`Loaded ${name}`, "success");
  } catch (error) {
    setStatus(`Could not load ${name}: ${error.message}`, "error");
  }
}

async function saveScene(name) {
  try {
    const response = await fetch(`/api/scenes/${encodeURIComponent(name)}`, {
      method: "POST",
      headers: { "Content-Type": "text/yaml" },
      body: editor.value,
    });
    if (!response.ok) {
      const message = (await response.text()).trim();
      throw new Error(message || `HTTP ${response.status}`);
    }
    currentFileName = name;
    await refreshSceneList(name);
    setStatus(`Saved ${name}`, "success");
  } catch (error) {
    setStatus(`Could not save ${name}: ${error.message}`, "error");
  }
}

async function loadInitialScene() {
  try {
    const response = await fetch("/api/scene");
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    editor.value = await response.text();
    currentFileName = response.headers.get("X-Scene-Name") || "scene.yaml";
    await refreshSceneList(currentFileName);
  } catch (error) {
    setStatus(`Could not load the initial scene: ${error.message}`, "error");
  }
}

for (const key of FEATURES) {
  checkboxes[key].addEventListener("change", () => {
    if (key === "anti_aliasing") {
      if (checkboxes.anti_aliasing.checked) {
        if (Number(aaSamplesInput.value) < 2) aaSamplesInput.value = "2";
      } else {
        aaSamplesInput.value = "1";
      }
    }
  });
}

aaSamplesInput.addEventListener("change", () => {
  syncAntiAliasingFromSamples();
});

maxDepthInput.addEventListener("change", () => {
  syncMaxDepth();
});

renderButton.addEventListener("click", renderScene);
stopButton.addEventListener("click", stopRender);

loadButton.addEventListener("click", () => {
  const name = sceneSelect.value;
  if (name) loadScene(name);
});

saveButton.addEventListener("click", () => {
  const name = currentFileName || sceneSelect.value;
  if (name) saveScene(name);
});

saveAsButton.addEventListener("click", () => {
  const suggested = currentFileName || "scene.yaml";
  const input = window.prompt("Save scene as", suggested);
  if (!input) return;
  const trimmed = input.trim();
  if (!trimmed) return;
  const name = /\.(yaml|yml)$/i.test(trimmed) ? trimmed : `${trimmed}.yaml`;
  saveScene(name);
});

editor.addEventListener("keydown", (event) => {
  if (event.key === "Tab") {
    event.preventDefault();
    const start = editor.selectionStart;
    const end = editor.selectionEnd;
    editor.setRangeText("  ", start, end, "end");
  } else if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    renderScene();
  }
});

syncAntiAliasingFromSamples();
syncMaxDepth();
loadInitialScene();
