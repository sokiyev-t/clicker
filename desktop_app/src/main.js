const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const translations = {
  en: {
    title: "Clicker Scheduler",
    devices: "Devices",
    refresh: "Refresh",
    deviceIdPlaceholder: "Device ID (from Serial log at boot)",
    addDevice: "+ Add Device",
    friendlyNamePlaceholder: "Friendly name",
    rename: "Rename",
    deleteDevice: "Delete Device",
    deviceStatus: "Device Status",
    connection: "Connection",
    connected: "connected",
    noDevice: "no device",
    ip: "IP",
    ntpSynced: "NTP Synced",
    yes: "yes",
    no: "no",
    deviceTime: "Device Time",
    lastSync: "Last Sync",
    freeHeap: "Free Heap",
    forceSync: "Force Sync Now",
    timezone: "Timezone",
    utcOffsetLabel: "UTC offset (hours)",
    tzFromPc: "Use this PC's timezone",
    utcOffsetHint: "e.g. UTC+5 → enter 5. UTC-3:30 → enter -3.5. Applies to alarm times for this device. Remember to click Save to Device.",
    logTzFilled: (h) => `Filled UTC offset from this PC: ${h}. Click Save to Device to apply it.`,
    logUnsavedTz: "Timezone changed but not saved yet — click Save to Device.",
    alarm: "Alarm",
    alarmHint: "One daily time, matched down to the millisecond.",
    alarmEnabled: "Alarm enabled",
    clicks: "Clicks",
    clicksHint: "When the alarm fires, send this many clicks, spaced this far apart.",
    clickCountLabel: "Number of clicks",
    clickDelayLabel: "Delay between clicks (ms)",
    colHH: "HH",
    colMM: "MM",
    colSS: "SS",
    colMs: "mmm",
    saveToDevice: "Save to Device",
    allSaved: "All changes saved",
    unsavedChanges: "Unsaved changes — click Save to Device",
    eventLog: "Event Log",
    unnamed: "(unnamed)",
    bytes: "bytes",
    logAppStarted: "App started, MQTT broker running on port 1883.",
    logDeviceAlreadyExists: (id) => `Device ${id} already exists — selecting it instead of resetting it.`,
    logAddedDevice: (id) => `Added device ${id}.`,
    logRenamed: (id, name) => `Renamed ${id} to "${name}".`,
    logDeleteConfirm: (id) => `Delete device ${id} and its schedule? This cannot be undone.`,
    logDeletedDevice: (id) => `Deleted device ${id}.`,
    logSaved: (id, n, d) => `Saved for ${id}: ${n} click(s), ${d}ms apart.`,
    logSaveFailed: (e) => `Save failed: ${e}`,
    logNoDeviceSelected: "No device selected.",
    logForceSyncRequested: (id) => `Requested immediate NTP resync for ${id}.`,
    logSyncFailed: (e) => `Sync request failed: ${e}`,
    logAlarmFired: (dev, at, n) => `[${dev}] Alarm fired at ${at} — ${n} click(s) sent`,
  },
  ru: {
    title: "Планировщик кликера",
    devices: "Устройства",
    refresh: "Обновить",
    deviceIdPlaceholder: "ID устройства (см. Serial при загрузке)",
    addDevice: "+ Добавить устройство",
    friendlyNamePlaceholder: "Понятное имя",
    rename: "Переименовать",
    deleteDevice: "Удалить устройство",
    deviceStatus: "Статус устройства",
    connection: "Соединение",
    connected: "подключено",
    noDevice: "нет устройства",
    ip: "IP",
    ntpSynced: "Синхронизация NTP",
    yes: "да",
    no: "нет",
    deviceTime: "Время устройства",
    lastSync: "Последняя синхронизация",
    freeHeap: "Свободная память",
    forceSync: "Синхронизировать сейчас",
    timezone: "Часовой пояс",
    utcOffsetLabel: "Смещение UTC (часы)",
    tzFromPc: "Взять с этого ПК",
    utcOffsetHint: "Например, UTC+5 → введите 5. UTC-3:30 → введите -3.5. Применяется к времени будильников этого устройства. Не забудьте нажать «Сохранить на устройство».",
    logTzFilled: (h) => `Смещение UTC взято с этого ПК: ${h}. Нажмите «Сохранить на устройство», чтобы применить.`,
    logUnsavedTz: "Часовой пояс изменён, но ещё не сохранён — нажмите «Сохранить на устройство».",
    alarm: "Будильник",
    alarmHint: "Один ежедневный момент времени, с точностью до миллисекунды.",
    alarmEnabled: "Будильник включён",
    clicks: "Клики",
    clicksHint: "При срабатывании будильника отправить столько кликов с таким интервалом.",
    clickCountLabel: "Количество кликов",
    clickDelayLabel: "Интервал между кликами (мс)",
    colHH: "ЧЧ",
    colMM: "ММ",
    colSS: "СС",
    colMs: "мс",
    saveToDevice: "Сохранить на устройство",
    allSaved: "Все изменения сохранены",
    unsavedChanges: "Есть несохранённые изменения — нажмите «Сохранить на устройство»",
    eventLog: "Журнал событий",
    unnamed: "(без имени)",
    bytes: "байт",
    logAppStarted: "Приложение запущено, MQTT-брокер работает на порту 1883.",
    logDeviceAlreadyExists: (id) => `Устройство ${id} уже существует — выбираем его вместо сброса.`,
    logAddedDevice: (id) => `Добавлено устройство ${id}.`,
    logRenamed: (id, name) => `Устройство ${id} переименовано в "${name}".`,
    logDeleteConfirm: (id) => `Удалить устройство ${id} и его расписание? Это действие необратимо.`,
    logDeletedDevice: (id) => `Устройство ${id} удалено.`,
    logSaved: (id, n, d) => `Сохранено для ${id}: ${n} клик(ов), интервал ${d} мс.`,
    logSaveFailed: (e) => `Ошибка сохранения: ${e}`,
    logNoDeviceSelected: "Устройство не выбрано.",
    logForceSyncRequested: (id) => `Запрошена немедленная синхронизация NTP для ${id}.`,
    logSyncFailed: (e) => `Ошибка запроса синхронизации: ${e}`,
    logAlarmFired: (dev, at, n) => `[${dev}] Будильник сработал в ${at} — отправлено кликов: ${n}`,
  },
};

