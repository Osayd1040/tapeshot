const { invoke, convertFileSrc, Channel } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const card = $("card"), pic = $("pic"), label = $("label"), nameEl = $("name"), note = $("note");
const calm = matchMedia("(prefers-reduced-motion: reduce)");

let shot = null, settings = { seconds: 7, tape: "maroon" };
let hideTimer, printTimer, over = false, typing = false, dragging = false;

async function loadSettings() {
  settings = (await invoke("overview")).settings;
  document.documentElement.dataset.tape = settings.tape;
}

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

function countDown() {
  clearTimeout(hideTimer);
  if (shot && !over && !typing && !dragging) hideTimer = setTimeout(leave, settings.seconds * 1000);
}

async function leave() {
  clearTimeout(hideTimer);
  const leaving = shot;
  card.className = "out";
  await wait(200);
  if (shot !== leaving) return; // a new screenshot arrived meanwhile
  shot = null;
  pic.removeAttribute("src");
  invoke("card_hide");
}

const fit = () => invoke("card_ready", { height: Math.ceil(card.offsetHeight + 50) });

/* The label comes out one letter at a time. Hidden letters already take up their space,
   so the card keeps its size while printing. */
function print(text) {
  clearInterval(printTimer);
  const letters = Array.from(text);
  if (calm.matches) return void (nameEl.textContent = text);
  const step = Math.max(1, Math.ceil(letters.length / 34));
  let n = 0;
  const draw = () => {
    n = Math.min(letters.length, n + step);
    nameEl.textContent = letters.slice(0, n).join("");
    if (n === letters.length) clearInterval(printTimer);
  };
  draw();
  printTimer = setInterval(draw, 17);
}

function draw(next, { animate = true } = {}) {
  clearInterval(printTimer);
  shot = next;
  label.classList.remove("peel");
  label.hidden = !shot.named;
  note.hidden = shot.named;
  note.textContent = shot.named ? "" : shot.current;
  nameEl.textContent = shot.name;
  $("undo").hidden = !shot.named;
  $("other").hidden = !shot.other && !(shot.named && shot.unread);
  $("other").lastElementChild.textContent = shot.named ? "Other name" : "Name it again";
  label.style.minHeight = "";
  if (shot.named) label.style.minHeight = label.offsetHeight + "px";
  if (shot.named && animate) print(shot.name);
}

async function arrive(next) {
  await loadSettings();
  endTyping();
  card.className = "";
  await new Promise((done) => {
    pic.onload = pic.onerror = done;
    pic.crossOrigin = "anonymous";
    pic.src = convertFileSrc(next.path);
    setTimeout(done, 1500);
  });
  // Screens fill the print; small or tall cut-outs are shown whole.
  const shape = pic.naturalWidth / (pic.naturalHeight || 1);
  pic.className = shape > 1.2 && shape < 3 && pic.naturalWidth > 300 ? "fill" : "";
  draw(next, { animate: false });
  await fit();
  void card.offsetWidth;
  card.className = "in";
  if (next.named) {
    nameEl.textContent = "";
    label.style.visibility = "hidden";
    await wait(calm.matches ? 0 : 230);
    label.style.visibility = "";
    if (shot === next) print(next.name);
  }
  countDown();
}

function fail(message) {
  note.textContent = String(message);
  note.hidden = false;
  fit();
  countDown();
}

async function change(command, args) {
  try {
    draw(await invoke(command, { id: shot.id, ...args }));
    await fit();
  } catch (e) {
    draw(shot, { animate: false });
    fail(e);
  }
  countDown();
}

$("undo").onclick = async () => {
  label.classList.add("peel");
  await wait(calm.matches ? 0 : 280);
  change("undo");
};
$("other").onclick = () => (shot.other ? change("rename", { name: shot.other }) : change("name_from_text"));
$("show").onclick = () => invoke("reveal", { id: shot.id }).catch(fail);
$("close").onclick = leave;

/* Changing the name */
async function startTyping() {
  if (typing || !shot) return;
  typing = true;
  clearTimeout(hideTimer);
  clearInterval(printTimer);
  nameEl.textContent = shot.name;
  card.classList.add("typing");
  nameEl.contentEditable = "plaintext-only";
  await invoke("card_typing", { on: true });
  nameEl.focus();
  getSelection().selectAllChildren(nameEl);
}
function endTyping() {
  if (!typing) return;
  typing = false;
  card.classList.remove("typing");
  nameEl.contentEditable = "false";
  getSelection().removeAllRanges();
  nameEl.blur();
  invoke("card_typing", { on: false });
}
function saveTyping() {
  if (!typing) return;
  const text = nameEl.textContent.trim();
  endTyping();
  if (!text || text === shot.name) draw(shot, { animate: false }), fit(), countDown();
  else change("rename", { name: text });
}
nameEl.addEventListener("click", startTyping);
nameEl.addEventListener("blur", saveTyping);
nameEl.addEventListener("input", () => { label.style.minHeight = ""; fit(); });
nameEl.addEventListener("keydown", (e) => {
  if (!typing) {
    if (e.key === "Enter") e.preventDefault(), startTyping();
    return;
  }
  if (e.key === "Enter") e.preventDefault(), saveTyping();
  if (e.key === "Escape") nameEl.textContent = shot.name, saveTyping();
});

/* Dragging the picture out */
function dragPicture() {
  const c = document.createElement("canvas");
  const k = Math.min(1, 160 / Math.max(pic.naturalWidth, pic.naturalHeight, 1));
  c.width = Math.max(1, pic.naturalWidth * k);
  c.height = Math.max(1, pic.naturalHeight * k);
  try {
    c.getContext("2d").drawImage(pic, 0, 0, c.width, c.height);
    return c.toDataURL("image/png");
  } catch {
    c.width = c.width;
    return c.toDataURL("image/png");
  }
}
pic.addEventListener("dragstart", async (e) => {
  e.preventDefault();
  dragging = true;
  clearTimeout(hideTimer);
  const onEvent = new Channel();
  onEvent.onmessage = () => { dragging = false; over = false; countDown(); };
  try {
    await invoke("plugin:drag|start_drag", { item: [shot.path], image: dragPicture(), onEvent });
  } catch (err) {
    dragging = false;
    fail(err);
  }
});

card.addEventListener("pointerenter", () => { over = true; clearTimeout(hideTimer); });
card.addEventListener("pointerleave", () => { over = false; countDown(); });
document.addEventListener("contextmenu", (e) => e.preventDefault());

listen("shot", (e) => arrive(e.payload));
loadSettings();
