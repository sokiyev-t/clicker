/*
  ESP32-S3 Super Mini — Scheduled USB Mouse Clicker
  ---------------------------------------------------
  1. Connects to WiFi, syncs wall-clock time from NTP (millisecond precision
     via the system's gettimeofday(), continuously updated in the background).
  2. Connects out to an MQTT broker (the companion desktop app acts as the
     broker) to receive alarm schedules and report status/events.
  3. Fires a burst of USB HID mouse left-clicks at one configured
     hour:minute:second.millisecond, once per day, matched against the
     synced wall clock. The burst is `clickCount` clicks (default 4) spaced
     `clickDelayMs` apart (default 10ms).
  4. Keeps the existing manual controls: external button on GPIO13 cycles
     LED colors and sends a manual click; onboard LED shows solid blue once
     WiFi is connected.

  On this board the onboard "BOOT" button is wired to EN/reset, not GPIO0, and
  GPIO0 isn't broken out to a header pin at all on this board variant (confirmed
  empirically with the gpio_finder sketch). Wire an external momentary
  push-button between GPIO13 and GND for the manual click / color cycle.

  Libraries needed (Library Manager):
    Adafruit NeoPixel
    PubSubClient (by Nick O'Leary)
    ArduinoJson (v7)

  Board settings in Arduino IDE:
    Board:            "ESP32S3 Dev Module"
    USB Mode:         "USB-OTG (TinyUSB)"   <- required for USB HID mouse support
    USB CDC On Boot:  "Enabled"             <- important, or Serial won't show over USB
    Upload Mode:      "UART0 / Hardware CDC"
    Flash Size:       4MB (or whatever your module has)

  IMPORTANT — edit BROKER_HOST below to your PC's LAN IP address (the machine
  running the companion desktop app / MQTT broker), found via `ipconfig`.
*/

#include <Adafruit_NeoPixel.h>
#include <WiFi.h>
#include <ESPmDNS.h>
#include <USB.h>
#include <USBHIDMouse.h>
#include <USBHIDKeyboard.h>
#include <PubSubClient.h>
#include <ArduinoJson.h>
#include <Preferences.h>
#include <time.h>
#include <sys/time.h>
#include "esp_sntp.h"

#define LED_PIN     48   // onboard RGB LED data pin (try 38 or 21 if this doesn't work)
#define LED_COUNT   1
#define BOOT_BTN    13   // external button: pulls LOW when pressed

#define DEFAULT_CLICK_COUNT     4
#define DEFAULT_CLICK_DELAY_MS  10
#define MAX_CLICK_COUNT         100
#define MAX_CLICK_DELAY_MS      5000

// Built-in fallback network: every clicker knows it out of the box. Bring up
// a hotspot with these credentials to adopt a device, then push its real
// (priority) network from the desktop app. The pushed network is stored in
// flash and tried first on every boot; this one is the permanent fallback.
const char* DEFAULT_WIFI_SSID     = "Clicker";
const char* DEFAULT_WIFI_PASSWORD = "cl11223344";

// How the device finds the PC running the app, in order of preference:
//   1. DNS-SD service discovery — the desktop app advertises the broker as
//      "_clicker-mqtt._tcp". The device browses for whoever offers that service
//      and uses its current IP + port, so nothing is hardcoded: the PC can get
//      any DHCP address, be on any shared network, or change machines entirely.
//   2. The network gateway — covers a hotspot hosted by the PC itself, where
//      multicast DNS may not be forwarded but the PC is the gateway.
// mqttReconnect() rotates to the next candidate after each failed attempt.
const char* BROKER_SERVICE = "clicker-mqtt"; // DNS-SD service, "_tcp" proto
const uint16_t BROKER_PORT = 1883;           // fallback port for the gateway path

// Device ID is derived from this chip's MAC address at boot (see setup()),
// so multiple boards can share the same broker without any per-device edits.
// One alarm per device: at this moment the board sends `clickCount` clicks,
// spaced `clickDelayMs` apart. Defined up here so Arduino's auto-generated
// function prototypes (inserted before the first function) can see the type.
struct Alarm {
  bool enabled;
  uint8_t hour;
  uint8_t minute;
  uint8_t second;
  uint16_t ms;
};

String deviceId;
String topicConfigSet;
String topicConfigRequest;
String topicStatus;
String topicEvent;
String topicSync;
String topicTimeReq;   // device -> app: "what time is it?" (Cristian's algorithm)
String topicTimeResp;  // app -> device: PC time, so the device can compensate delay

