const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const ONLINE_TIMEOUT_MS = 10000;

const translations = {
  en: {
    title: "Clicker Scheduler",
    tabMain: "Main",
    tabSettings: "Settings",
    devices: "Devices",
    preferences: "Preferences",
    language: "Language",
    theme: "Theme",
    themeSystem: "System",
    themeLight: "Light",
    themeDark: "Dark",
    settingsHint:
      "Tick the devices this app controls. Only ticked devices connect to this app — so if several apps run on one network, give each a non-overlapping set.",
    noSelectedDevices: "No devices selected — enable them on the Settings page.",
    colUse: "Use",
    colName: "Name",
    colId: "ID",
    colMac: "MAC",
    colWifi: "Wi-Fi",
    colStatus: "Status",
    device: "Device",
    wifiTitle: "Device Wi-Fi",
    wifiHint:
      'Every device also knows the built-in fallback network "Clicker" (password cl11223344). The network set here is stored in the device\'s flash and tried first; if it is unreachable, the device falls back to "Clicker". Leave the SSID empty to clear it.',
    wifiSsidLabel: "Network name (SSID)",
    wifiPassLabel: "Password",
    wifiSend: "Send to device",
    online: "online",
    offline: "offline",
    timeLabel: "Time (HH:MM:SS.mmm)",
    alarmEnabled: "Enabled",
    clickCountLabel: "Clicks",
    clickDelayLabel: "Delay (ms)",
    useEnterLabel: "Press Enter instead of clicking",
    syncTime: "Sync time",
    unsavedChanges: "Saving…",
    invalidTime: "Invalid time — HH:MM:SS.mmm",
    notSynced: "not delivered",
    eventLog: "Event Log",
    unnamed: "(unnamed)",
    logAppStarted: "App started, MQTT broker running on port 1883.",
    logSaved: (id, n, d, enter) =>
      `Saved ${id}: ${n} ${enter ? "Enter press(es)" : "click(s)"}, ${d}ms apart.`,
    logSaveFailed: (e) => `Save failed: ${e}`,
    logBadTime: (v) => `Invalid time "${v}" — expected HH:MM:SS.mmm (e.g. 09:30:00.500).`,
    logSyncSent: (id) => `Sent this PC's time to ${id}.`,
    logSyncFailed: (e) => `Sync failed: ${e}`,
    logWifiSent: (id, ssid) =>
      ssid ? `Wi-Fi network "${ssid}" sent to ${id}.` : `Priority Wi-Fi network cleared for ${id}.`,
    logWifiFailed: (e) => `Wi-Fi update failed: ${e}`,
    logAlarmFired: (dev, at, n) => `[${dev}] Alarm fired at ${at} — ${n} click(s) sent`,
    serverTime: "Reference time (NTP)",
    computerTime: "Time on this computer",
    timeDiff: "Difference",
    secUnit: "sec",
    timeRefresh: "Refresh",
    syncAll: "Sync all devices",
    timeUnavailable: "NTP unavailable — using this PC's clock",
    logSyncAll: (n) => `Synced ${n} online device(s) to reference time.`,
    logSyncAllNone: "No online devices to sync.",
  },
  ru: {
    title: "Планировщик кликера",
    tabMain: "Главная",
    tabSettings: "Настройки",
    devices: "Устройства",
    preferences: "Предпочтения",
    language: "Язык",
    theme: "Тема",
    themeSystem: "Как в системе",
    themeLight: "Светлая",
    themeDark: "Тёмная",
    settingsHint:
      "Отметьте устройства, которыми управляет это приложение. Только отмеченные устройства подключаются к нему — если в сети несколько приложений, задайте каждому непересекающийся набор.",
    noSelectedDevices: "Устройства не выбраны — включите их на странице настроек.",
    colUse: "Вкл.",
    colName: "Имя",
    colId: "ID",
    colMac: "MAC",
    colWifi: "Wi-Fi",
    colStatus: "Статус",
    device: "Устройство",
    wifiTitle: "Wi-Fi устройства",
    wifiHint:
      "Каждое устройство также знает встроенную резервную сеть \"Clicker\" (пароль cl11223344). Сеть, заданная здесь, сохраняется во флеш-памяти устройства и пробуется первой; если она недоступна, устройство возвращается к \"Clicker\". Оставьте SSID пустым, чтобы очистить.",
    wifiSsidLabel: "Имя сети (SSID)",
    wifiPassLabel: "Пароль",
    wifiSend: "Отправить на устройство",
    online: "в сети",
    offline: "не в сети",
    timeLabel: "Время (ЧЧ:ММ:СС.мс)",
    alarmEnabled: "Включено",
    clickCountLabel: "Клики",
    clickDelayLabel: "Интервал (мс)",
    useEnterLabel: "Нажимать Enter вместо клика",
    syncTime: "Синхр. время",
    unsavedChanges: "Сохранение…",
    invalidTime: "Неверное время — ЧЧ:ММ:СС.мс",
    notSynced: "не доставлено",
    eventLog: "Журнал событий",
    unnamed: "(без имени)",
    logAppStarted: "Приложение запущено, MQTT-брокер работает на порту 1883.",
    logSaved: (id, n, d, enter) =>
      `Сохранено для ${id}: ${n} ${enter ? "нажатий Enter" : "клик(ов)"}, интервал ${d} мс.`,
    logSaveFailed: (e) => `Ошибка сохранения: ${e}`,
    logBadTime: (v) => `Неверное время "${v}" — формат ЧЧ:ММ:СС.мс (например 09:30:00.500).`,
    logSyncSent: (id) => `Время этого ПК отправлено на ${id}.`,
    logSyncFailed: (e) => `Ошибка синхронизации: ${e}`,
    logWifiSent: (id, ssid) =>
      ssid ? `Сеть Wi-Fi "${ssid}" отправлена на ${id}.` : `Приоритетная сеть Wi-Fi очищена для ${id}.`,
    logWifiFailed: (e) => `Ошибка обновления Wi-Fi: ${e}`,
    logAlarmFired: (dev, at, n) => `[${dev}] Будильник сработал в ${at} — отправлено кликов: ${n}`,
    serverTime: "Эталонное время (NTP)",
    computerTime: "Время на этом компьютере",
    timeDiff: "Разница",
    secUnit: "сек",
    timeRefresh: "Обновить",
    syncAll: "Синхронизировать все устройства",
    timeUnavailable: "NTP недоступен — используются часы этого ПК",
    logSyncAll: (n) => `Синхронизировано устройств с эталонным временем: ${n}.`,
    logSyncAllNone: "Нет устройств онлайн для синхронизации.",
  },
};

