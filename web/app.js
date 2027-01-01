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
  "bvh",
];

const editorElement = document.getElementById("scene-editor");
ace.config.set("basePath", "/ace");
const editor = ace.edit(editorElement);
editor.setTheme("ace/theme/tomorrow_night");
editor.session.setMode("ace/mode/yaml");
editor.setOptions({
  enableBasicAutocompletion: true,
  enableLiveAutocompletion: true,
  enableSnippets: false,
  showPrintMargin: false,
  fontSize: "13px",
  tabSize: 2,
  useSoftTabs: true,
});

// ---------------------------------------------------------------------------
// rustyray scene completion
// ---------------------------------------------------------------------------

const OBJECT_TYPES = {
  sphere: ["center", "radius", "material"],
  plane: ["point", "normal", "material"],
  box: ["center", "size", "material"],
  cylinder: ["center", "radius", "height", "axis", "material"],
  cone: ["center", "radius", "height", "axis", "material"],
  disk: ["center", "normal", "radius", "material"],
  instance: ["definition", "transform"],
  transform: ["transform", "object"],
  group: ["objects"],
};

const MATERIAL_FIELDS = [
  "color",
  "specular",
  "shininess",
  "reflectivity",
  "transparency",
  "refractive_index",
  "pattern",
];
const PATTERN_FIELDS = ["type", "color_a", "color_b", "scale"];
const TRANSFORM_FIELDS = ["translate", "rotate", "scale"];
const DEFINITIONS_FIELDS = ["materials", "objects"];
const GENERATOR_FIELDS = [
  "type",
  "region",
  "count",
  "radius",
  "seed",
  "materials",
  "max_attempts",
];
const REGION_FIELDS = {
  box: ["center", "size"],
  disk: ["center", "normal", "radius", "inner_radius", "thickness"],
};
const LIGHT_FIELDS = ["position", "color", "intensity", "radius"];
const CAMERA_FIELDS = [
  "position",
  "look_at",
  "up",
  "fov_degrees",
  "aperture",
  "focus_distance",
];
const IMAGE_FIELDS = ["width", "height"];
const TOP_LEVEL_FIELDS = [
  "camera",
  "image",
  "background",
  "definitions",
  "objects",
  "generators",
  "lights",
];
const COLOR_NAMES = [
  "black",
  "white",
  "red",
  "green",
  "blue",
  "yellow",
  "cyan",
  "magenta",
  "gray",
  "grey",
  "orange",
];

function keyItems(names, meta = "key") {
  return names.map((name) => ({ caption: name, value: name, meta }));
}

function objectTypeSnippets() {
  return Object.keys(OBJECT_TYPES).map((type) => ({
    caption: `type: ${type}`,
    value: `type: ${type}`,
    meta: "object",
  }));
}

function objectListSnippets() {
  return Object.keys(OBJECT_TYPES).map((type) => ({
    caption: `- type: ${type}`,
    value: `- type: ${type}`,
    meta: "object",
  }));
}

function lightListSnippets() {
  return LIGHT_FIELDS.map((name) => ({
    caption: `- ${name}`,
    value: `- ${name}`,
    meta: "light",
  }));
}

function materialListSnippets() {
  return MATERIAL_FIELDS.map((name) => ({
    caption: `- ${name}`,
    value: `- ${name}`,
    meta: "material",
  }));
}

// Build a stack of YAML frames from the lines above `row`.
function parseStack(session, row) {
  const stack = [];
  const lines = row > 0 ? session.getLines(0, row - 1) : [];
  for (const raw of lines) {
    const line = raw.replace(/\t/g, "  ");
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const indent = line.length - line.trimStart().length;
    while (stack.length && stack[stack.length - 1].indent >= indent) {
      stack.pop();
    }
    let content = trimmed;
    let isListItem = false;
    if (content.startsWith("- ")) {
      isListItem = true;
      content = content.slice(2).trim();
    } else if (content === "-") {
      isListItem = true;
      content = "";
    }
    const colon = content.indexOf(":");
    let key = null;
    let value = null;
    if (colon >= 0) {
      key = content.slice(0, colon).trim();
      value = content.slice(colon + 1).trim();
    } else if (content) {
      key = content;
    }
    const frame = { indent, key, value, isListItem, type: null };
    if (key === "type" && value) {
      frame.type = value;
    }
    stack.push(frame);
  }
  return stack;
}