void initDeviceIdentity() {
  String mac = WiFi.macAddress();
  mac.replace(":", "");
  deviceId = mac.substring(6); // last 3 bytes (6 hex chars) is enough to be unique among your own boards
  topicConfigSet     = "clicker/" + deviceId + "/config/set";
  topicConfigRequest = "clicker/" + deviceId + "/config/request";
  topicStatus        = "clicker/" + deviceId + "/status";
  topicEvent         = "clicker/" + deviceId + "/event";
  topicSync          = "clicker/" + deviceId + "/sync";
  topicTimeReq       = "clicker/" + deviceId + "/timereq";
  topicTimeResp      = "clicker/" + deviceId + "/timeresp";
  Serial.printf("Device ID: %s\n", deviceId.c_str());
}

USBHIDMouse Mouse;
USBHIDKeyboard Keyboard;
Adafruit_NeoPixel pixel(LED_COUNT, LED_PIN, NEO_GRB + NEO_KHZ800);
WiFiClient wifiClient;
PubSubClient mqttClient(wifiClient);
Preferences prefs;

Alarm alarmCfg = {false, 0, 0, 0, 0};
uint16_t clickCount = DEFAULT_CLICK_COUNT;
uint16_t clickDelayMs = DEFAULT_CLICK_DELAY_MS;
bool useEnter = false; // when true, fire the Enter key instead of a mouse click
int utcOffsetMinutes = 0;

volatile bool ntpSynced = false;
time_t lastSyncEpoch = 0;

// ---- Dedicated firing task (Core 1) state ----
// alarmCfg / utcOffsetMinutes are written from the MQTT callback (loop task) and
// read from the firing task, so guard the shared copy with a spinlock.
portMUX_TYPE alarmMux = portMUX_INITIALIZER_UNLOCKED;
TaskHandle_t alarmTaskHandle = nullptr;
volatile int64_t firedTargetUs = 0;      // epoch us of the alarm we last fired (dedupe)
volatile int64_t pendingEventUs = 0;     // set by firing task -> loop publishes the event
const int64_t ALARM_SPIN_US = 15000;     // busy-wait the final 15 ms for precision

// ---- Cristian's-algorithm clock sync state ----
volatile int64_t syncReqSentUs = 0;      // device clock when the outstanding request went out
volatile uint32_t syncSeq = 0;           // correlates request/response
volatile int64_t syncBurstBestRtt = 0;   // smallest RTT seen in the current burst (0 = none yet)
volatile int64_t lastAppliedRttUs = 0;   // RTT of the sample we last synced to (diagnostics)
int syncBurstRemaining = 0;              // requests left to send in the current burst
unsigned long lastSyncStep = 0;          // millis() of the last request in the burst
unsigned long lastPeriodicSync = 0;      // millis() of the last periodic burst
bool forceSyncBurst = false;             // request a fresh burst (e.g. after a new alarm)
const unsigned long SYNC_STEP_MS = 120;      // spacing between requests within a burst
const unsigned long PERIODIC_SYNC_MS = 15000; // re-tighten the clock every 15 s
const int SYNC_BURST_COUNT = 6;              // samples per burst; keep the lowest-RTT one
// Just before the alarm, loop() stops all MQTT/sync/status work so no network
// activity competes with the firing task for the last stretch. The clock was
// already tightened by the periodic/on-new-alarm sync bursts; crystal drift
// over this window is only microseconds.
const int64_t FIRE_QUIET_US = 1500000;       // go radio-quiet 1.5 s before firing

// Status LED colors (WS2812, GRB order handled by the library via 0xRRGGBB).
const uint32_t LED_RED   = 0xFF0000; // Wi-Fi disconnected
const uint32_t LED_BLUE  = 0x0000FF; // connected to the fallback "Clicker" hotspot
const uint32_t LED_GREEN = 0x00FF00; // connected to the managed (priority) network
const uint32_t LED_WHITE = 0xFFFFFF; // command-accepted acknowledgement flash

unsigned long lastBlink = 0;
bool ledOn = true;
uint32_t lastLedColor = 0xFFFFFFFF;   // last value pushed to the pixel (avoid redundant show())
int ledAckSteps = 0;                  // remaining half-steps of the "command accepted" flash
unsigned long ledAckLast = 0;
unsigned long lastBtnCheck = 0;
bool lastBtnState = HIGH;
unsigned long lastMqttAttempt = 0;
unsigned long lastStatusPublish = 0;

// User-managed priority WiFi (pushed from the app over MQTT, kept in flash).
String userWifiSsid;
String userWifiPass;
unsigned long wifiReconnectAt = 0; // apply a pushed WiFi change shortly after it arrives
unsigned long lastWifiRetry = 0;
int brokerCandidate = 0; // 0 = DNS-SD service discovery, 1 = gateway
bool mdnsStarted = false;

