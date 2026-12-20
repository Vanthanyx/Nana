const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const statusEl = $("status");
const needsEl = $("needs");
const bar = $("bar");
const mainBtn = $("main");
const changeBtn = $("change");
const repairBtn = $("repair");
const versionEl = $("version");
const folderEl = $("folder");

const appWindow = window.__TAURI__.window.getCurrentWindow();
$("minimize").onclick = () => appWindow.minimize();
$("close").onclick = () => appWindow.close();

let action = null;

const mb = (bytes) => (bytes / 1048576).toFixed(1);

function setStatus(text) {
  statusEl.textContent = text;
}

function setBusy(busy) {
  mainBtn.disabled = busy;
  changeBtn.disabled = busy;
  repairBtn.disabled = busy;
  bar.hidden = !busy;
  if (busy) {
    bar.removeAttribute("value");
    mainBtn.textContent = "Checking…";
  }
}

function setButton(label, fn) {
  mainBtn.textContent = label;
  action = fn;
}

const stages = {
  checking: "Checking",
  downloading: "Downloading",
  removing: "Removing",
  server: "Checking the multiplayer server list…",
  saving: "Saving modpack details…",
};

listen("progress", ({ payload: p }) => {
  const name = p.file?.split("/").pop();
  const action = stages[p.stage];
  setStatus(name ? `${action} ${name}` : action);
  if (p.total > 0) {
    mainBtn.textContent = `${mb(p.done)} / ${mb(p.total)} MB`;
    bar.max = p.total;
    bar.value = p.done;
  } else {
    mainBtn.textContent = name ? `${action}…` : "Finishing…";
    bar.removeAttribute("value");
  }
});

async function refresh() {
  setBusy(true);
  setStatus("Checking for modpack updates…");
  let s = {};
  try {
    s = await invoke("status");
  } catch (e) {
    setStatus(String(e));
  }
  const { folder, installed, latest, minecraft, fabric } = s;

  versionEl.textContent = installed ? `Modpack v${installed}` : "";
  folderEl.textContent = folder || "";
  folderEl.title = folder || "";
  needsEl.hidden = !minecraft;
  needsEl.textContent = minecraft ? `Needs Minecraft ${minecraft} with Fabric ${fabric}` : "";
  changeBtn.hidden = !folder;
  repairBtn.hidden = !installed;

  if (!folder) {
    setStatus("Choose your Minecraft folder to get started.");
    setButton("Choose folder", chooseFolder);
  } else if (!installed && !latest) {
    setStatus("Couldn't reach the update server.");
    setButton("Retry", refresh);
  } else if (!installed) {
    setStatus(`Ready to install modpack v${latest}`);
    setButton("Install", sync);
  } else if (latest && latest !== installed) {
    setStatus(`Update available: v${latest}`);
    setButton("Update", sync);
  } else {
    setStatus(latest ? "Your mods are up to date." : "Offline. Your mods may be out of date.");
    setButton("Check again", refresh);
  }
  setBusy(false);
}

async function chooseFolder() {
  setBusy(true);
  mainBtn.textContent = "Waiting…";
  setStatus("Waiting for you to choose a folder…");
  try {
    await invoke("choose_folder");
    await refresh();
  } catch (e) {
    await refresh();
    setStatus(String(e));
  }
}

async function sync() {
  setBusy(true);
  mainBtn.textContent = "Preparing…";
  setStatus("Fetching the modpack file list…");
  try {
    await invoke("sync");
    await refresh();
    setStatus("Done! Start Minecraft and have fun.");
  } catch (e) {
    await refresh();
    setStatus(String(e));
  }
}

mainBtn.addEventListener("click", () => action && action());
changeBtn.addEventListener("click", chooseFolder);
repairBtn.addEventListener("click", sync);

window.addEventListener("keydown", async (event) => {
  if (!event.ctrlKey || event.altKey || event.shiftKey || event.metaKey || event.key !== "0") return;
  event.preventDefault();
  if (event.repeat || mainBtn.disabled) return;
  setBusy(true);
  mainBtn.textContent = "Resetting…";
  setStatus("Clearing Nana’s saved data and cache…");
  try {
    await invoke("reset_data");
    location.reload();
  } catch (e) {
    await refresh();
    setStatus(String(e));
  }
});

async function start() {
  setBusy(true);
  setStatus("Checking for launcher updates…");
  await invoke("self_update").catch(() => {});
  await refresh();
}

start();