// Resolve the nearest meaningful rustyray context from a frame stack.
function resolveContext(stack) {
  for (let i = stack.length - 1; i >= 0; i -= 1) {
    const frame = stack[i];
    const parent = i > 0 ? stack[i - 1] : null;
    if (frame.isListItem) {
      if (frame.type && OBJECT_TYPES[frame.type]) {
        return `object:${frame.type}`;
      }
      if (frame.type === "sphere_scatter" && parent && parent.key === "generators") {
        return "generator";
      }
      if (parent && parent.key === "lights") return "light";
      if (parent && parent.key === "materials") return "material-item";
      if (parent && parent.key === "objects") return "object-list-item";
      if (parent && parent.key === "generators") return "generator-list-item";
    } else {
      if (frame.key === "camera") return "camera";
      if (frame.key === "image") return "image";
      if (frame.key === "definitions") return "definitions";
      if (frame.key === "objects") {
        if (parent && parent.key === "definitions") return "definitions-objects";
        return "objects";
      }
      if (frame.key === "generators") return "generators";
      if (frame.key === "lights") return "lights";
      if (frame.key === "material") return "material";
      if (frame.key === "pattern") return "pattern";
      if (frame.key === "region") return "region";
      if (frame.key === "materials") {
        if (parent && parent.key === "definitions") return "definitions-materials";
        return "materials";
      }
      if (frame.key === "transform") return "transform";
      if (frame.key === "object") return "object-list-item";
      if (parent && parent.key === "type" && OBJECT_TYPES[parent.value]) {
        return `object:${parent.value}`;
      }
      if (
        parent &&
        parent.key === "materials" &&
        i >= 2 &&
        stack[i - 2].key === "definitions"
      ) {
        return "material";
      }
      if (
        parent &&
        parent.key === "objects" &&
        i >= 2 &&
        stack[i - 2].key === "definitions"
      ) {
        return "object-list-item";
      }
      if (frame.key === "type" && parent && parent.key === "region") {
        if (frame.value === "box") return "region:box";
        if (frame.value === "disk") return "region:disk";
      }
      if (
        frame.key === "type" &&
        parent &&
        parent.key === "pattern" &&
        frame.value === "checker"
      ) {
        return "pattern";
      }
    }
  }
  return "top";
}

function typeValuesFor(context) {
  if (context === "objects" || context === "object-list-item") {
    return Object.keys(OBJECT_TYPES);
  }
  if (context === "pattern") return ["checker"];
  if (context === "generators" || context === "generator-list-item") {
    return ["sphere_scatter"];
  }
  if (context === "region") return ["box", "disk"];
  return [];
}