// ---------- Config persistence ----------

void loadConfig() {
  prefs.begin("clicker", true);
  utcOffsetMinutes = prefs.getInt("utcoff", 0);
  clickCount = prefs.getUShort("clicks", DEFAULT_CLICK_COUNT);
  clickDelayMs = prefs.getUShort("clickdelay", DEFAULT_CLICK_DELAY_MS);
  useEnter = prefs.getBool("useenter", false);
  prefs.getBytes("alarm", &alarmCfg, sizeof(alarmCfg));
  userWifiSsid = prefs.getString("wifissid", "");
  userWifiPass = prefs.getString("wifipass", "");
  prefs.end();
  firedTargetUs = 0;
}

void saveConfig() {
  prefs.begin("clicker", false);
  prefs.putInt("utcoff", utcOffsetMinutes);
  prefs.putUShort("clicks", clickCount);
  prefs.putUShort("clickdelay", clickDelayMs);
  prefs.putBool("useenter", useEnter);
  prefs.putBytes("alarm", &alarmCfg, sizeof(alarmCfg));
  prefs.putString("wifissid", userWifiSsid);
  prefs.putString("wifipass", userWifiPass);
  prefs.end();
}

// ---------- Time / NTP ----------

void onTimeSync(struct timeval *tv) {
  ntpSynced = true;
  lastSyncEpoch = tv->tv_sec;
  Serial.println("NTP time synced.");
}

void applyTimeConfig() {
  sntp_set_time_sync_notification_cb(onTimeSync);
  configTime(utcOffsetMinutes * 60, 0, "pool.ntp.org", "time.google.com");
}

void formatNowWithMs(char* buf, size_t bufLen, struct tm* tmOut, int* msOut) {
  struct timeval tv;
  gettimeofday(&tv, NULL);
  struct tm tmNow;
  localtime_r(&tv.tv_sec, &tmNow);
  int ms = tv.tv_usec / 1000;
  snprintf(buf, bufLen, "%02d:%02d:%02d.%03d", tmNow.tm_hour, tmNow.tm_min, tmNow.tm_sec, ms);
  if (tmOut) *tmOut = tmNow;
  if (msOut) *msOut = ms;
}

// ---------- Alarm scheduling ----------

// Current wall clock as epoch microseconds. gettimeofday() is backed by the
// high-resolution system timer, so this is microsecond-accurate.
static inline int64_t epochNowUs() {
  struct timeval tv;
  gettimeofday(&tv, NULL);
  return (int64_t)tv.tv_sec * 1000000LL + tv.tv_usec;
}

// Epoch-microsecond instant of the next occurrence of `a`. mktime() uses the
// timezone that configTime(utcOffsetMinutes*60,...) installed, so building the
// target from the current local day and overriding H:M:S yields the correct
// UTC instant. If that instant is already (just) past, roll to tomorrow.
int64_t nextAlarmEpochUs(const Alarm& a) {
  struct timeval tv;
  gettimeofday(&tv, NULL);
  int64_t nowUs = (int64_t)tv.tv_sec * 1000000LL + tv.tv_usec;

  struct tm t;
  localtime_r(&tv.tv_sec, &t);
  t.tm_hour = a.hour;
  t.tm_min = a.minute;
  t.tm_sec = a.second;
  t.tm_isdst = -1;
  time_t targetSec = mktime(&t);
  int64_t targetUs = (int64_t)targetSec * 1000000LL + (int64_t)a.ms * 1000LL;

  // 1s grace: an alarm that just passed is treated as "today, already gone".
  if (targetUs <= nowUs - 1000000LL) targetUs += 86400LL * 1000000LL;
  return targetUs;
}

// Emits one action: an Enter key press or a left mouse click, per useEnter.
static inline void fireOne() {
  if (useEnter) {
    Keyboard.write(KEY_RETURN);
  } else {
    Mouse.click(MOUSE_LEFT);
  }
}

// Fires the burst with microsecond-accurate spacing (busy-wait, no scheduler
// yield) so the inter-click gaps are exact. The first action is what aligns
// across devices; it happens the instant this is called.
void fireClickBurstPrecise(uint16_t count, uint16_t delayMs) {
  for (uint16_t i = 0; i < count; i++) {
    fireOne();
    if (i + 1 < count && delayMs > 0) {
      int64_t until = epochNowUs() + (int64_t)delayMs * 1000LL;
      while (epochNowUs() < until) { /* spin for exact spacing */ }
    }
  }
}