function defaultLang() {
  return localStorage.getItem("lang") || "ru";
}

let currentLang = defaultLang();

// ---------- Theme ----------

const systemDark = window.matchMedia("(prefers-color-scheme: dark)");

function applyTheme() {
  const pref = localStorage.getItem("theme") || "system";
  const dark = pref === "dark" || (pref === "system" && systemDark.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

systemDark.addEventListener("change", applyTheme);
applyTheme();

function t(key, ...args) {
  const entry = translations[currentLang][key] ?? translations.en[key];
  return typeof entry === "function" ? entry(...args) : entry;
}

function applyStaticTranslations() {
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n);
  });
  document.documentElement.lang = currentLang;
}

let logList;
let devices = []; // [{id, name, mac, selected, utcOffsetMinutes, lastSeenEpoch}]
const lastStatusByDevice = new Map(); // deviceId -> {payload, receivedAt}

function pad(n, width) {
  return String(n).padStart(width, "0");
}

function logLine(text) {
  const li = document.createElement("li");
  const now = new Date();
  li.textContent = `[${pad(now.getHours(), 2)}:${pad(now.getMinutes(), 2)}:${pad(now.getSeconds(), 2)}] ${text}`;
  logList.prepend(li);
  while (logList.children.length > 200) {
    logList.removeChild(logList.lastChild);
  }
}