function keyItemsFor(context, isListItem) {
  if (context === "top") return keyItems(TOP_LEVEL_FIELDS);
  if (context === "definitions") return keyItems(DEFINITIONS_FIELDS);
  if (context === "definitions-objects" || context === "definitions-materials") return [];
  if (context === "transform") return keyItems(TRANSFORM_FIELDS);
  if (context === "camera") return keyItems(CAMERA_FIELDS);
  if (context === "image") return keyItems(IMAGE_FIELDS);
  if (context === "objects") {
    return isListItem ? objectTypeSnippets() : objectListSnippets();
  }
  if (context === "object-list-item") return objectTypeSnippets();
  if (context.startsWith("object:")) {
    const type = context.slice("object:".length);
    return keyItems(OBJECT_TYPES[type] || []);
  }
  if (context === "material") return keyItems(MATERIAL_FIELDS);
  if (context === "pattern") return keyItems(PATTERN_FIELDS);
  if (context === "generators") {
    return isListItem
      ? [{ caption: "type: sphere_scatter", value: "type: sphere_scatter", meta: "generator" }]
      : [
          {
            caption: "- type: sphere_scatter",
            value: "- type: sphere_scatter",
            meta: "generator",
          },
        ];
  }
  if (context === "generator-list-item") {
    return [
      { caption: "type: sphere_scatter", value: "type: sphere_scatter", meta: "generator" },
    ];
  }
  if (context === "generator") return keyItems(GENERATOR_FIELDS);
  if (context === "region") {
    return [
      { caption: "type: box", value: "type: box", meta: "region" },
      { caption: "type: disk", value: "type: disk", meta: "region" },
      ...keyItems(["center", "size", "normal", "radius", "inner_radius", "thickness"]),
    ];
  }
  if (context === "region:box") return keyItems(REGION_FIELDS.box);
  if (context === "region:disk") return keyItems(REGION_FIELDS.disk);
  if (context === "lights") {
    return isListItem ? keyItems(LIGHT_FIELDS) : lightListSnippets();
  }
  if (context === "light") return keyItems(LIGHT_FIELDS);
  if (context === "materials") {
    return isListItem ? keyItems(MATERIAL_FIELDS) : materialListSnippets();
  }
  if (context === "material-item") return keyItems(MATERIAL_FIELDS);
  return [];
}

function installRustyrayCompletions() {
  const langTools = ace.require("ace/ext/language_tools");
  // Replace Ace's default word/snippet completers so only rustyray-aware
  // suggestions are shown.
  langTools.setCompleters([
    {
      getCompletions(editor, session, pos, prefix, callback) {
        const line = session.getLine(pos.row);
        const before = line.slice(0, pos.column);
        const trimmedBefore = before.trimStart();
        const indent = before.length - trimmedBefore.length;
        const stack = parseStack(session, pos.row);
        while (stack.length && stack[stack.length - 1].indent >= indent) {
          stack.pop();
        }
        const context = resolveContext(stack);

        let content = trimmedBefore;
        let isListItem = false;
        if (content.startsWith("- ")) {
          isListItem = true;
          content = content.slice(2).trimStart();
        } else if (content === "-") {
          isListItem = true;
          content = "";
        }

        const typeMatch = content.match(/^type:\s*(.*)$/);
        if (typeMatch) {
          const values = typeValuesFor(context);
          callback(
            null,
            values.map((value) => ({ caption: value, value, meta: "type" })),
          );
          return;
        }

        const colorMatch = content.match(
          /^(color|color_a|color_b|specular|background):\s*(.*)$/,
        );
        if (colorMatch) {
          const items = COLOR_NAMES.map((name) => ({
            caption: name,
            value: name,
            meta: "color",
          }));
          items.push({
            caption: "[r, g, b]",
            value: "[0.0, 0.0, 0.0]",
            meta: "color",
          });
          callback(null, items);
          return;
        }

        if (isListItem && content === "") {
          if (context === "objects" || context === "object-list-item") {
            callback(null, objectTypeSnippets());
            return;
          }
          if (context === "generators" || context === "generator-list-item") {
            callback(null, [
              {
                caption: "type: sphere_scatter",
                value: "type: sphere_scatter",
                meta: "generator",
              },
            ]);
            return;
          }
          if (context === "lights" || context === "light") {
            callback(null, keyItems(LIGHT_FIELDS));
            return;
          }
          if (context === "materials" || context === "material-item") {
            callback(null, keyItems(MATERIAL_FIELDS));
            return;
          }
        }

        callback(null, keyItemsFor(context, isListItem));
      },
    },
  ]);
}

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
      body: JSON.stringify({ scene: editor.getValue(), options: collectOptions() }),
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
    editor.setValue(await response.text(), -1);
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
      body: editor.getValue(),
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
    editor.setValue(await response.text(), -1);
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

editor.commands.addCommand({
  name: "renderScene",
  bindKey: { win: "Ctrl-Enter", mac: "Command-Enter" },
  exec: () => {
    renderScene();
  },
});

installRustyrayCompletions();
syncAntiAliasingFromSamples();
syncMaxDepth();
loadInitialScene();