// Dedicated firing task, pinned to Core 1 (the app CPU; the WiFi/LWIP stack
// runs on Core 0). It sleeps until just before the target, then busy-waits the
// final ALARM_SPIN_US so no MQTT/WiFi/LED work in loop() can delay the click.
void alarmTask(void*) {
  for (;;) {
    Alarm a;
    bool synced;
    portENTER_CRITICAL(&alarmMux);
    a = alarmCfg;
    synced = ntpSynced;
    portEXIT_CRITICAL(&alarmMux);

    if (!synced || !a.enabled) { vTaskDelay(pdMS_TO_TICKS(50)); continue; }

    int64_t target = nextAlarmEpochUs(a);
    if (firedTargetUs == target) { vTaskDelay(pdMS_TO_TICKS(50)); continue; }

    int64_t delta = target - epochNowUs();
    if (delta > ALARM_SPIN_US) {
      // Coarse sleep, capped so we periodically re-read config and re-check the
      // clock (a fresh time-sync can shift the target by a few ms).
      int64_t sleepMs = (delta - ALARM_SPIN_US) / 1000;
      if (sleepMs > 200) sleepMs = 200;
      vTaskDelay(pdMS_TO_TICKS(sleepMs));
      continue;
    }

    // Final precision window: busy-wait (this high-prio task owns Core 1 here).
    while (epochNowUs() < target) { /* spin */ }
    fireClickBurstPrecise(clickCount, clickDelayMs);
    firedTargetUs = target;
    pendingEventUs = target; // hand off to loop() to publish (MQTT isn't thread-safe)
  }
}

// ---------- Network-delay-compensated clock sync (Cristian's algorithm) ----------
// The device times a round trip to the app and sets its clock to pcTime + RTT/2,
// keeping the lowest-RTT sample of a short burst. This removes the one-way
// network delay that a blind time push would otherwise bake into the clock.

void startSyncBurst() {
  syncBurstRemaining = SYNC_BURST_COUNT;
  syncBurstBestRtt = 0;
  lastSyncStep = 0; // 0 => send the first request on the next maybeTimeSync()
}

void sendTimeReqStep() {
  syncSeq++;
  syncReqSentUs = epochNowUs();
  char buf[32];
  snprintf(buf, sizeof(buf), "{\"seq\":%u}", (unsigned)syncSeq);
  mqttClient.publish(topicTimeReq.c_str(), buf);
  syncBurstRemaining--;
  lastSyncStep = millis();
}

// Drives an in-progress burst and starts periodic/forced bursts. Called from
// loop() while MQTT is connected.
void maybeTimeSync() {
  unsigned long now = millis();
  if (syncBurstRemaining > 0) {
    if (lastSyncStep == 0 || now - lastSyncStep >= SYNC_STEP_MS) sendTimeReqStep();
    return;
  }
  if (forceSyncBurst) { forceSyncBurst = false; startSyncBurst(); return; }
  if (now - lastPeriodicSync >= PERIODIC_SYNC_MS) {
    lastPeriodicSync = now;
    startSyncBurst();
  }
}

void handleTimeResp(byte* payload, unsigned int length) {
  JsonDocument doc;
  if (deserializeJson(doc, payload, length) != DeserializationError::Ok) return;
  if (!doc["seq"].is<uint32_t>() || !doc["pcMs"].is<int64_t>()) return;
  if ((uint32_t)doc["seq"] != syncSeq) return; // stale / out-of-order reply

  int64_t t1 = epochNowUs();
  int64_t rtt = t1 - syncReqSentUs;
  if (rtt <= 0) return;
  // Keep only the lowest-latency sample of this burst (least jitter, best guess
  // that the one-way delay is a clean RTT/2).
  if (syncBurstBestRtt != 0 && rtt >= syncBurstBestRtt) return;
  syncBurstBestRtt = rtt;
  lastAppliedRttUs = rtt;

  int64_t pcNowUs = (int64_t)doc["pcMs"] * 1000LL + rtt / 2; // + estimated one-way delay
  struct timeval tv;
  tv.tv_sec = (time_t)(pcNowUs / 1000000LL);
  tv.tv_usec = (suseconds_t)(pcNowUs % 1000000LL);
  settimeofday(&tv, nullptr);
  ntpSynced = true;
  lastSyncEpoch = tv.tv_sec;
}

// True in the final moments before the alarm, when loop() should stop talking
// to the broker so nothing competes with the firing task.
bool inFireQuietWindow() {
  Alarm a;
  bool synced;
  portENTER_CRITICAL(&alarmMux);
  a = alarmCfg;
  synced = ntpSynced;
  portEXIT_CRITICAL(&alarmMux);
  if (!synced || !a.enabled) return false;
  int64_t delta = nextAlarmEpochUs(a) - epochNowUs();
  return delta > 0 && delta <= FIRE_QUIET_US;
}

