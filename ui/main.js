const { invoke, convertFileSrc } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const TAPES = ["maroon", "black", "green", "mustard", "white"];
let settings;

const el = (tag, props = {}, ...kids) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
};

for (const t of TAPES) {
  const input = el("input", { type: "radio", name: "tape", value: t });
  const label = el("label", { title: t[0].toUpperCase() + t.slice(1) }, input);
  input.setAttribute("aria-label", label.title);
  $("tapes").append(label);
}
/* Each swatch shows its own colour, whatever tape is chosen. */
{
  const vars = ["--tape", "--tape-hi", "--tape-lo"];
  const root = document.documentElement;
  for (const label of $("tapes").children) {
    root.dataset.tape = label.firstChild.value;
    const s = getComputedStyle(root);
    for (const v of vars) label.style.setProperty(v, s.getPropertyValue(v));
  }
}

let toastTimer;
function toast(message) {
  $("toast").textContent = String(message);
  $("toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("toast").hidden = true), 4000);
}

function when(ms) {
  const d = new Date(ms), today = new Date();
  const time = d.toLocaleTimeString("en", { hour: "numeric", minute: "2-digit" });
  return d.toDateString() === today.toDateString() ? time : d.toLocaleDateString("en", { month: "short", day: "numeric" }) + ", " + time;
}

function row(shot) {
  const picture = shot.exists
    ? el("img", { loading: "lazy", decoding: "async", alt: "", src: convertFileSrc(shot.path) })
    : el("div", { className: "lost" });
  const detail = !shot.exists ? "Moved or deleted" : shot.named ? `Was ${shot.original}` : "Kept its own name";
  const text = el("div", {}, el("b", { textContent: shot.name, dir: "auto", title: shot.current }), el("small", { textContent: detail }));
  const acts = el("div", { className: "acts" });
  if (shot.exists) {
    const run = (command, args) => () => invoke(command, { id: shot.id, ...args }).catch(toast);
    if (shot.named) acts.append(el("button", { textContent: "Undo", onclick: run("undo") }));
    else if (shot.other) acts.append(el("button", { textContent: "Name it", onclick: run("rename", { name: shot.other }) }));
    acts.append(el("button", { textContent: "Show", title: "Show in folder", onclick: run("reveal") }));
  }
  const end = el("div", { className: "end" }, el("time", { textContent: when(shot.at) }), acts);
  return el("li", {}, picture, text, end);
}

const lastPart = (p) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

async function refresh() {
  const o = await invoke("overview");
  settings = o.settings;
  document.documentElement.dataset.tape = settings.tape;
  $("enabled").checked = settings.enabled;
  $("addDate").checked = settings.addDate;
  $("autostart").checked = o.startWithWindows;
  $("seconds").value = settings.seconds;
  document.querySelector(`[name=tape][value=${settings.tape}]`).checked = true;
  document.querySelector(`[name=corner][value=${settings.corner}]`).checked = true;

  const folders = [];
  if (o.screenshotsFolder) folders.push(el("li", { title: o.screenshotsFolder }, el("span", { textContent: lastPart(o.screenshotsFolder) })));
  for (const f of settings.folders) {
    const remove = el("button", { type: "button", textContent: "×", title: "Stop watching", onclick: () => save({ folders: settings.folders.filter((x) => x !== f) }) });
    remove.setAttribute("aria-label", `Stop watching ${lastPart(f)}`);
    folders.push(el("li", { title: f }, el("span", { textContent: lastPart(f), dir: "auto" }), remove));
  }
  $("folders").replaceChildren(...folders);

  const top = $("list").scrollTop;
  $("list").replaceChildren(...o.history.map(row));
  $("list").scrollTop = top;
  $("list").hidden = $("clear").hidden = !o.history.length;
  $("empty").hidden = !!o.history.length;
}

const save = (change) => invoke("save_settings", { settings: { ...settings, ...change } }).catch((e) => (toast(e), refresh()));

$("side").addEventListener("submit", (e) => e.preventDefault());
$("side").addEventListener("change", (e) => {
  const t = e.target;
  if (t.id === "enabled" || t.id === "addDate") save({ [t.id]: t.checked });
  else if (t.id === "autostart") invoke("start_with_windows", { on: t.checked }).catch((err) => (toast(err), refresh()));
  else if (t.id === "seconds") save({ seconds: +t.value });
  else if (t.name === "tape" || t.name === "corner") save({ [t.name]: t.value });
});
$("add").onclick = async () => {
  const f = await invoke("pick_folder");
  if (f && !settings.folders.includes(f)) save({ folders: [...settings.folders, f] });
};
$("clear").onclick = () => invoke("clear_history").catch(toast);
document.addEventListener("contextmenu", (e) => e.preventDefault());
listen("changed", refresh);
refresh();
