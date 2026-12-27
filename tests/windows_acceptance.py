"""Windows acceptance smoke test: python tests/windows_acceptance.py path/to/e-reader.exe

Copies the portable EXE and fixture book into a temporary directory, writes an
isolated portable profile (portable.flag + data/state.json) and drives the real
window with Windows UI Automation and directed window messages only. No system
mouse/keyboard input, no Windows settings changes and no real user profile is
touched.

The isolated profile binds Search/Bookmark to single keys (F/B) because posted
window messages cannot carry Ctrl reliably and secondary-click context menus
are not reliably reachable through posted mouse messages. Both shortcuts use the
same application actions as the reading-area context menu; the context menu and
text selection are covered by headless tests in src/shelf/chapter.rs.
"""

import base64
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import win32api
import win32con
import win32gui
import win32process

TESTS = Path(__file__).resolve().parent
ROOT = TESTS.parent
BOOK = TESTS / "fixtures" / "epub2_nested.epub"
BOOK_TITLE = "Kapitel 1 – Anfang"
BOOK_EXCERPT = "EPUB2-ZIELSATZ-KAPITEL-1"
SEARCH_TERM = "EPUB2-ZIELSATZ-"
SEARCH_TOTAL = 4
LANGUAGES = {"De": "de", "En": "en", "Fr": "fr", "Es": "es"}


def i18n(code):
    path = ROOT / "assets" / "i18n" / f"{code}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def ps_quote(text):
    return "'" + text.replace("'", "''") + "'"