function clampInt(value, min, max) {
  let n = parseInt(value, 10);
  if (Number.isNaN(n)) n = min;
  return Math.min(max, Math.max(min, n));
}

function deviceLabel(d) {
  return d.name && d.name.trim() ? d.name : t("unnamed");
}

function isOnline(deviceId) {
  const entry = lastStatusByDevice.get(deviceId);
  return !!entry && Date.now() - entry.receivedAt <= ONLINE_TIMEOUT_MS;
}

// ---------- Time field (single input, millisecond precision) ----------

function formatAlarmTime(a) {
  return `${pad(a.hour ?? 0, 2)}:${pad(a.minute ?? 0, 2)}:${pad(a.second ?? 0, 2)}.${pad(a.ms ?? 0, 3)}`;
}

/** Parses "HH:MM:SS.mmm" (ms optional) into {hour, minute, second, ms}, or null. */
function parseAlarmTime(str) {
  const m = /^(\d{1,2}):(\d{1,2}):(\d{1,2})(?:\.(\d{1,3}))?$/.exec(str.trim());
  if (!m) return null;
  const hour = +m[1];
  const minute = +m[2];
  const second = +m[3];
  const ms = +(m[4] ?? "0").padEnd(3, "0");
  if (hour > 23 || minute > 59 || second > 59 || ms > 999) return null;
  return { hour, minute, second, ms };
}

// ---------- Main page: device cards ----------

function cardFor(deviceId) {
  return document.querySelector(`#device-cards .device-card[data-device-id="${deviceId}"]`);
}

function buildCard(d) {
  const card = document.createElement("section");
  card.className = "panel device-card";
  card.dataset.deviceId = d.id;
  card.innerHTML = `
    <div class="card-head">
      <div>
        <span class="dev-name"></span>
        <span class="dev-meta mono"></span>
      </div>
      <div class="card-head-right">
        <span class="dev-time mono"></span>
        <span class="badge badge-warn card-unsynced" hidden></span>
        <span class="badge badge-off card-online"></span>
      </div>
    </div>
    <div class="card-grid">
      <label>
        <span class="l-time"></span>
        <input class="f-time mono" placeholder="00:00:00.000" spellcheck="false" />
      </label>
      <label>
        <span class="l-count"></span>
        <input class="f-count" type="number" min="1" max="100" />
      </label>
      <label>
        <span class="l-delay"></span>
        <input class="f-delay" type="number" min="0" max="5000" />
      </label>
    </div>
    <div class="card-row">
      <label class="inline-check">
        <input class="f-enabled" type="checkbox" />
        <span class="l-enabled"></span>
      </label>
      <label class="inline-check switch">
        <input class="f-enter" type="checkbox" />
        <span class="slider"></span>
        <span class="l-enter"></span>
      </label>
    </div>
    <div class="card-actions">
      <span class="dirty-note"></span>
      <button class="btn-sync"></button>
    </div>`;

  card.querySelector(".btn-sync").addEventListener("click", () => syncDevice(d.id));
  card.querySelectorAll("input").forEach((input) => {
    input.addEventListener("input", () => scheduleAutoSave(card));
    input.addEventListener("change", () => scheduleAutoSave(card));
  });
  card.querySelector(".f-time").addEventListener("blur", (e) => {
    const parsed = parseAlarmTime(e.target.value);
    if (parsed) e.target.value = formatAlarmTime(parsed);
  });
  return card;
}

const AUTOSAVE_DELAY_MS = 700;

/** Every edit saves itself: debounce so one save goes out after typing stops. */
function scheduleAutoSave(card) {
  card.classList.add("dirty");
  card.querySelector(".dirty-note").textContent = t("unsavedChanges");
  clearTimeout(card._autosaveTimer);
  card._autosaveTimer = setTimeout(() => saveCard(card), AUTOSAVE_DELAY_MS);
}