function defaultLang() {
  const saved = localStorage.getItem("lang");
  if (saved) return saved;
  // Fall back to the system/UI locale so Russian users don't start in English.
  const locale = (navigator.language || "en").toLowerCase();
  return locale.startsWith("ru") ? "ru" : "en";
}

let currentLang = defaultLang();

function t(key, ...args) {
  const entry = translations[currentLang][key] ?? translations.en[key];
  return typeof entry === "function" ? entry(...args) : entry;
}

function applyStaticTranslations() {
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n);
  });
  document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
    el.placeholder = t(el.dataset.i18nPlaceholder);
  });
  document.documentElement.lang = currentLang;
}

let logList;
let deviceSelect;

let currentDeviceId = null;
let devices = []; // [{id, name, utcOffsetMinutes, lastSeenEpoch}]
let formDirty = false; // unsaved edits present; blocks background reloads from clobbering them
const lastStatusByDevice = new Map(); // deviceId -> {payload, receivedAt}

function setDirty(dirty) {
  formDirty = dirty;
  const bar = document.querySelector("#save-bar");
  const status = document.querySelector("#save-status");
  if (!bar || !status) return;
  bar.classList.toggle("dirty", dirty);
  status.textContent = dirty ? t("unsavedChanges") : t("allSaved");
}

function markDirty() {
  setDirty(true);
}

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

// ---------- Alarm + click settings ----------

function renderAlarm(alarm, clickCount, clickDelayMs) {
  const a = alarm || { hour: 0, minute: 0, second: 0, ms: 0, enabled: false };
  document.querySelector("#alarm-enabled").checked = !!a.enabled;
  document.querySelector("#alarm-hour").value = a.hour ?? 0;
  document.querySelector("#alarm-minute").value = a.minute ?? 0;
  document.querySelector("#alarm-second").value = a.second ?? 0;
  document.querySelector("#alarm-ms").value = a.ms ?? 0;
  document.querySelector("#click-count").value = clickCount ?? 4;
  document.querySelector("#click-delay").value = clickDelayMs ?? 10;
}

