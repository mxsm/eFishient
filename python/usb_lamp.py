"""Forward eFishient's local desktop state to a paired Pico over USB CDC."""

import argparse
import json
import sys
import time
from http.client import HTTPException
from urllib.request import ProxyHandler, build_opener


STATE_URL = "http://127.0.0.1:8765/api/state"
STATES = ("stopped", "attention", "waiting", "working", "offline")
LOCAL_HTTP = build_opener(ProxyHandler({}))


def read_state():
    try:
        with LOCAL_HTTP.open(STATE_URL, timeout=0.8) as response:
            payload = json.load(response)
        if isinstance(payload, dict) and payload.get("state") in STATES:
            return payload["state"]
    except (OSError, ValueError, HTTPException):
        pass
    return "offline"


def exchange(port, command, expected):
    port.write(command + b"\n")
    reply = port.read_until(b"\n", size=80)
    if reply not in (expected + b"\n", expected + b"\r\n"):
        raise OSError("设备未返回预期响应，请确认所选 COM 口和固件。")


def forward(port):
    port.reset_input_buffer()
    exchange(port, b"HELLO STACKLAMP/1", b"READY STACKLAMP/1")
    print(f"{port.port} 已连接。", flush=True)
    seq = 0
    while True:
        started = time.monotonic()
        state = read_state()
        seq = (seq % 999999) + 1
        exchange(port, f"SET {seq} {state}".encode("ascii"), f"ACK {seq}".encode("ascii"))
        time.sleep(max(0.0, 1.0 - (time.monotonic() - started)))


def main():
    parser = argparse.ArgumentParser(description="将 eFishient 本地状态转发到 USB 实体灯。")
    parser.add_argument("--port", required=True, help="灯具数据串口，例如 COM7")
    args = parser.parse_args()
    try:
        import serial
    except ImportError:
        parser.exit(2, "请先运行 python -m pip install pyserial 安装串口支持。\n")

    try:
        while True:
            try:
                with serial.Serial(args.port, 115200, timeout=0.8, write_timeout=0.8) as port:
                    forward(port)
            except (OSError, serial.SerialException) as error:
                print(f"{args.port} 连接中断，2 秒后重试。{error}", file=sys.stderr, flush=True)
                time.sleep(2)
    except KeyboardInterrupt:
        return


if __name__ == "__main__":
    main()
