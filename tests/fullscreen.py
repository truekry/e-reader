"""Windows desktop smoke test: python tests/fullscreen.py path/to/e-reader.exe (pywin32)."""
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import win32api
import win32con as keys
import win32gui as gui
import win32process


def check(window):
    def key(code):
        scan = win32api.MapVirtualKey(code, 0) << 16
        gui.PostMessage(window, keys.WM_KEYDOWN, code, scan | 1)
        gui.PostMessage(window, keys.WM_KEYUP, code, scan | 0xC0000001)
        time.sleep(0.7)
        return gui.GetWindowRect(window)

    normal = gui.GetWindowRect(window)
    full = key(keys.VK_F11)
    restored = key(keys.VK_ESCAPE)
    print("normal, fullscreen, restored:", normal, full, restored)
    assert full != normal and restored == normal
    gui.ShowWindow(window, keys.SW_MAXIMIZE)
    time.sleep(0.6)
    maximized = gui.GetWindowRect(window)
    assert key(keys.VK_F11) == full
    restored = key(keys.VK_F11)
    print("maximized, restored:", maximized, restored)
    assert gui.GetWindowPlacement(window)[1] == keys.SW_MAXIMIZE
    assert restored == maximized
    gui.ShowWindow(window, keys.SW_RESTORE)
    time.sleep(0.6)
    assert gui.GetWindowRect(window) == normal


with tempfile.TemporaryDirectory() as root:
    exe = Path(root) / "e-reader.exe"
    shutil.copy2(sys.argv[1], exe)
    exe.with_name("portable.flag").touch()
    book = Path(__file__).parent / "fixtures" / "epub2_nested.epub"
    process = subprocess.Popen([exe, book.resolve()])
    try:
        time.sleep(3)
        windows = []

        def find_window(hwnd, _):
            if (win32process.GetWindowThreadProcessId(hwnd)[1] == process.pid
                    and gui.IsWindowVisible(hwnd) and gui.GetWindowText(hwnd) == "e-reader"):
                windows.append(hwnd)

        gui.EnumWindows(find_window, None)
        assert len(windows) == 1, windows
        try:
            check(windows[0])
        finally:
            gui.PostMessage(windows[0], keys.WM_CLOSE, 0, 0)
            assert process.wait(10) == 0
    finally:
        if process.poll() is None:
            process.terminate()
        process.wait(10)