def uia_run(hwnd, body):
    script = f"""[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]{hwnd})
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition)
{body}
"""
    encoded = base64.b64encode(script.encode("utf-16le")).decode("ascii")
    try:
        result = subprocess.run(
            ["powershell", "-NoProfile", "-NonInteractive", "-EncodedCommand", encoded],
            capture_output=True,
            timeout=15,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError("PowerShell UIA timed out") from exc
    if result.returncode != 0:
        err = result.stderr.decode("utf-8", "replace")
        raise RuntimeError(f"PowerShell UIA failed: {err[:1000]}")
    return result.stdout.decode("utf-8", "replace")


def uia_elements(hwnd):
    body = r"""$out = @()
foreach ($el in $all) {
    $r = $el.Current.BoundingRectangle
    $toggle = ''
    try {
        $toggle = [string]$el.GetCurrentPattern(
            [System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState
    } catch {}
    $out += [pscustomobject]@{
        type = $el.Current.ControlType.ProgrammaticName
        name = $el.Current.Name
        x = [math]::Round($r.X, 1)
        y = [math]::Round($r.Y, 1)
        w = [math]::Round($r.Width, 1)
        h = [math]::Round($r.Height, 1)
        toggle = $toggle
    }
}
$out | ConvertTo-Json -Compress -Depth 4"""
    out = uia_run(hwnd, body).strip()
    if not out:
        return []
    parsed = json.loads(out)
    return parsed if isinstance(parsed, list) else [parsed]


def uia_toggle(hwnd, name):
    uia_run(
        hwnd,
        f"""$target = {ps_quote(name)}
foreach ($el in $all) {{
    if ($el.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and
        $el.Current.Name -eq $target) {{
        $el.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        exit 0
    }}
}}
Write-Error "toggle target not found: $target"
exit 1""",
    )


def uia_set_edit_value(hwnd, value):
    uia_run(
        hwnd,
        f"""$target = {ps_quote(value)}
$edits = @($all | Where-Object {{
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Edit'
}})
if ($edits.Count -ne 1) {{
    Write-Error "expected one edit, found $($edits.Count)"
    exit 1
}}
$edits[0].GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($target)""",
    )


def find_window(pid):
    windows = []

    def collect(hwnd, _):
        if (
            win32process.GetWindowThreadProcessId(hwnd)[1] == pid
            and win32gui.IsWindowVisible(hwnd)
            and win32gui.GetWindowText(hwnd) == "e-reader"
        ):
            windows.append(hwnd)

    win32gui.EnumWindows(collect, None)
    return windows[0] if len(windows) == 1 else None


def post_key(hwnd, vk):
    scan = win32api.MapVirtualKey(vk, 0)
    win32gui.PostMessage(hwnd, win32con.WM_KEYDOWN, vk, 1 | (scan << 16))
    win32gui.PostMessage(
        hwnd, win32con.WM_KEYUP, vk, 1 | (scan << 16) | (1 << 30) | (1 << 31)
    )


def has_name(elements, name):
    return any(e["name"] == name for e in elements)


def wait_ready(proc, error, ready, timeout=12.0):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        hwnd = find_window(proc.pid)
        if hwnd:
            last = uia_elements(hwnd)
            if ready(last):
                return hwnd, last
        time.sleep(0.2)
    raise AssertionError(f"{error} (last UIA tree: {last!r})")


def labels_ready(labels):
    return lambda elements: all(has_name(elements, label) for label in labels)


def rect(element):
    return (element["x"], element["y"], element["w"], element["h"])


def geometry(elements, tr):
    def one(name, role="ControlType.Button"):
        found = [e for e in elements if e["name"] == name and e["type"] == role]
        assert len(found) == 1, f"element {name!r} ({role}) not unique: {found}"
        return rect(found[0])

    separators = [e for e in elements if e["type"] == "ControlType.Separator"]
    assert len(separators) == 1, f"sidebar separator missing: {separators}"
    # The interactive document leaves the UIA tree while a dialog holds focus.
    # Its first heading stays visible and must not move behind the overlay.
    return {
        "contents_tab": one(tr["bookmark.tab_contents"]),
        "bookmarks_tab": one(tr["bookmark.tab_bookmarks"]),
        "close_contents": one(tr["toc.close"]),
        "sidebar_boundary": rect(separators[0]),
        "chapter_heading": one(BOOK_TITLE, "ControlType.Group"),
    }


def assert_same_geometry(before, after, context):
    for key, expected in before.items():
        actual = after[key]
        assert max(abs(a - b) for a, b in zip(expected, actual)) <= 1.0, (
            f"{context}: {key} shifted: {expected} -> {actual}"
        )


def close(proc, hwnd):
    win32gui.PostMessage(hwnd, win32con.WM_CLOSE, 0, 0)
    code = proc.wait(15)
    assert code == 0, f"e-reader exited with {code}"


def seed_profile(data_dir, language):
    data_dir.mkdir(parents=True, exist_ok=True)
    state = {
        "version": 1,
        "preferences": {
            "language": language,
            "sidebar_open": True,
            "sidebar_width": 260,
            "keyboard": {
                "entries": [
                    {"command": "Search", "keys": [{"key": "F"}]},
                    {"command": "Bookmark", "keys": [{"key": "B"}]},
                ]
            },
        },
    }
    (data_dir / "state.json").write_text(
        json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8"
    )


def check_second_launch(exe, env):
    notices = {i18n(code)["startup.already_running"] for code in LANGUAGES.values()}
    other_book = TESTS / "fixtures" / "epub3_two_ids.epub"
    second = subprocess.Popen([exe, other_book], env=env)
    try:
        dialog, _ = wait_ready(
            second, "second launch did not report the busy profile",
            lambda els: any(e["name"] in notices for e in els),
        )
        post_key(dialog, win32con.VK_RETURN)
        assert second.wait(10) == 0
    finally:
        if second.poll() is None:
            second.terminate()
            second.wait(10)


def run_language(exe, env, data_dir, language, code):
    tr = i18n(code)
    tab_contents = tr["bookmark.tab_contents"]
    tab_bookmarks = tr["bookmark.tab_bookmarks"]
    bookmark_added = tr["bookmark.added"]
    search_close = tr["search.close"]
    search_results = tr["search.results"]
    labels = labels_ready([tab_contents, tab_bookmarks])
    expected_count = tr["search.count"].format(current=1, total=SEARCH_TOTAL)

    seed_profile(data_dir, language)
    proc = subprocess.Popen([str(exe), str(BOOK)], env=env)
    hwnd = None
    try:
        hwnd, elements = wait_ready(
            proc, f"{language}: localized window not ready", labels, timeout=15.0
        )
        assert has_name(elements, tr["toc.close"]), "close contents button missing"
        assert has_name(elements, "1 / 3"), "chapter counter missing"
        baseline = geometry(elements, tr)
        surfaces = [e for e in elements if e["type"] == "ControlType.Document"]
        assert len(surfaces) == 1, f"reader surface not unique: {surfaces}"
        surface = rect(surfaces[0])
        if code == "de":
            check_second_launch(exe, env)
            assert proc.poll() is None

        # Bookmark via the same command path as the context menu entry.
        post_key(hwnd, ord("B"))
        hwnd, elements = wait_ready(
            proc,
            f"{language}: bookmark confirmation did not appear",
            lambda els: has_name(els, bookmark_added),
        )
        assert any(
            e["name"] == BOOK_TITLE or BOOK_EXCERPT in e["name"] for e in elements
        ), "bookmark confirmation lacks chapter/excerpt"

        # A plain F belongs to the bookmark name until that dialog closes.
        post_key(hwnd, win32con.VK_ESCAPE)
        wait_ready(
            proc, f"{language}: bookmark dialog did not close",
            lambda els: not has_name(els, bookmark_added)
            and any(e["type"] == "ControlType.Document" for e in els),
        )
        # Search dialog opens as an overlay without moving sidebar or chapter.
        post_key(hwnd, ord("F"))
        hwnd, elements = wait_ready(
            proc,
            f"{language}: search dialog did not open",
            lambda els: has_name(els, search_close),
        )
        assert not has_name(elements, bookmark_added), "bookmark dialog did not close"
        opened = geometry(elements, tr)
        assert_same_geometry(baseline, opened, f"{language} search open")
        assert has_name(elements, "1 / 3"), "chapter counter changed with search open"

        edits = [e for e in elements if e["type"] == "ControlType.Edit"]
        assert len(edits) == 1, f"{language}: expected one search input: {edits}"
        edit = edits[0]
        assert (
            edit["x"] < surface[0] + surface[2]
            and edit["x"] + edit["w"] > surface[0]
            and edit["y"] < surface[1] + surface[3]
            and edit["y"] + edit["h"] > surface[1]
        ), f"{language}: search dialog does not overlay the reading surface"

        uia_set_edit_value(hwnd, SEARCH_TERM)
        hwnd, elements = wait_ready(
            proc,
            f"{language}: localized result count {expected_count!r} did not appear",
            lambda els: has_name(els, expected_count),
            timeout=10.0,
        )
        assert has_name(elements, expected_count)

        toggles = [
            e
            for e in elements
            if e["name"] == search_results and e["type"] == "ControlType.Button"
        ]
        assert len(toggles) == 1, f"{language}: results toggle missing: {toggles}"
        uia_toggle(hwnd, search_results)
        hwnd, elements = wait_ready(
            proc,
            f"{language}: results list did not expand",
            lambda els: any(
                e["name"] == search_results
                and e["type"] == "ControlType.Button"
                and "On" in e["toggle"]
                for e in els
            ),
            timeout=6.0,
        )
        after_results = geometry(elements, tr)
        assert_same_geometry(baseline, after_results, f"{language} results expanded")
        assert has_name(elements, "1 / 3"), "chapter counter changed with results"
        post_key(hwnd, win32con.VK_ESCAPE)
        wait_ready(
            proc, f"{language}: reader did not return after search",
            lambda els: not has_name(els, search_close)
            and any(e["type"] == "ControlType.Document" and rect(e) == surface for e in els),
        )

        close(proc, hwnd)
        proc = None
        hwnd = None

        state = json.loads((data_dir / "state.json").read_text(encoding="utf-8"))
        stored = state.get("bookmarks", {})
        assert len(stored) == 1, f"{language}: bookmark not persisted: {stored}"
        entries = next(iter(stored.values()))
        assert len(entries) == 1, f"{language}: expected one bookmark: {entries}"
        assert entries[0]["position"]["chapter"] == "OEBPS/text/ch1.xhtml"
        assert BOOK_EXCERPT in entries[0]["excerpt"], entries
        if code == "de":
            db = sqlite3.connect((data_dir / "library.sqlite3").as_uri() + "?mode=ro", uri=True)
            try:
                assert db.execute("SELECT COUNT(*) FROM books").fetchone() == (1,)
            finally:
                db.close()
            print("Second launch blocked before import; original reader still usable.")

        # Restart with the same isolated profile: bookmark status survives.
        proc = subprocess.Popen([str(exe), str(BOOK)], env=env)
        hwnd, _ = wait_ready(
            proc, f"{language}: localized window not ready after restart", labels, 15.0
        )
        uia_toggle(hwnd, tab_bookmarks)
        hwnd, _ = wait_ready(
            proc,
            f"{language}: persisted bookmark missing after restart",
            lambda els: any(
                e["type"] == "ControlType.Button"
                and BOOK_TITLE in e["name"]
                and BOOK_EXCERPT in e["name"]
                for e in els
            ),
            timeout=6.0,
        )
        close(proc, hwnd)
        proc = None
        hwnd = None
        print(f"{language}: OK ({tab_bookmarks}, bookmark, restart, overlay search)")
    finally:
        if proc is not None:
            if hwnd:
                win32gui.PostMessage(hwnd, win32con.WM_CLOSE, 0, 0)
            try:
                proc.wait(5)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait(10)


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: python tests/windows_acceptance.py path/to/e-reader.exe")
    source_exe = Path(sys.argv[1]).resolve()
    assert source_exe.is_file(), f"EXE not found: {source_exe}"
    assert BOOK.is_file(), f"fixture missing: {BOOK}"
    with tempfile.TemporaryDirectory(prefix="e-reader-acceptance-") as temp:
        root = Path(temp)
        exe = root / "e-reader.exe"
        shutil.copy2(source_exe, exe)
        (exe.with_name("portable.flag")).touch()
        data_dir = root / "data"
        env = os.environ.copy()
        env["APPDATA"] = str(root / "appdata")
        env["LOCALAPPDATA"] = str(root / "localappdata")
        env["USERPROFILE"] = str(root / "profile")
        for language, code in LANGUAGES.items():
            if data_dir.exists():
                shutil.rmtree(data_dir)
            run_language(exe, env, data_dir, language, code)
    print("Windows acceptance smoke test passed (DE/EN/FR/ES).")


if __name__ == "__main__":
    main()