// True when the alarm is close enough that the loop must not block on long
// WiFi connection attempts (tryWiFi blocks up to 15s per network).
bool alarmImminent() {
  if (!ntpSynced || !alarmCfg.enabled) return false;
  struct tm tmNow;
  char buf[16];
  formatNowWithMs(buf, sizeof(buf), &tmNow, nullptr);
  long nowSec = tmNow.tm_hour * 3600L + tmNow.tm_min * 60L + tmNow.tm_sec;
  long alarmSec = alarmCfg.hour * 3600L + alarmCfg.minute * 60L + alarmCfg.second;
  long until = alarmSec - nowSec;
  if (until < 0) until += 86400;
  return until <= 120;
}

// ---------- MQTT ----------

void publishEvent(const char* firedAt) {
  if (!mqttClient.connected()) return;
  JsonDocument doc;
  doc["firedAt"] = firedAt;
  doc["clickCount"] = clickCount;
  doc["clickDelayMs"] = clickDelayMs;
  String out;
  serializeJson(doc, out);
  mqttClient.publish(topicEvent.c_str(), out.c_str());
}

void maybePublishStatus() {
  unsigned long now = millis();
  if (now - lastStatusPublish < 3000) return;
  lastStatusPublish = now;
  if (!mqttClient.connected()) return;

  char nowBuf[16];
  formatNowWithMs(nowBuf, sizeof(nowBuf), nullptr, nullptr);

  // Millisecond-precision epoch so the app can compute a clock offset against
  // the PC and display a live device clock between status messages.
  struct timeval tvNow;
  gettimeofday(&tvNow, nullptr);

  JsonDocument doc;
  doc["connected"] = true;
  doc["ip"] = WiFi.localIP().toString();
  doc["ntpSynced"] = ntpSynced;
  doc["currentTime"] = nowBuf;
  doc["epochMs"] = (int64_t)tvNow.tv_sec * 1000LL + tvNow.tv_usec / 1000;
  doc["ssid"] = WiFi.SSID();
  doc["lastSyncEpoch"] = (long)lastSyncEpoch;
  doc["syncRttMs"] = (long)(lastAppliedRttUs / 1000);
  doc["freeHeap"] = ESP.getFreeHeap();
  doc["utcOffsetMinutes"] = utcOffsetMinutes;
  doc["alarmEnabled"] = alarmCfg.enabled;
  doc["clickCount"] = clickCount;
  doc["clickDelayMs"] = clickDelayMs;
  doc["useEnter"] = useEnter;

  String out;
  serializeJson(doc, out);
  mqttClient.publish(topicStatus.c_str(), out.c_str());
}

