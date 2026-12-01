import time

import board
import digitalio
import usb_cdc


TIMEOUT = 5.0
STATES = (b"stopped", b"attention", b"waiting", b"working", b"offline")


def output(pin):
    led = digitalio.DigitalInOut(pin)
    led.switch_to_output(value=False)
    return led


class Lamp:
    def __init__(self):
        red = output(board.GP2)
        self.colors = {
            b"stopped": red,
            b"attention": red,
            b"waiting": output(board.GP3),
            b"working": output(board.GP4),
        }
        self.lit = None
        self.reset()

    def reset(self):
        self.ready = False
        self.state = b"offline"
        self.changed_at = 0.0
        self.last_frame = 0.0
        self.show(None)

    def show(self, led):
        if self.lit is led:
            return
        if self.lit is not None:
            self.lit.value = False
        if led is not None:
            led.value = True
        self.lit = led

    def accept(self, line, now):
        if line == b"HELLO STACKLAMP/1":
            self.reset()
            self.ready = True
            self.last_frame = now
            return b"READY STACKLAMP/1\n"

        parts = line.split()
        if not self.ready or len(parts) != 3 or parts[0] != b"SET":
            return None
        seq, state = parts[1:]
        if state not in STATES or not (1 <= len(seq) <= 6):
            return None
        if any(digit < 48 or digit > 57 for digit in seq):
            return None

        if state != self.state:
            self.state = state
            self.changed_at = now
        self.last_frame = now
        self.refresh(now)
        return b"ACK " + seq + b"\n"

    def refresh(self, now):
        if self.ready and now - self.last_frame >= TIMEOUT:
            self.reset()
            return
        led = self.colors.get(self.state)
        if self.state == b"attention" and (now - self.changed_at) % 1.0 >= 0.5:
            led = None
        self.show(led)


def main():
    port = usb_cdc.data
    if port is None:
        raise RuntimeError("Enable usb_cdc.data in boot.py and reconnect USB.")
    port.timeout = 0
    port.write_timeout = 0.1
    lamp = Lamp()
    buffer = bytearray()
    overflow = False

    while True:
        try:
            if not port.connected:
                if lamp.ready or buffer or overflow:
                    lamp.reset()
                    buffer = bytearray()
                    overflow = False
            else:
                lamp.refresh(time.monotonic())
                # Bound work per loop so even a broken sender cannot starve the LEDs.
                available = min(port.in_waiting, 128)
                if available:
                    for char in port.read(available) or b"":
                        if char == 10:
                            if not overflow:
                                reply = lamp.accept(bytes(buffer).strip(), time.monotonic())
                                if reply is not None:
                                    port.write(reply)
                            buffer = bytearray()
                            overflow = False
                        elif len(buffer) < 64:
                            buffer.append(char)
                        else:
                            overflow = True
        except OSError:
            lamp.reset()
            buffer = bytearray()
            overflow = False
        time.sleep(0.02)


if __name__ == "__main__":
    main()