function collectAlarm() {
  return {
    enabled: document.querySelector("#alarm-enabled").checked,
    hour: clampInt(document.querySelector("#alarm-hour").value, 0, 23),
    minute: clampInt(document.querySelector("#alarm-minute").value, 0, 59),
    second: clampInt(document.querySelector("#alarm-second").value, 0, 59),
    ms: clampInt(document.querySelector("#alarm-ms").value, 0, 999),
  };
}

// ---------- Devices ----------

function deviceLabel(d) {
  const name = d.name && d.name.trim() ? d.name : t("unnamed");
  return `${name} — ${d.id}`;
}

async function refreshDeviceList(preserveSelection = true) {
  devices = await invoke("list_devices");
  const previous = currentDeviceId;

  deviceSelect.innerHTML = "";
  for (const d of devices) {
    const opt = document.createElement("option");
    opt.value = d.id;
    opt.textContent = deviceLabel(d);
    deviceSelect.appendChild(opt);
  }

  if (devices.length === 0) {
    currentDeviceId = null;
    return;
  }

  const stillExists = preserveSelection && devices.some((d) => d.id === previous);
  const target = stillExists ? previous : devices[0].id;
  deviceSelect.value = target;
  await selectDevice(target);
}

async function selectDevice(deviceId) {
  // A background refresh must never wipe edits the user hasn't saved yet.
  const isSameDevice = deviceId === currentDeviceId;
  if (isSameDevice && formDirty) {
    renderStatusFor(deviceId);
    return;
  }

  currentDeviceId = deviceId;
  const cfg = await invoke("get_config", { deviceId });
  document.querySelector("#utc-offset").value = (cfg.utcOffsetMinutes ?? 0) / 60;
  renderAlarm(cfg.alarm, cfg.clickCount, cfg.clickDelayMs);

  const dev = devices.find((d) => d.id === deviceId);
  document.querySelector("#device-name").value = (dev && dev.name) || "";

  setDirty(false);
  renderStatusFor(deviceId);
}

async function addDeviceById() {
  const input = document.querySelector("#new-device-id");
  const id = input.value.trim();
  if (!id) return;

  if (devices.some((d) => d.id === id)) {
    logLine(t("logDeviceAlreadyExists", id));
    input.value = "";
    deviceSelect.value = id;
    await selectDevice(id);
    return;
  }

  // Seed a new device with this PC's timezone and the defaults; nothing fires
  // until the alarm is explicitly enabled and saved.
  await invoke("save_config", {
    deviceId: id,
    utcOffsetMinutes: -new Date().getTimezoneOffset(),
    alarm: { hour: 0, minute: 0, second: 0, ms: 0, enabled: false },
    clickCount: 4,
    clickDelayMs: 10,
  });
  input.value = "";
  await refreshDeviceList(false);
  deviceSelect.value = id;
  await selectDevice(id);
  logLine(t("logAddedDevice", id));
}

async function renameCurrentDevice() {
  if (!currentDeviceId) return;
  const name = document.querySelector("#device-name").value.trim();
  await invoke("rename_device", { deviceId: currentDeviceId, name });
  await refreshDeviceList();
  logLine(t("logRenamed", currentDeviceId, name));
}

async function deleteCurrentDevice() {
  if (!currentDeviceId) return;
  const id = currentDeviceId;
  if (!confirm(t("logDeleteConfirm", id))) return;
  await invoke("delete_device", { deviceId: id });
  await refreshDeviceList(false);
  logLine(t("logDeletedDevice", id));
}

// ---------- Save / sync ----------

async function saveConfig() {
  if (!currentDeviceId) {
    logLine(t("logNoDeviceSelected"));
    return;
  }
  let utcOffsetHours = parseFloat(document.querySelector("#utc-offset").value);
  if (Number.isNaN(utcOffsetHours)) utcOffsetHours = 0;
  utcOffsetHours = Math.min(24, Math.max(-24, utcOffsetHours));
  const utcOffsetMinutes = Math.round(utcOffsetHours * 60);

  const alarm = collectAlarm();
  const clickCount = clampInt(document.querySelector("#click-count").value, 1, 100);
  const clickDelayMs = clampInt(document.querySelector("#click-delay").value, 0, 5000);

  try {
    await invoke("save_config", {
      deviceId: currentDeviceId,
      utcOffsetMinutes,
      alarm,
      clickCount,
      clickDelayMs,
    });
    setDirty(false);
    logLine(t("logSaved", currentDeviceId, clickCount, clickDelayMs));
  } catch (e) {
    logLine(t("logSaveFailed", e));
  }
}

