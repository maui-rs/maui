"""A MAUI view in Python. Only the Python standard library is needed."""
import argparse
import ctypes as c
import struct
from concurrent.futures import ThreadPoolExecutor

READY, ACTIVATE, CLOSED = 2, 1, 13


class Event(c.Structure):
    _fields_ = [
        ("window", c.c_uint64), ("revision", c.c_uint64), ("request", c.c_uint64),
        ("kind", c.c_uint32), ("node", c.c_uint32),
        ("binding", c.c_uint32), ("reserved", c.c_uint32),
    ]


def load(path):
    lib = c.CDLL(path)
    lib.maui_window_create.restype = c.c_uint64
    lib.maui_window_create.argtypes = []
    lib.maui_window_run.argtypes = [c.c_uint64]
    lib.maui_window_destroy.argtypes = [c.c_uint64]
    lib.maui_submit.argtypes = [c.c_void_p, c.c_size_t]
    lib.maui_wait_event.argtypes = [c.c_uint64, c.POINTER(Event)]
    lib.maui_activate.argtypes = [c.c_uint64, c.c_uint32]
    return lib


def check(status):
    if status:
        raise RuntimeError(f"MAUI error {status}")


def bits(n):
    return struct.unpack("<I", struct.pack("<f", n))[0]


def update(lib, window, count):
    text = f"Clicks: {count}".encode("utf-8")
    data = bytearray(40)

    def op(code, node, a=0, b=0):
        data.extend(struct.pack("<HHIII", code, 0, node, a, b))

    if count == 0:
        op(1, 1, 1)  # column
        op(5, 1)
        op(1, 2, 3)  # button
        op(3, 1, 2)
        op(10, 2, bits(220))
        op(11, 2, bits(72))
        op(12, 2, 0x8ECFFFFF)
        op(30, 2, ACTIVATE, 7)
    op(20, 2, 0, len(text))
    struct.pack_into("<4sIQQQII", data, 0, b"MAUI", 1, window, count + 1,
                     count, (len(data) - 40) // 16, len(text))
    data.extend(text)
    check(lib.maui_submit((c.c_ubyte * len(data)).from_buffer(data), len(data)))


def consume(lib, window, smoke):
    event = Event()
    count = 0
    try:
        while True:
            status = lib.maui_wait_event(window, c.byref(event))
            if status == CLOSED:
                return
            check(status)
            if event.kind == READY and smoke:
                check(lib.maui_activate(window, 2))
            if event.kind == ACTIVATE and event.binding == 7:
                count += 1
                update(lib, window, count)
                if smoke:
                    print("MAUI ready, activation received, revision 2 committed", flush=True)
                    return
    finally:
        lib.maui_window_destroy(window)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("library")
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    lib = load(args.library)
    window = lib.maui_window_create()
    if not window:
        raise RuntimeError("Unable to create a MAUI window")
    update(lib, window, 0)
    with ThreadPoolExecutor(max_workers=1) as workers:
        events = workers.submit(consume, lib, window, args.smoke)
        try:
            check(lib.maui_window_run(window))
        except BaseException:
            lib.maui_window_destroy(window)
            raise
        events.result()


if __name__ == "__main__":
    main()
