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
#include <USB.h>
#include <USBHIDMouse.h>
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

const char* WIFI_SSID     = "TP-Link_88EA";
const char* WIFI_PASSWORD = "80333401";

const char* BROKER_HOST = "192.168.0.101";  // <-- your PC's LAN IP (run `ipconfig` if it changes)
const uint16_t BROKER_PORT = 1883;

// Device ID is derived from this chip's MAC address at boot (see setup()),
// so multiple boards can share the same broker without any per-device edits.
String deviceId;
String topicConfigSet;
String topicConfigRequest;
String topicStatus;
String topicEvent;
String topicSync;

void initDeviceIdentity() {
  String mac = WiFi.macAddress();
  mac.replace(":", "");
  deviceId = mac.substring(6); // last 3 bytes (6 hex chars) is enough to be unique among your own boards
  topicConfigSet     = "clicker/" + deviceId + "/config/set";
  topicConfigRequest = "clicker/" + deviceId + "/config/request";
  topicStatus        = "clicker/" + deviceId + "/status";
  topicEvent         = "clicker/" + deviceId + "/event";
  topicSync          = "clicker/" + deviceId + "/sync";
  Serial.printf("Device ID: %s\n", deviceId.c_str());
}

USBHIDMouse Mouse;
Adafruit_NeoPixel pixel(LED_COUNT, LED_PIN, NEO_GRB + NEO_KHZ800);
WiFiClient wifiClient;
PubSubClient mqttClient(wifiClient);
Preferences prefs;

// One alarm per device: at this moment the board sends `clickCount` clicks,
// spaced `clickDelayMs` apart.
struct Alarm {
  bool enabled;
  uint8_t hour;
  uint8_t minute;
  uint8_t second;
  uint16_t ms;
};

Alarm alarmCfg = {false, 0, 0, 0, 0};
int lastFiredDay = -1;
uint16_t clickCount = DEFAULT_CLICK_COUNT;
uint16_t clickDelayMs = DEFAULT_CLICK_DELAY_MS;
int utcOffsetMinutes = 0;

volatile bool ntpSynced = false;
time_t lastSyncEpoch = 0;

int colorIndex = 0;
uint32_t colors[] = {
  0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0x00FFFF, 0xFF00FF, 0xFFFFFF
};
const int numColors = sizeof(colors) / sizeof(colors[0]);

unsigned long lastBlink = 0;
bool ledOn = true;
unsigned long lastBtnCheck = 0;
bool lastBtnState = HIGH;
bool wifiConnectedSolidBlue = false;
unsigned long lastMqttAttempt = 0;
unsigned long lastStatusPublish = 0;

// ---------- Config persistence ----------

void loadConfig() {
  prefs.begin("clicker", true);
  utcOffsetMinutes = prefs.getInt("utcoff", 0);
  clickCount = prefs.getUShort("clicks", DEFAULT_CLICK_COUNT);
  clickDelayMs = prefs.getUShort("clickdelay", DEFAULT_CLICK_DELAY_MS);
  prefs.getBytes("alarm", &alarmCfg, sizeof(alarmCfg));
  prefs.end();
  lastFiredDay = -1;
}

void saveConfig() {
  prefs.begin("clicker", false);
  prefs.putInt("utcoff", utcOffsetMinutes);
  prefs.putUShort("clicks", clickCount);
  prefs.putUShort("clickdelay", clickDelayMs);
  prefs.putBytes("alarm", &alarmCfg, sizeof(alarmCfg));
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

// Sends the configured burst of clicks. Blocks for
// (clickCount - 1) * clickDelayMs, which is tiny by design (default 30ms).
void fireClickBurst() {
  for (uint16_t i = 0; i < clickCount; i++) {
    Mouse.click(MOUSE_LEFT);
    if (i + 1 < clickCount && clickDelayMs > 0) {
      delay(clickDelayMs);
    }
  }
}

void checkAlarm() {
  if (!ntpSynced) return;
  if (!alarmCfg.enabled) return;

  struct tm tmNow;
  int nowMs;
  char nowBuf[16];
  formatNowWithMs(nowBuf, sizeof(nowBuf), &tmNow, &nowMs);

  if (lastFiredDay == tmNow.tm_yday) return;

  if (tmNow.tm_hour == alarmCfg.hour &&
      tmNow.tm_min == alarmCfg.minute &&
      tmNow.tm_sec == alarmCfg.second &&
      nowMs >= alarmCfg.ms) {
    lastFiredDay = tmNow.tm_yday;
    fireClickBurst();
    Serial.printf("Alarm fired at %s (target %02d:%02d:%02d.%03d) - %u click(s), %ums apart\n",
                  nowBuf, alarmCfg.hour, alarmCfg.minute, alarmCfg.second, alarmCfg.ms,
                  clickCount, clickDelayMs);
    publishEvent(nowBuf);
  }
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

  JsonDocument doc;
  doc["connected"] = true;
  doc["ip"] = WiFi.localIP().toString();
  doc["ntpSynced"] = ntpSynced;
  doc["currentTime"] = nowBuf;
  doc["lastSyncEpoch"] = (long)lastSyncEpoch;
  doc["freeHeap"] = ESP.getFreeHeap();
  doc["utcOffsetMinutes"] = utcOffsetMinutes;
  doc["alarmEnabled"] = alarmCfg.enabled;
  doc["clickCount"] = clickCount;
  doc["clickDelayMs"] = clickDelayMs;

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
    utcOffsetMinutes = doc["utcOffsetMinutes"] | utcOffsetMinutes;

    clickCount = doc["clickCount"] | DEFAULT_CLICK_COUNT;
    clickDelayMs = doc["clickDelayMs"] | DEFAULT_CLICK_DELAY_MS;
    if (clickCount < 1) clickCount = 1;
    if (clickCount > MAX_CLICK_COUNT) clickCount = MAX_CLICK_COUNT;
    if (clickDelayMs > MAX_CLICK_DELAY_MS) clickDelayMs = MAX_CLICK_DELAY_MS;

    JsonObject a = doc["alarm"].as<JsonObject>();
    if (!a.isNull()) {
      alarmCfg.hour = a["hour"] | 0;
      alarmCfg.minute = a["minute"] | 0;
      alarmCfg.second = a["second"] | 0;
      alarmCfg.ms = a["ms"] | 0;
      alarmCfg.enabled = a["enabled"] | false;
      lastFiredDay = -1; // let the new time fire today if it hasn't passed
    }

    saveConfig();
    applyTimeConfig();
    Serial.printf("Config updated: utcOffsetMinutes=%d, alarm %02d:%02d:%02d.%03d enabled=%d, %u click(s) %ums apart\n",
                  utcOffsetMinutes, alarmCfg.hour, alarmCfg.minute, alarmCfg.second, alarmCfg.ms,
                  alarmCfg.enabled, clickCount, clickDelayMs);
  } else if (t == topicSync) {
    Serial.println("Forcing NTP resync...");
    // Don't clear ntpSynced here — the clock we already have stays valid
    // while a fresh sync is in flight, so the status shouldn't flash "no".
    applyTimeConfig();
  }
}