async function forceSync() {
  if (!currentDeviceId) return;
  try {
    await invoke("force_sync", { deviceId: currentDeviceId });
    logLine(t("logForceSyncRequested", currentDeviceId));
  } catch (e) {
    logLine(t("logSyncFailed", e));
  }
}

function fillTimezoneFromPc() {
  // getTimezoneOffset() returns minutes *behind* UTC, so negate it.
  const hours = -new Date().getTimezoneOffset() / 60;
  document.querySelector("#utc-offset").value = hours;
  markDirty();
  logLine(t("logTzFilled", hours));
}

// ---------- Status ----------

function setConnected(isConnected) {
  const el = document.querySelector("#st-connected");
  el.textContent = isConnected ? t("connected") : t("noDevice");
  el.className = "value badge " + (isConnected ? "badge-on" : "badge-off");
}

function renderStatusFor(deviceId) {
  const entry = lastStatusByDevice.get(deviceId);
  if (!entry || Date.now() - entry.receivedAt > 10000) {
    setConnected(false);
    document.querySelector("#st-ip").textContent = "—";
    document.querySelector("#st-ntp").textContent = "—";
    document.querySelector("#st-time").textContent = "—";
    document.querySelector("#st-heap").textContent = "—";
    return;
  }
  const s = entry.payload;
  setConnected(true);
  document.querySelector("#st-ip").textContent = s.ip ?? "—";
  document.querySelector("#st-ntp").textContent = s.ntpSynced ? t("yes") : t("no");
  document.querySelector("#st-time").textContent = s.currentTime ?? "—";
  document.querySelector("#st-heap").textContent = s.freeHeap ? `${s.freeHeap} ${t("bytes")}` : "—";
  if (s.lastSyncEpoch) {
    const d = new Date(s.lastSyncEpoch * 1000);
    document.querySelector("#st-lastsync").textContent = d.toLocaleTimeString();
  }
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

  if (s.deviceId === currentDeviceId) {
    renderStatusFor(s.deviceId);
  }
  if (isNewDevice) {
    refreshDeviceList();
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

function setLanguage(lang) {
  currentLang = lang;
  localStorage.setItem("lang", lang);
  applyStaticTranslations();
  setDirty(formDirty); // re-render save-bar text in the new language
  refreshDeviceList(); // re-render device labels ("(unnamed)" etc.) in new language
  if (currentDeviceId) renderStatusFor(currentDeviceId);
}

window.addEventListener("DOMContentLoaded", () => {
  logList = document.querySelector("#log-list");
  deviceSelect = document.querySelector("#device-select");

  const langSelect = document.querySelector("#lang-select");
  langSelect.value = currentLang;
  applyStaticTranslations();
  langSelect.addEventListener("change", () => setLanguage(langSelect.value));

  deviceSelect.addEventListener("change", () => selectDevice(deviceSelect.value));
  document.querySelector("#btn-refresh-devices").addEventListener("click", () => refreshDeviceList());
  document.querySelector("#btn-add-device").addEventListener("click", addDeviceById);
  document.querySelector("#btn-rename-device").addEventListener("click", renameCurrentDevice);
  document.querySelector("#btn-delete-device").addEventListener("click", deleteCurrentDevice);
  document.querySelector("#btn-save").addEventListener("click", saveConfig);
  document.querySelector("#btn-sync").addEventListener("click", forceSync);
  document.querySelector("#btn-tz-from-pc").addEventListener("click", fillTimezoneFromPc);

  // Any edit to the config form marks it unsaved.
  ["#utc-offset", "#alarm-hour", "#alarm-minute", "#alarm-second", "#alarm-ms", "#click-count", "#click-delay"].forEach(
    (sel) => document.querySelector(sel).addEventListener("input", markDirty),
  );
  document.querySelector("#alarm-enabled").addEventListener("change", markDirty);

  listen("device-status", (event) => handleStatus(event.payload));
  listen("device-event", (event) => handleEvent(event.payload));

  setInterval(() => {
    if (currentDeviceId) renderStatusFor(currentDeviceId);
  }, 2000);

  setDirty(false);
  refreshDeviceList();
  logLine(t("logAppStarted"));
});