void onMqttMessage(char* topic, byte* payload, unsigned int length) {
  String t = String(topic);
  if (t == topicConfigSet) {
    JsonDocument doc;
    DeserializationError err = deserializeJson(doc, payload, length);
    if (err) {
      Serial.println("Bad config JSON received, ignoring.");
      return;
    }
    int newOffset = doc["utcOffsetMinutes"] | utcOffsetMinutes;

    clickCount = doc["clickCount"] | DEFAULT_CLICK_COUNT;
    clickDelayMs = doc["clickDelayMs"] | DEFAULT_CLICK_DELAY_MS;
    useEnter = doc["useEnter"] | false;
    if (clickCount < 1) clickCount = 1;
    if (clickCount > MAX_CLICK_COUNT) clickCount = MAX_CLICK_COUNT;
    if (clickDelayMs > MAX_CLICK_DELAY_MS) clickDelayMs = MAX_CLICK_DELAY_MS;

    JsonObject a = doc["alarm"].as<JsonObject>();
    // Publish the alarm + offset to the firing task atomically. (The offset
    // feeds mktime() via the timezone, which applyTimeConfig() re-installs below.)
    portENTER_CRITICAL(&alarmMux);
    utcOffsetMinutes = newOffset;
    if (!a.isNull()) {
      alarmCfg.hour = a["hour"] | 0;
      alarmCfg.minute = a["minute"] | 0;
      alarmCfg.second = a["second"] | 0;
      alarmCfg.ms = a["ms"] | 0;
      alarmCfg.enabled = a["enabled"] | false;
    }
    portEXIT_CRITICAL(&alarmMux);
    if (!a.isNull()) {
      firedTargetUs = 0;      // let the new time fire today if it hasn't passed
      forceSyncBurst = true;  // tighten the clock before the (maybe imminent) alarm
    }

    // Priority WiFi pushed from the app. An empty ssid clears it (default
    // "Clicker" network only). Applied via a delayed reconnect so the MQTT
    // exchange finishes first.
    if (doc["wifiSsid"].is<const char*>()) {
      String newSsid = doc["wifiSsid"].as<const char*>();
      String newPass = doc["wifiPassword"].is<const char*>() ? String(doc["wifiPassword"].as<const char*>()) : String("");
      if (newSsid != userWifiSsid || newPass != userWifiPass) {
        userWifiSsid = newSsid;
        userWifiPass = newPass;
        wifiReconnectAt = millis() + 3000;
        Serial.printf("Priority WiFi updated: \"%s\"%s\n",
                      userWifiSsid.c_str(), userWifiSsid.length() ? "" : " (cleared)");
      }
    }

    saveConfig();
    applyTimeConfig();
    Serial.printf("Config updated: utcOffsetMinutes=%d, alarm %02d:%02d:%02d.%03d enabled=%d, %u click(s) %ums apart\n",
                  utcOffsetMinutes, alarmCfg.hour, alarmCfg.minute, alarmCfg.second, alarmCfg.ms,
                  alarmCfg.enabled, clickCount, clickDelayMs);
    triggerLedAck(); // 3 blinks: command accepted from the server
  } else if (t == topicSync) {
    // The app sends {"epochMs": <PC time>} — set the clock to the PC's time
    // directly. A payload without epochMs falls back to an NTP resync.
    JsonDocument doc;
    if (deserializeJson(doc, payload, length) == DeserializationError::Ok &&
        doc["epochMs"].is<int64_t>()) {
      int64_t epochMs = doc["epochMs"];
      struct timeval tv;
      tv.tv_sec = (time_t)(epochMs / 1000);
      tv.tv_usec = (suseconds_t)((epochMs % 1000) * 1000);
      settimeofday(&tv, nullptr);
      ntpSynced = true;
      lastSyncEpoch = tv.tv_sec;
      // Coarse set (one-way, uncompensated). Immediately follow with an RTT-
      // compensated burst so the manual Sync button also lands accurately.
      forceSyncBurst = true;
      Serial.printf("Clock set from PC: epochMs=%lld\n", (long long)epochMs);
    } else {
      Serial.println("Forcing NTP resync...");
      // Don't clear ntpSynced here — the clock we already have stays valid
      // while a fresh sync is in flight, so the status shouldn't flash "no".
      applyTimeConfig();
    }
  } else if (t == topicTimeResp) {
    handleTimeResp(payload, length);
  }
}

void mqttReconnect() {
  if (mqttClient.connected()) return;
  unsigned long now = millis();
  if (now - lastMqttAttempt < 5000) return;
  lastMqttAttempt = now;

  if (!mdnsStarted && deviceId.length() > 0) {
    mdnsStarted = MDNS.begin(("clicker-" + deviceId).c_str());
  }

  // Pick the current broker candidate (see BROKER_SERVICE comment).
  String brokerShown;
  IPAddress brokerIp;
  uint16_t brokerPort = BROKER_PORT;
  if (brokerCandidate == 0) {
    // Browse the LAN for apps advertising "_clicker-mqtt._tcp". Several desktop
    // apps may run on one network, so connect only to the one that CLAIMS this
    // device in its "devices" TXT list (comma-separated IDs). This keeps device
    // ownership disjoint between apps.
    int n = MDNS.queryService(BROKER_SERVICE, "tcp");
    if (n <= 0) {
      Serial.println("DNS-SD: no _clicker-mqtt._tcp service found, trying gateway.");
      brokerCandidate = 1;
      return;
    }
    int chosen = -1;
    for (int i = 0; i < n; i++) {
      if (!MDNS.hasTxt(i, "devices")) continue;
      // Wrap both sides in commas so we match whole IDs, not substrings.
      String list = "," + MDNS.txt(i, "devices") + ",";
      if (list.indexOf("," + deviceId + ",") >= 0) {
        chosen = i;
        break;
      }
    }
    if (chosen < 0) {
      // Found app(s), but none owns this device: wait rather than leak onto
      // another app's broker. Retry discovery next cycle (do NOT use gateway).
      Serial.printf("DNS-SD: %d app(s) found, none claims %s; waiting.\n", n, deviceId.c_str());
      return;
    }
    brokerIp = MDNS.address(chosen);
    brokerPort = MDNS.port(chosen);
    brokerShown = "service " + brokerIp.toString() + " (" + MDNS.txt(chosen, "id") + ")";
  } else {
    brokerIp = WiFi.gatewayIP();
    brokerShown = "gateway " + brokerIp.toString();
  }
  mqttClient.setServer(brokerIp, brokerPort);

  String clientId = "esp32-clicker-" + deviceId;
  Serial.printf("Connecting to MQTT broker %s:%d as %s...\n", brokerShown.c_str(), brokerPort, clientId.c_str());
  if (mqttClient.connect(clientId.c_str())) {
    Serial.println("MQTT connected.");
    mqttClient.subscribe(topicConfigSet.c_str());
    mqttClient.subscribe(topicSync.c_str());
    mqttClient.subscribe(topicTimeResp.c_str());
    mqttClient.publish(topicConfigRequest.c_str(), "1");
    forceSyncBurst = true; // tighten the clock right after (re)connecting
  } else {
    Serial.printf("MQTT connect failed, rc=%d\n", mqttClient.state());
    brokerCandidate = (brokerCandidate + 1) % 2; // try the next candidate next time
  }
}

