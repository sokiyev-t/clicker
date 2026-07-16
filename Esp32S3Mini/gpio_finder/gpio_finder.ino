/*
  GPIO Finder — diagnostic sketch
  --------------------------------
  Watches a broad set of candidate GPIO pins (with INPUT_PULLUP) and prints
  over Serial the instant any of them is pulled LOW. Use this to empirically
  find which physical pin is really GPIO0 on your board, instead of trusting
  a pinout diagram that might be for the wrong board variant.

  Touch your GND jumper wire briefly to each candidate pin one at a time
  and watch the Serial Monitor (115200 baud) for "GPIO n went LOW".

  Board settings: same as the main test sketch (USB CDC On Boot: Enabled,
  USB Mode: Hardware CDC and JTAG) — kept simple/reliable for this test.

  Native USB pins (19, 20) and UART0 pins (43, 44) are intentionally excluded.
*/

const int candidatePins[] = {
  0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
  11, 12, 13, 14, 15, 16, 17, 18, 21,
  38, 39, 40, 41, 42, 45, 46, 47, 48
};
const int numPins = sizeof(candidatePins) / sizeof(candidatePins[0]);

bool lastState[sizeof(candidatePins) / sizeof(candidatePins[0])];
unsigned long lastCheck = 0;

void setup() {
  Serial.begin(115200);
  delay(2000);

  Serial.println("\n\nGPIO Finder booting...");
  for (int i = 0; i < numPins; i++) {
    pinMode(candidatePins[i], INPUT_PULLUP);
    lastState[i] = digitalRead(candidatePins[i]);
  }
  Serial.println("Watching pins:");
  for (int i = 0; i < numPins; i++) {
    Serial.printf("%d ", candidatePins[i]);
  }
  Serial.println("\nTouch your GND wire to each candidate pin and watch for a message.\n");
}

void loop() {
  unsigned long now = millis();
  if (now - lastCheck < 20) return;
  lastCheck = now;

  for (int i = 0; i < numPins; i++) {
    bool state = digitalRead(candidatePins[i]);
    if (state == LOW && lastState[i] == HIGH) {
      Serial.printf(">>> GPIO %d went LOW <<<\n", candidatePins[i]);
    }
    if (state == HIGH && lastState[i] == LOW) {
      Serial.printf("    GPIO %d released back to HIGH\n", candidatePins[i]);
    }
    lastState[i] = state;
  }
}
