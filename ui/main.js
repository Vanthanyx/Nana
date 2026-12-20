const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const statusEl = $("status");
const bar = $("bar");
const mainBtn = $("main");
const repairBtn = $("repair");
const versionEl = $("version");

let action = null;

const mb = (bytes) => (bytes / 1048576).toFixed(1);

function setStatus(text) {
  statusEl.textContent = text;
}

function setBusy(busy) {
  mainBtn.disabled = busy;
  repairBtn.disabled = busy;
  bar.hidden = !busy;
}

function setButton(label, fn) {
  mainBtn.textContent = label;
  action = fn;
}

listen("progress", ({ payload: p }) => {
  if (p.stage === "checking") {
    setStatus("Checking files…");
    bar.removeAttribute("value");
  } else if (p.total > 0) {
    setStatus(`Downloading ${mb(p.done)} / ${mb(p.total)} MB`);
    bar.max = p.total;
    bar.value = p.done;
  }
});

async function refresh() {
  setBusy(true);
  setStatus("Checking for updates…");
  let installed = null;
  let latest = null;
  try {
    ({ installed, latest } = await invoke("status"));
  } catch (e) {
    setStatus(String(e));
  }

  versionEl.textContent = installed ? `v${installed}` : "";
  repairBtn.hidden = !installed;

  if (!installed && !latest) {
    setStatus("Couldn't reach the update server.");
    setButton("Retry", refresh);
  } else if (!installed) {
    setStatus(`Ready to install v${latest}`);
    setButton("Install", sync);
  } else if (latest && latest !== installed) {
    setStatus(`Update available: v${latest}`);
    setButton("Update", sync);
  } else {
    setStatus(latest ? "Up to date" : "Offline, but you can still play");
    setButton("Play", play);
  }
  setBusy(false);
}

async function sync() {
  setBusy(true);
  setStatus("Checking files…");
  try {
    await invoke("sync");
    await refresh();
  } catch (e) {
    await refresh();
    setStatus(String(e));
  }
}

async function play() {
  try {
    await invoke("play");
    setStatus("Have fun!");
  } catch (e) {
    setStatus(String(e));
  }
}

mainBtn.addEventListener("click", () => action && action());
repairBtn.addEventListener("click", sync);

async function start() {
  setBusy(true);
  setStatus("Checking for launcher updates…");
  await invoke("self_update").catch(() => {});
  await refresh();
}

start();