function applyCardTranslations(card) {
  card.querySelector(".l-time").textContent = t("timeLabel");
  card.querySelector(".l-count").textContent = t("clickCountLabel");
  card.querySelector(".l-delay").textContent = t("clickDelayLabel");
  card.querySelector(".l-enabled").textContent = t("alarmEnabled");
  card.querySelector(".l-enter").textContent = t("useEnterLabel");
  card.querySelector(".btn-sync").textContent = t("syncTime");
  card.querySelector(".dirty-note").textContent = t("unsavedChanges");
  card.querySelector(".card-unsynced").textContent = t("notSynced");
}

async function renderCards() {
  const container = document.querySelector("#device-cards");
  const selected = devices.filter((d) => d.selected);
  const selectedIds = new Set(selected.map((d) => d.id));

  // Drop cards for devices no longer selected.
  container.querySelectorAll(".device-card").forEach((card) => {
    if (!selectedIds.has(card.dataset.deviceId)) card.remove();
  });

  for (const d of selected) {
    let card = cardFor(d.id);
    if (!card) {
      card = buildCard(d);
      container.appendChild(card);
      applyCardTranslations(card);
      const cfg = await invoke("get_config", { deviceId: d.id });
      card.querySelector(".f-time").value = formatAlarmTime(cfg.alarm ?? {});
      card.querySelector(".f-count").value = cfg.clickCount ?? 4;
      card.querySelector(".f-delay").value = cfg.clickDelayMs ?? 10;
      card.querySelector(".f-enabled").checked = !!(cfg.alarm && cfg.alarm.enabled);
      card.querySelector(".f-enter").checked = !!cfg.useEnter;
    }
    card.querySelector(".dev-name").textContent = deviceLabel(d);
    card.querySelector(".dev-meta").textContent = d.mac ? `${d.id} · ${d.mac}` : d.id;
  }

  document.querySelector("#no-devices-hint").hidden = selected.length > 0;
  updateOnlineIndicators();
}

async function saveCard(card) {
  const deviceId = card.dataset.deviceId;
  const timeInput = card.querySelector(".f-time");
  const parsed = parseAlarmTime(timeInput.value);
  if (!parsed) {
    // Stay dirty and show what's wrong; the next valid edit will save itself.
    card.querySelector(".dirty-note").textContent = t("invalidTime");
    return;
  }

  const alarm = { ...parsed, enabled: card.querySelector(".f-enabled").checked };
  const clickCount = clampInt(card.querySelector(".f-count").value, 1, 100);
  const clickDelayMs = clampInt(card.querySelector(".f-delay").value, 0, 5000);
  const useEnter = card.querySelector(".f-enter").checked;

  try {
    await invoke("save_config", {
      deviceId,
      // The alarm is interpreted in this PC's local timezone.
      utcOffsetMinutes: -new Date().getTimezoneOffset(),
      alarm,
      clickCount,
      clickDelayMs,
      useEnter,
    });
    card.classList.remove("dirty");
    card.querySelector(".f-count").value = clickCount;
    card.querySelector(".f-delay").value = clickDelayMs;
    logLine(t("logSaved", deviceId, clickCount, clickDelayMs, useEnter));
    await refreshDevices(); // pick up the new saved/delivered state for the badges
  } catch (e) {
    logLine(t("logSaveFailed", e));
  }
}

/** True when the stored config hasn't reached the device yet. */
function isUnsynced(d) {
  return (
    !!d.configSavedEpoch &&
    (!d.configDeliveredEpoch || d.configSavedEpoch > d.configDeliveredEpoch)
  );
}

async function syncDevice(deviceId) {
  try {
    await invoke("force_sync", { deviceId });
    logLine(t("logSyncSent", deviceId));
  } catch (e) {
    logLine(t("logSyncFailed", e));
  }
}

