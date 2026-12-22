"""What the check on a real Windows machine needs from Windows itself: a look at the desktop, a
screenshot, the mouse, the foreground, and the text of a menu. Only ctypes and the standard
library, so it runs on any Python for Windows."""

from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import struct
import time
import zlib
from pathlib import Path
from typing import Any

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
shell32 = ctypes.WinDLL("shell32", use_last_error=True)

LRESULT = ctypes.c_ssize_t
ENUM_PROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)


def _declare(dll: Any, name: str, result: Any, *args: Any) -> None:
    function = getattr(dll, name)
    function.restype, function.argtypes = result, args


for _dll, _name, _result, *_args in (
    (user32, "GetForegroundWindow", wt.HWND),
    (user32, "SetForegroundWindow", wt.BOOL, wt.HWND),
    (user32, "GetWindowThreadProcessId", wt.DWORD, wt.HWND, ctypes.POINTER(wt.DWORD)),
    (user32, "AttachThreadInput", wt.BOOL, wt.DWORD, wt.DWORD, wt.BOOL),
    (user32, "GetClassNameW", ctypes.c_int, wt.HWND, wt.LPWSTR, ctypes.c_int),
    (user32, "GetWindowRect", wt.BOOL, wt.HWND, ctypes.POINTER(wt.RECT)),
    (user32, "IsWindowVisible", wt.BOOL, wt.HWND),
    (user32, "EnumWindows", wt.BOOL, ENUM_PROC, wt.LPARAM),
    (user32, "EnumChildWindows", wt.BOOL, wt.HWND, ENUM_PROC, wt.LPARAM),
    (user32, "GetDlgItem", wt.HWND, wt.HWND, ctypes.c_int),
    (user32, "PostMessageW", wt.BOOL, wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM),
    (user32, "SendMessageTimeoutW", LRESULT, wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT,
     ctypes.POINTER(ctypes.c_size_t)),
    (user32, "SetWindowPos", wt.BOOL, wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT),
    (user32, "GetAsyncKeyState", ctypes.c_short, ctypes.c_int),
    (user32, "GetDC", wt.HDC, wt.HWND),
    (user32, "ReleaseDC", ctypes.c_int, wt.HWND, wt.HDC),
    (user32, "GetMenuItemCount", ctypes.c_int, wt.HMENU),
    (user32, "GetMenuStringW", ctypes.c_int, wt.HMENU, wt.UINT, wt.LPWSTR, ctypes.c_int, wt.UINT),
    (user32, "GetMenuState", wt.UINT, wt.HMENU, wt.UINT, wt.UINT),
    (user32, "GetMenuItemRect", wt.BOOL, wt.HWND, wt.HMENU, wt.UINT, ctypes.POINTER(wt.RECT)),
    (user32, "OpenInputDesktop", wt.HANDLE, wt.DWORD, wt.BOOL, wt.DWORD),
    (user32, "GetUserObjectInformationW", wt.BOOL, wt.HANDLE, ctypes.c_int, wt.LPVOID, wt.DWORD, ctypes.POINTER(wt.DWORD)),
    (user32, "SetProcessDpiAwarenessContext", wt.BOOL, wt.HANDLE),
    (gdi32, "CreateCompatibleDC", wt.HDC, wt.HDC),
    (gdi32, "CreateCompatibleBitmap", wt.HBITMAP, wt.HDC, ctypes.c_int, ctypes.c_int),
    (gdi32, "SelectObject", wt.HGDIOBJ, wt.HDC, wt.HGDIOBJ),
    (gdi32, "BitBlt", wt.BOOL, wt.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.HDC, ctypes.c_int,
     ctypes.c_int, wt.DWORD),
    (gdi32, "GetDIBits", ctypes.c_int, wt.HDC, wt.HBITMAP, wt.UINT, wt.UINT, wt.LPVOID, wt.LPVOID, wt.UINT),
    (gdi32, "DeleteObject", wt.BOOL, wt.HGDIOBJ),
    (gdi32, "DeleteDC", wt.BOOL, wt.HDC),
    (kernel32, "CreateToolhelp32Snapshot", wt.HANDLE, wt.DWORD, wt.DWORD),
    (kernel32, "CloseHandle", wt.BOOL, wt.HANDLE),
):
    _declare(_dll, _name, _result, *_args)