// ---------- WiFi / board test helpers ----------

void printChipInfo() {
  Serial.println("\n===== ESP32-S3 Chip Info =====");
  Serial.printf("Chip model:      %s\n", ESP.getChipModel());
  Serial.printf("Chip revision:   %d\n", ESP.getChipRevision());
  Serial.printf("CPU cores:       %d\n", ESP.getChipCores());
  Serial.printf("CPU freq:        %d MHz\n", ESP.getCpuFreqMHz());
  Serial.printf("Flash size:      %d MB\n", ESP.getFlashChipSize() / (1024 * 1024));
  Serial.printf("Free heap:       %d bytes\n", ESP.getFreeHeap());
  Serial.printf("SDK version:     %s\n", ESP.getSdkVersion());
  Serial.println("===============================\n");
}

bool tryWiFi(const char* ssid, const char* pass, unsigned long timeoutMs) {
  Serial.printf("Connecting to \"%s\"...\n", ssid);
  WiFi.disconnect(true);
  delay(100);
  WiFi.begin(ssid, pass);

  unsigned long start = millis();
  while (WiFi.status() != WL_CONNECTED && millis() - start < timeoutMs) {
    delay(300);
    Serial.print(".");
  }
  Serial.println();
  return WiFi.status() == WL_CONNECTED;
}

void connectWiFi() {
  WiFi.mode(WIFI_STA);
  // Disable Wi-Fi modem power-save: it parks the radio between DTIM beacons,
  // adding tens-to-hundreds of ms of latency/jitter that would corrupt both the
  // RTT clock sync and the timeliness of pushed commands. We want low, steady
  // latency far more than the few mA it saves.
  WiFi.setSleep(false);

  // The network pushed from the app has priority; the built-in "Clicker"
  // hotspot is the permanent fallback for adoption and recovery.
  bool ok = false;
  if (userWifiSsid.length() > 0) {
    ok = tryWiFi(userWifiSsid.c_str(), userWifiPass.c_str(), 15000);
    if (!ok) {
      Serial.printf("Could not reach \"%s\", falling back to \"%s\".\n",
                    userWifiSsid.c_str(), DEFAULT_WIFI_SSID);
    }
  }
  if (!ok) {
    ok = tryWiFi(DEFAULT_WIFI_SSID, DEFAULT_WIFI_PASSWORD, 15000);
  }

  if (ok) {
    Serial.printf("Connected to \"%s\"! IP address: %s, RSSI: %d dBm\n\n",
                  WiFi.SSID().c_str(), WiFi.localIP().toString().c_str(), WiFi.RSSI());
  } else {
    Serial.println("No WiFi network reachable.\n");
  }
  // The status LED (updateStatusLed in loop) reflects the new state on its own.
}

// ---------- Status LED ----------

// Pushes a color only when it changed, so we don't spam the WS2812 every loop.
void setLed(uint32_t color) {
  if (color == lastLedColor) return;
  lastLedColor = color;
  pixel.setPixelColor(0, color);
  pixel.show();
}

// Request the 3-blink "command accepted" acknowledgement (6 half-steps).
void triggerLedAck() {
  ledAckSteps = 6;
  ledAckLast = 0; // fire the first step immediately
}