// ---------- Settings page: device list ----------

function renderSettingsList() {
  const tbody = document.querySelector("#settings-rows");
  tbody.innerHTML = "";
  for (const d of devices) {
    const tr = document.createElement("tr");
    tr.dataset.deviceId = d.id;

    const tdUse = document.createElement("td");
    const check = document.createElement("input");
    check.type = "checkbox";
    check.checked = d.selected;
    check.addEventListener("change", async () => {
      await invoke("set_selected", { deviceId: d.id, selected: check.checked });
      await refreshDevices();
    });
    tdUse.appendChild(check);

    const tdName = document.createElement("td");
    tdName.textContent = deviceLabel(d);

    const tdId = document.createElement("td");
    tdId.textContent = d.id;
    tdId.className = "mono";

    const tdMac = document.createElement("td");
    tdMac.textContent = d.mac ?? "—";
    tdMac.className = "mono";

    // Online: the network it's actually on (from status). Offline: the
    // configured priority network, if any.
    const tdWifi = document.createElement("td");
    const status = lastStatusByDevice.get(d.id);
    tdWifi.textContent =
      (isOnline(d.id) && status?.payload.ssid) || d.wifiSsid || "—";

    const tdStatus = document.createElement("td");
    const badge = document.createElement("span");
    badge.className = "badge badge-off row-online";
    tdStatus.appendChild(badge);
    const warn = document.createElement("span");
    warn.className = "badge badge-warn row-unsynced";
    warn.textContent = t("notSynced");
    warn.hidden = !isUnsynced(d);
    tdStatus.appendChild(warn);

    const tdSync = document.createElement("td");
    const syncBtn = document.createElement("button");
    syncBtn.textContent = t("syncTime");
    syncBtn.addEventListener("click", () => syncDevice(d.id));
    tdSync.appendChild(syncBtn);

    tr.append(tdUse, tdName, tdId, tdMac, tdWifi, tdStatus, tdSync);
    tbody.appendChild(tr);
  }
  renderWifiDeviceSelect();
  updateOnlineIndicators();
}

// ---------- Device Wi-Fi form ----------

function renderWifiDeviceSelect() {
  const sel = document.querySelector("#wifi-device");
  const prev = sel.value;
  sel.innerHTML = "";
  for (const d of devices) {
    const opt = document.createElement("option");
    opt.value = d.id;
    opt.textContent = `${deviceLabel(d)} — ${d.id}`;
    sel.appendChild(opt);
  }
  if (devices.some((d) => d.id === prev)) sel.value = prev;
}

function prefillWifiForm() {
  const id = document.querySelector("#wifi-device").value;
  const d = devices.find((x) => x.id === id);
  document.querySelector("#wifi-ssid").value = (d && d.wifiSsid) || "";
  document.querySelector("#wifi-pass").value = "";
}

async function sendWifiToDevice() {
  const deviceId = document.querySelector("#wifi-device").value;
  if (!deviceId) return;
  const ssid = document.querySelector("#wifi-ssid").value.trim();
  const password = document.querySelector("#wifi-pass").value;
  try {
    await invoke("set_wifi", { deviceId, ssid, password });
    logLine(t("logWifiSent", deviceId, ssid));
    await refreshDevices();
  } catch (e) {
    logLine(t("logWifiFailed", e));
  }
}

// ---------- Online status ----------

function setBadge(el, online) {
  el.textContent = online ? t("online") : t("offline");
  el.classList.toggle("badge-on", online);
  el.classList.toggle("badge-off", !online);
}

function updateOnlineIndicators() {
  document.querySelectorAll("#device-cards .device-card").forEach((card) => {
    const id = card.dataset.deviceId;
    setBadge(card.querySelector(".card-online"), isOnline(id));
    const d = devices.find((x) => x.id === id);
    card.querySelector(".card-unsynced").hidden = !(d && isUnsynced(d));
  });
  document.querySelectorAll("#settings-rows tr").forEach((tr) => {
    setBadge(tr.querySelector(".row-online"), isOnline(tr.dataset.deviceId));
  });
}