# Without this, a scaled screen gives wrong positions and a cut-off picture.
user32.SetProcessDpiAwarenessContext(wt.HANDLE(-4))


# --- Windows on the desktop -------------------------------------------------------------------


def class_name(hwnd: int) -> str:
    buf = ctypes.create_unicode_buffer(256)
    user32.GetClassNameW(hwnd, buf, 256)
    return buf.value


def send(hwnd: int, message: int, wparam: int = 0, lparam: int = 0) -> int | None:
    """SendMessage that gives up after 2 s. None when the window did not answer."""
    result = ctypes.c_size_t()
    ok = user32.SendMessageTimeoutW(hwnd, message, wparam, lparam, 2, 2000, ctypes.byref(result))
    return result.value if ok else None


def text_of(hwnd: int) -> str:
    buf = ctypes.create_unicode_buffer(8192)
    send(hwnd, 0x000D, 8192, ctypes.addressof(buf))  # WM_GETTEXT
    return buf.value


def pid_of(hwnd: int) -> int:
    pid = wt.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    return pid.value


def rect_of(hwnd: int) -> tuple[int, int, int, int]:
    rect = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.left, rect.top, rect.right, rect.bottom


def windows(cls: str | None = None, pid: int = 0) -> list[int]:
    """The visible top-level windows, front to back."""
    found: list[int] = []

    def see(hwnd: int, _: int) -> bool:
        if user32.IsWindowVisible(hwnd) and (not cls or class_name(hwnd) == cls) and (not pid or pid_of(hwnd) == pid):
            found.append(hwnd)
        return True

    user32.EnumWindows(ENUM_PROC(see), 0)
    return found


def children(hwnd: int) -> list[int]:
    found: list[int] = []

    def see(child: int, _: int) -> bool:
        found.append(child)
        return True

    user32.EnumChildWindows(hwnd, ENUM_PROC(see), 0)
    return found


def describe(hwnd: int | None) -> str:
    if not hwnd:
        return "no window"
    return f"{class_name(hwnd)} {text_of(hwnd)[:60]!r} pid={pid_of(hwnd)} rect={rect_of(hwnd)}"


def desktop() -> str:
    """What is on the screen, for the log."""
    lines = [f"foreground: {describe(user32.GetForegroundWindow())}"]
    lines += [f"  {describe(h)}" for h in windows() if (r := rect_of(h))[2] > r[0] and r[3] > r[1]]
    return "\n".join(lines)


# --- Keyboard, mouse and foreground -----------------------------------------------------------


class _KeyInput(ctypes.Structure):
    _fields_ = [("vk", wt.WORD), ("scan", wt.WORD), ("flags", wt.DWORD), ("time", wt.DWORD), ("extra", ctypes.c_size_t)]


class _MouseInput(ctypes.Structure):
    _fields_ = [("dx", wt.LONG), ("dy", wt.LONG), ("data", wt.DWORD), ("flags", wt.DWORD), ("time", wt.DWORD),
                ("extra", ctypes.c_size_t)]


class _Either(ctypes.Union):
    _fields_ = [("key", _KeyInput), ("mouse", _MouseInput)]


class _Input(ctypes.Structure):
    _anonymous_ = ("either",)
    _fields_ = [("type", wt.DWORD), ("either", _Either)]


def _send_input(*events: _Input) -> int:
    array = (_Input * len(events))(*events)
    return user32.SendInput(len(events), array, ctypes.sizeof(_Input))


def key(vk: int, up: bool) -> int:
    event = _Input(type=1)
    event.key = _KeyInput(vk=vk, scan=user32.MapVirtualKeyW(vk, 0), flags=2 if up else 0)
    return _send_input(event)