void mqttReconnect() {
  if (mqttClient.connected()) return;
  unsigned long now = millis();
  if (now - lastMqttAttempt < 5000) return;
  lastMqttAttempt = now;

  String clientId = "esp32-clicker-" + deviceId;
  Serial.printf("Connecting to MQTT broker %s:%d as %s...\n", BROKER_HOST, BROKER_PORT, clientId.c_str());
  if (mqttClient.connect(clientId.c_str())) {
    Serial.println("MQTT connected.");
    mqttClient.subscribe(topicConfigSet.c_str());
    mqttClient.subscribe(topicSync.c_str());
    mqttClient.publish(topicConfigRequest.c_str(), "1");
  } else {
    Serial.printf("MQTT connect failed, rc=%d\n", mqttClient.state());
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

void connectWiFi() {
  Serial.printf("Connecting to \"%s\"...\n", WIFI_SSID);
  WiFi.mode(WIFI_STA);
  WiFi.begin(WIFI_SSID, WIFI_PASSWORD);

  unsigned long start = millis();
  while (WiFi.status() != WL_CONNECTED && millis() - start < 15000) {
    delay(300);
    Serial.print(".");
  }
  Serial.println();

  if (WiFi.status() == WL_CONNECTED) {
    Serial.printf("Connected! IP address: %s, RSSI: %d dBm\n\n",
                  WiFi.localIP().toString().c_str(), WiFi.RSSI());
    pixel.setPixelColor(0, 0x0000FF); // solid blue = WiFi connected
    pixel.show();
    wifiConnectedSolidBlue = true;
  } else {
    Serial.println("Failed to connect within 15s.\n");
  }
}

// ---------- Setup / loop ----------

void setup() {
  Serial.begin(115200);
  Mouse.begin();
  USB.begin();
  delay(2000); // give USB CDC time to enumerate

  Serial.println("\n\nESP32-S3 Scheduled Clicker Booting...");

  pinMode(BOOT_BTN, INPUT_PULLUP);

  pixel.begin();
  pixel.setBrightness(40);
  pixel.setPixelColor(0, colors[colorIndex]);
  pixel.show();

  loadConfig();
  printChipInfo();
  connectWiFi();

  if (WiFi.status() == WL_CONNECTED) {
    initDeviceIdentity();
    applyTimeConfig();
    mqttClient.setBufferSize(2048);
    mqttClient.setServer(BROKER_HOST, BROKER_PORT);
    mqttClient.setCallback(onMqttMessage);
  }

  Serial.printf("Loaded from flash: alarm %02d:%02d:%02d.%03d enabled=%d, %u click(s) %ums apart, utcOffsetMinutes=%d\n",
                alarmCfg.hour, alarmCfg.minute, alarmCfg.second, alarmCfg.ms, alarmCfg.enabled,
                clickCount, clickDelayMs, utcOffsetMinutes);
  Serial.println("Setup complete. Press the external button (GPIO13) to cycle LED colors and click the mouse.\n");
}

void loop() {
  unsigned long now = millis();

  // Highest priority: fire any due alarms with millisecond precision
  checkAlarm();

  if (WiFi.status() == WL_CONNECTED) {
    mqttReconnect();
    mqttClient.loop();
    maybePublishStatus();
  }

  // Blink the LED every 500ms (unless holding solid blue for WiFi connected)
  if (!wifiConnectedSolidBlue && now - lastBlink >= 500) {
    lastBlink = now;
    ledOn = !ledOn;
    pixel.setPixelColor(0, ledOn ? colors[colorIndex] : 0x000000);
    pixel.show();
  }

  // Poll external button (GPIO13) every 20ms with simple debounce
  if (now - lastBtnCheck >= 20) {
    lastBtnCheck = now;
    bool btnState = digitalRead(BOOT_BTN);
    if (btnState == LOW && lastBtnState == HIGH) {
      colorIndex = (colorIndex + 1) % numColors;
      Serial.printf("Button pressed -> color index %d (0x%06X), sending mouse click\n", colorIndex, colors[colorIndex]);
      Mouse.click(MOUSE_LEFT);
    }
    lastBtnState = btnState;
  }
}