// Drives the status LED from the current connection state:
//   Wi-Fi down .................. solid red
//   fallback hotspot, no MQTT ... blue blinking
//   managed network, no MQTT .... green blinking
//   MQTT connected .............. solid (blinking stops), network color
//   command accepted ............ 3 quick white blinks, then back to the above
void updateStatusLed() {
  unsigned long now = millis();

  // Acknowledgement flash overrides everything until it finishes.
  if (ledAckSteps > 0) {
    if (ledAckLast == 0 || now - ledAckLast >= 110) {
      ledAckLast = now;
      ledAckSteps--;
      setLed((ledAckSteps % 2 == 1) ? LED_WHITE : 0x000000);
      if (ledAckSteps == 0) lastLedColor = 0xFFFFFFFF; // force a repaint of the base state
    }
    return;
  }

  if (WiFi.status() != WL_CONNECTED) {
    setLed(LED_RED);
    return;
  }

  bool managed = (userWifiSsid.length() > 0 && WiFi.SSID() == userWifiSsid);
  uint32_t netColor = managed ? LED_GREEN : LED_BLUE;

  if (mqttClient.connected()) {
    setLed(netColor); // steady: fully operational
    return;
  }

  // Wi-Fi up but broker not reached yet: blink the network color.
  if (now - lastBlink >= 500) {
    lastBlink = now;
    ledOn = !ledOn;
    setLed(ledOn ? netColor : 0x000000);
  }
}

// ---------- Setup / loop ----------

void setup() {
  Serial.begin(115200);
  Mouse.begin();
  Keyboard.begin();
  USB.begin();
  delay(2000); // give USB CDC time to enumerate

  Serial.println("\n\nESP32-S3 Scheduled Clicker Booting...");

  pinMode(BOOT_BTN, INPUT_PULLUP);

  pixel.begin();
  pixel.setBrightness(40);
  setLed(LED_RED); // disconnected until Wi-Fi comes up

  loadConfig();
  printChipInfo();
  connectWiFi();

  // Identity and MQTT setup no longer depend on the first connection
  // succeeding — loop() keeps retrying WiFi and the broker.
  initDeviceIdentity();
  applyTimeConfig();
  mqttClient.setBufferSize(2048);
  mqttClient.setCallback(onMqttMessage);

  // Dedicated firing task on Core 1 (Arduino loop's core), at a priority above
  // loopTask so it preempts all the networking/LED work during its brief
  // busy-wait. The WiFi/LWIP stack lives on Core 0, so it can't jitter the fire.
  xTaskCreatePinnedToCore(alarmTask, "alarmTask", 4096, nullptr, 10, &alarmTaskHandle, 1);

  Serial.printf("Loaded from flash: alarm %02d:%02d:%02d.%03d enabled=%d, %u click(s) %ums apart, utcOffsetMinutes=%d\n",
                alarmCfg.hour, alarmCfg.minute, alarmCfg.second, alarmCfg.ms, alarmCfg.enabled,
                clickCount, clickDelayMs, utcOffsetMinutes);
  Serial.println("Setup complete. Press the external button (GPIO13) to cycle LED colors and click the mouse.\n");
}

void loop() {
  unsigned long now = millis();

  // The alarm is fired by the dedicated Core-1 task; here we just publish the
  // event it hands back (MQTT/PubSubClient isn't safe to call from that task).
  if (pendingEventUs != 0) {
    pendingEventUs = 0;
    char firedBuf[16];
    formatNowWithMs(firedBuf, sizeof(firedBuf), nullptr, nullptr);
    Serial.printf("Alarm fired at %s - %u click(s), %ums apart\n", firedBuf, clickCount, clickDelayMs);
    if (mqttClient.connected()) publishEvent(firedBuf);
  }

  // Apply WiFi settings pushed from the app (delayed so the MQTT exchange
  // that carried them finishes first).
  if (wifiReconnectAt != 0 && now >= wifiReconnectAt) {
    wifiReconnectAt = 0;
    Serial.println("Applying new WiFi settings...");
    mqttClient.disconnect();
    connectWiFi();
  }

  // If WiFi dropped or never came up, retry both networks periodically —
  // but never right before an alarm, since connectWiFi() blocks.
  if (WiFi.status() != WL_CONNECTED && now - lastWifiRetry >= 60000 && !alarmImminent()) {
    lastWifiRetry = now;
    connectWiFi();
  }

  // Skip all broker traffic in the final window before the alarm so nothing
  // competes with the dedicated firing task for a fast, precise click.
  if (WiFi.status() == WL_CONNECTED && !inFireQuietWindow()) {
    mqttReconnect();
    mqttClient.loop();
    maybeTimeSync();
    maybePublishStatus();
  }

  // Status LED reflects Wi-Fi / broker state (see updateStatusLed).
  updateStatusLed();

  // Poll external button (GPIO13) every 20ms with simple debounce: manual click.
  if (now - lastBtnCheck >= 20) {
    lastBtnCheck = now;
    bool btnState = digitalRead(BOOT_BTN);
    if (btnState == LOW && lastBtnState == HIGH) {
      Serial.printf("Button pressed -> sending %s\n", useEnter ? "Enter key" : "mouse click");
      fireOne();
      triggerLedAck();
    }
    lastBtnState = btnState;
  }
}