def tap(*keys: int) -> bool:
    """Presses the keys in order and lets them go in reverse. False when Windows refused one."""
    sent = [key(vk, False) for vk in keys] + [key(vk, True) for vk in reversed(keys)]
    return all(sent)


def key_is_down(vk: int) -> bool:
    return bool(user32.GetAsyncKeyState(vk) & 0x8000)


def click(x: int, y: int, right: bool = False) -> None:
    user32.SetCursorPos(x, y)
    time.sleep(0.05)
    for flag in (0x08, 0x10) if right else (0x02, 0x04):
        event = _Input(type=0)
        event.mouse = _MouseInput(flags=flag)
        _send_input(event)
        time.sleep(0.03)


def middle(rect: tuple[int, int, int, int]) -> tuple[int, int]:
    return (rect[0] + rect[2]) // 2, (rect[1] + rect[3]) // 2


def bring_to_front(hwnd: int) -> str:
    """Makes `hwnd` the foreground window, and says what it took. Windows lets only the program
    with the last input do that, so this gives itself one, and in the end clicks on the window
    as a person would. Empty when nothing worked."""

    def ask() -> None:
        user32.SetForegroundWindow(hwnd)

    def ask_after_a_key() -> None:
        tap(0xE8)  # A key code that no keyboard and no program uses.
        user32.SetForegroundWindow(hwnd)

    def ask_as_the_foreground() -> None:
        mine = kernel32.GetCurrentThreadId()
        other = user32.GetWindowThreadProcessId(user32.GetForegroundWindow(), None)
        user32.AttachThreadInput(mine, other, True)
        user32.SetForegroundWindow(hwnd)
        user32.AttachThreadInput(mine, other, False)

    def click_on_it() -> None:
        for order in (-1, -2):  # On top of all others, then a usual window again.
            user32.SetWindowPos(hwnd, wt.HWND(order), 0, 0, 0, 0, 0x13)
        click(*middle(rect_of(hwnd)))

    if user32.GetForegroundWindow() == hwnd:
        return "it was in front"
    for way in (ask, ask_after_a_key, ask_as_the_foreground, click_on_it):
        way()
        until = time.monotonic() + 0.5
        while time.monotonic() < until:
            if user32.GetForegroundWindow() == hwnd:
                return way.__name__
            time.sleep(0.02)
    return ""


# --- Tray and menu ----------------------------------------------------------------------------


class _IconId(ctypes.Structure):
    _fields_ = [("size", wt.DWORD), ("hwnd", wt.HWND), ("id", wt.UINT), ("guid", ctypes.c_byte * 16)]


def tray_icon_rect(hwnd: int) -> tuple[int, int, int, int] | None:
    """Where the taskbar shows the icon with id 1 of this window. None when it has none."""
    which = _IconId(size=ctypes.sizeof(_IconId), hwnd=hwnd, id=1)
    rect = wt.RECT()
    if shell32.Shell_NotifyIconGetRect(ctypes.byref(which), ctypes.byref(rect)) != 0:
        return None
    return rect.left, rect.top, rect.right, rect.bottom


def menu_items(popup: int) -> list[tuple[str, tuple[int, int, int, int]]]:
    """Text and place of each item of an open menu (class #32768), separators as "". Empty when
    this Windows does not let another program read it, as under Wine."""
    menu = send(popup, 0x01E1)  # MN_GETHMENU
    items = []
    for i in range(max(0, user32.GetMenuItemCount(menu)) if menu else 0):
        buf = ctypes.create_unicode_buffer(512)
        user32.GetMenuStringW(menu, i, buf, 512, 0x400)
        rect = wt.RECT()
        user32.GetMenuItemRect(None, menu, i, ctypes.byref(rect))
        items.append((buf.value, (rect.left, rect.top, rect.right, rect.bottom)))
    return items if any(text for text, _ in items) else []


# --- Screenshot -------------------------------------------------------------------------------