// ---------- Live device clock ----------

// deviceEpochMs - pcEpochMs, measured when each status arrives. Between
// statuses the PC clock carries the display forward, so the shown time stays
// millisecond-accurate (± MQTT latency on the LAN).
const timeOffsetByDevice = new Map();

function renderDeviceClocks() {
  document.querySelectorAll("#device-cards .device-card").forEach((card) => {
    const id = card.dataset.deviceId;
    const el = card.querySelector(".dev-time");
    if (!isOnline(id)) {
      el.textContent = "";
      return;
    }
    const offset = timeOffsetByDevice.get(id);
    if (offset === undefined) {
      // Old firmware without epochMs — show its coarse reported time instead.
      el.textContent = lastStatusByDevice.get(id)?.payload.currentTime ?? "";
      return;
    }
    const d = devices.find((x) => x.id === id);
    const utcOffsetMin = d ? d.utcOffsetMinutes : 0;
    const local = new Date(Date.now() + offset + utcOffsetMin * 60000);
    el.textContent = `${pad(local.getUTCHours(), 2)}:${pad(local.getUTCMinutes(), 2)}:${pad(
      local.getUTCSeconds(), 2)}.${pad(local.getUTCMilliseconds(), 3)}`;
  });
}

// ---------- Data / events ----------

async function refreshDevices() {
  devices = await invoke("list_devices");
  renderSettingsList();
  await renderCards();
}

function handleStatus(payloadStr) {
  let s;
  try {
    s = JSON.parse(payloadStr);
  } catch {
    return;
  }
  const isNewDevice = !devices.some((d) => d.id === s.deviceId);
  lastStatusByDevice.set(s.deviceId, { payload: s, receivedAt: Date.now() });
  if (typeof s.epochMs === "number") {
    timeOffsetByDevice.set(s.deviceId, s.epochMs - Date.now());
  }
  if (isNewDevice) {
    refreshDevices();
  } else {
    updateOnlineIndicators();
  }
}

function handleEvent(payloadStr) {
  let e;
  try {
    e = JSON.parse(payloadStr);
  } catch {
    return;
  }
  logLine(t("logAlarmFired", e.deviceId, e.firedAt, e.clickCount));
}

// ---------- Pages / language ----------

function showPage(pageId) {
  document.querySelectorAll(".page").forEach((p) => (p.hidden = p.id !== pageId));
  document.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.page === pageId));
}

function setLanguage(lang) {
  currentLang = lang;
  localStorage.setItem("lang", lang);
  applyStaticTranslations();
  document.querySelectorAll("#device-cards .device-card").forEach(applyCardTranslations);
  renderSettingsList();
  updateOnlineIndicators();
}

// ---- Time synchronization panel ----
// offsetMs = true(NTP) - thisPC. server_time = now + offsetMs.
let timeInfo = { offsetMs: 0, ok: false, server: "", rttMs: 0 };

function paintTime(sel, ms) {
  const d = new Date(ms);
  const p = (n, w = 2) => String(n).padStart(w, "0");
  document.querySelector(sel).innerHTML =
    `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}` +
    `<span class="ms">${p(d.getMilliseconds(), 3)}</span>`;
}

function renderTimeClocks() {
  const now = Date.now();
  paintTime("#server-time", now + timeInfo.offsetMs);
  paintTime("#pc-time", now);
  // Match the reference display: difference = thisComputer − server = −offset.
  const diff = -timeInfo.offsetMs / 1000;
  const el = document.querySelector("#time-diff");
  el.innerHTML = `${diff >= 0 ? "+" : ""}${diff.toFixed(3)} <span class="unit">${t("secUnit")}</span>`;
  el.classList.toggle("warn", Math.abs(timeInfo.offsetMs) >= 100);
}

