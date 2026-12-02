#!/usr/bin/env python3
"""Tiny uinput pointer for interactive scroll checks: `uin.py wheel <+1|-1> <count> <delay_ms>` or `uin.py click`."""
import fcntl, os, struct, sys, time
EV_SYN, EV_KEY, EV_REL = 0, 1, 2
REL_X, REL_Y, REL_WHEEL = 0, 1, 8
BTN_LEFT = 0x110
SETUP = struct.Struct("HHHH80sI"); EVENT = struct.Struct("llHHi")
fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
fcntl.ioctl(fd, 0x40045564, EV_KEY); fcntl.ioctl(fd, 0x40045564, EV_REL)
fcntl.ioctl(fd, 0x40045565, BTN_LEFT)
for c in (REL_X, REL_Y, REL_WHEEL, 11): fcntl.ioctl(fd, 0x40045566, c)
fcntl.ioctl(fd, 0x405C5503, SETUP.pack(6, 0, 0, 0, b"crosshook-yan2464-pointer", 0))
fcntl.ioctl(fd, 0x5501, 0)
time.sleep(float(os.environ.get("UIN_WAIT","2.0")))
def ev(t, c, v): os.write(fd, EVENT.pack(0, 0, t, c, v) + EVENT.pack(0, 0, EV_SYN, 0, 0))
try:
    if sys.argv[1] == "wheel":
        d, n, ms = int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
        for _ in range(n):
            os.write(fd, EVENT.pack(0,0,EV_REL,REL_WHEEL,d)+EVENT.pack(0,0,EV_REL,11,120*d)+EVENT.pack(0,0,EV_SYN,0,0)); time.sleep(ms / 1000)
    elif sys.argv[1] == "click":
        ev(EV_KEY, BTN_LEFT, 1); time.sleep(0.05); ev(EV_KEY, BTN_LEFT, 0)
    time.sleep(float(os.environ.get("UIN_POST","0.3")))
finally:
    fcntl.ioctl(fd, 0x5502, 0); os.close(fd)