def screenshot(path: Path) -> tuple[int, int, int]:
    """Writes the screen as a PNG. Returns width, height and how many colours a sample of it
    has: 1 is a blank screen."""
    width, height = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    screen = user32.GetDC(None)
    memory = gdi32.CreateCompatibleDC(screen)
    bitmap = gdi32.CreateCompatibleBitmap(screen, width, height)
    before = gdi32.SelectObject(memory, bitmap)
    # SRCCOPY, and CAPTUREBLT for layered windows such as the recording bar.
    copied = gdi32.BitBlt(memory, 0, 0, width, height, screen, 0, 0, 0x00CC0020 | 0x40000000)
    gdi32.SelectObject(memory, before)
    header = ctypes.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0), 40)
    pixels = ctypes.create_string_buffer(width * height * 4)
    gdi32.GetDIBits(memory, bitmap, 0, height, pixels, header, 0)
    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(memory)
    user32.ReleaseDC(None, screen)
    if not copied:
        raise OSError(f"BitBlt of the screen failed, error {ctypes.get_last_error()}")

    raw = pixels.raw
    rgb = bytearray(width * height * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
    lines = b"".join(b"\0" + rgb[y * width * 3 : (y + 1) * width * 3] for y in range(height))

    def chunk(tag: bytes, body: bytes) -> bytes:
        return struct.pack(">I", len(body)) + tag + body + struct.pack(">I", zlib.crc32(tag + body))

    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(lines, 6)) + chunk(b"IEND", b"")
    )
    return width, height, len({raw[i : i + 3] for i in range(0, len(raw), 4 * 97)})


# --- The machine ------------------------------------------------------------------------------


def is_wine() -> bool:
    return hasattr(ctypes.WinDLL("ntdll"), "wine_get_version")


def input_desktop() -> str:
    """The name of the desktop that gets the keys, "Default" for a signed-in person."""
    handle = user32.OpenInputDesktop(0, False, 0x0001)
    if not handle:
        return f"none (error {ctypes.get_last_error()})"
    buf = ctypes.create_unicode_buffer(256)
    user32.GetUserObjectInformationW(handle, 2, buf, ctypes.sizeof(buf), None)
    return buf.value


def session_id() -> int:
    session = wt.DWORD()
    kernel32.ProcessIdToSessionId(kernel32.GetCurrentProcessId(), ctypes.byref(session))
    return session.value


def cpu_busy(seconds: float = 1.0) -> int:
    """How busy all processors were, in percent."""

    def times() -> tuple[int, int]:
        idle, system, user = wt.FILETIME(), wt.FILETIME(), wt.FILETIME()
        kernel32.GetSystemTimes(ctypes.byref(idle), ctypes.byref(system), ctypes.byref(user))
        ticks = [(t.dwHighDateTime << 32) | t.dwLowDateTime for t in (idle, system, user)]
        return ticks[0], ticks[1] + ticks[2]  # The system time holds the idle time.

    idle0, all0 = times()
    time.sleep(seconds)
    idle1, all1 = times()
    return round(100 * (1 - (idle1 - idle0) / max(1, all1 - all0)))


class _ProcessEntry(ctypes.Structure):
    _fields_ = [("size", wt.DWORD), ("usage", wt.DWORD), ("pid", wt.DWORD), ("heap", ctypes.c_size_t),
                ("module", wt.DWORD), ("threads", wt.DWORD), ("parent", wt.DWORD), ("priority", wt.LONG),
                ("flags", wt.DWORD), ("name", wt.WCHAR * 260)]


def processes(*names: str) -> dict[int, str]:
    """Process ids and names of the running programs with one of these names."""
    wanted = {name.lower() for name in names}
    found: dict[int, str] = {}
    snapshot = kernel32.CreateToolhelp32Snapshot(2, 0)
    entry = _ProcessEntry(size=ctypes.sizeof(_ProcessEntry))
    more = kernel32.Process32FirstW(wt.HANDLE(snapshot), ctypes.byref(entry))
    while more:
        if entry.name.lower() in wanted:
            found[entry.pid] = entry.name
        more = kernel32.Process32NextW(wt.HANDLE(snapshot), ctypes.byref(entry))
    kernel32.CloseHandle(snapshot)
    return found