function updateTimeServerLabel() {
  const el = document.querySelector("#time-server");
  if (!el) return;
  el.textContent = timeInfo.ok ? `${timeInfo.server} · RTT ${timeInfo.rttMs}ms` : t("timeUnavailable");
}

async function pollTimeStatus() {
  try {
    const info = await invoke("time_status");
    timeInfo = { offsetMs: info.offsetMs, ok: info.ok, server: info.server, rttMs: info.rttMs };
    updateTimeServerLabel();
  } catch (e) {
    /* keep last known offset */
  }
}

async function refreshTimeOffset() {
  const btn = document.querySelector("#btn-time-refresh");
  if (btn) btn.disabled = true;
  try {
    const info = await invoke("time_refresh");
    timeInfo = { offsetMs: info.offsetMs, ok: info.ok, server: info.server, rttMs: info.rttMs };
    updateTimeServerLabel();
  } catch (e) {
    /* leave the cached value in place */
  } finally {
    if (btn) btn.disabled = false;
  }
}

async function syncAllDevices() {
  const statusEl = document.querySelector("#sync-all-status");
  const btn = document.querySelector("#btn-sync-all");
  if (btn) btn.disabled = true;
  try {
    const n = await invoke("force_sync_all");
    const msg = n > 0 ? t("logSyncAll", n) : t("logSyncAllNone");
    logLine(msg);
    if (statusEl) {
      statusEl.textContent = msg;
      setTimeout(() => (statusEl.textContent = ""), 4000);
    }
    await refreshDevices();
  } catch (e) {
    logLine(t("logSyncFailed", e));
  } finally {
    if (btn) btn.disabled = false;
  }
}

window.addEventListener("DOMContentLoaded", () => {
  logList = document.querySelector("#log-list");

  // App version comes from src-tauri/tauri.conf.json — bump it there.
  window.__TAURI__.app.getVersion().then((v) => {
    document.querySelector("#app-version").textContent = `v${v}`;
  });

  // App instance ID — lets you tell apart multiple apps on one network.
  invoke("instance_id")
    .then((id) => {
      document.querySelector("#app-instance").textContent = `#${id}`;
    })
    .catch(() => {});

  const langSelect = document.querySelector("#lang-select");
  langSelect.value = currentLang;
  applyStaticTranslations();
  langSelect.addEventListener("change", () => setLanguage(langSelect.value));

  const themeSelect = document.querySelector("#theme-select");
  themeSelect.value = localStorage.getItem("theme") || "system";
  themeSelect.addEventListener("change", () => {
    localStorage.setItem("theme", themeSelect.value);
    applyTheme();
  });

  document.querySelectorAll(".tab").forEach((b) =>
    b.addEventListener("click", () => showPage(b.dataset.page)),
  );

  document.querySelector("#wifi-device").addEventListener("change", prefillWifiForm);
  document.querySelector("#btn-wifi-send").addEventListener("click", sendWifiToDevice);

  document.querySelector("#btn-time-refresh").addEventListener("click", refreshTimeOffset);
  document.querySelector("#btn-sync-all").addEventListener("click", syncAllDevices);

  listen("device-status", (event) => handleStatus(event.payload));
  listen("device-event", (event) => handleEvent(event.payload));

  // Time panel: tick the clocks smoothly, refresh the cached offset every few
  // seconds (instant), and do one network NTP query on startup.
  setInterval(renderTimeClocks, 100);
  setInterval(pollTimeStatus, 3000);
  refreshTimeOffset();

  setInterval(updateOnlineIndicators, 2000);
  setInterval(renderDeviceClocks, 50);
  // The delivered/unsynced state changes in the backend (e.g. a device
  // reconnects and requests its config), so re-pull the list periodically.
  setInterval(refreshDevices, 5000);

  refreshDevices();
  logLine(t("logAppStarted"));
});
