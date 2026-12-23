"""Step 6e: a person with a fresh Windows PC installs Onset and dictates.

The setup program runs on an empty profile with its pages, and everything after it goes through
Onset's own dialogs, its window, its tray menu and the keyboard. No `inflect` command runs. Onset.exe is
`apps/windows/examples/first-run-check.rs`: the whole app, with its models from the server below
instead of the real address. The server sends the real model file, and Onset checks its hash.

Ways this step could pass when a first start is broken, and how each is closed:
1. A model that was there before is used. -> The profile is empty, `INFLECT_MODELS_DIR` is not
   set, and the server counts the bytes it sent.
2. The download starts without a Yes. -> The server must have seen no request before it.
3. A download that was cut off starts again from nothing. -> The next request must carry a Range
   that starts where the file on disk ends.
4. Onset restarts to use the model. -> The process that asked must be the one that pastes.
5. The words of a dictation that failed come from another one. -> The clipboard is emptied, and
   the newest History entry must say "not pasted" and be newer than the failure.
6. A menu key lands on another item. -> Each choice is checked by what it did, and each menu has
   a screenshot.
"""

from __future__ import annotations

import http.server
import json
import re
import shutil
import subprocess
import threading
import time
from pathlib import Path
from typing import Any

MODEL_FILE = "cohere-transcribe-2.0-nano-Q8_0.gguf"
YES, NO, OK = 6, 7, 1


class ModelServer:
    """Serves the model file with Range. `plan` holds, for each request, the share after which it
    stops sending, and whether it then waits for `go_on` or closes the connection."""

    def __init__(self, model: Path) -> None:
        self.model = model
        self.size = model.stat().st_size
        self.plan: list[tuple[float, str]] = []
        self.requests: list[dict[str, Any]] = []
        self.go_on = threading.Event()
        self.stopped_at = threading.Event()
        owner = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_: Any) -> None:
                pass

            def do_GET(self) -> None:  # noqa: N802
                owner.answer(self)

        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.http.daemon_threads = True
        self.origin = f"http://127.0.0.1:{self.http.server_address[1]}"
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    def answer(self, req: http.server.BaseHTTPRequestHandler) -> None:
        start = 0
        m = re.fullmatch(r"bytes=(\d+)-", req.headers.get("Range", ""))
        if m:
            start = int(m.group(1))
        seen = {"path": req.path, "start": start, "sent": 0, "headers": dict(req.headers)}
        self.requests.append(seen)
        if not req.path.endswith("/" + MODEL_FILE):
            req.send_error(404)
            return
        stop, then = self.plan.pop(0) if self.plan else (1.0, "end")
        req.send_response(206 if m else 200)
        req.send_header("Content-Length", str(self.size - start))
        if m:
            req.send_header("Content-Range", f"bytes {start}-{self.size - 1}/{self.size}")
        req.end_headers()
        left = int(self.size * stop) - start
        try:
            with self.model.open("rb") as f:
                f.seek(start)
                while left > 0 and (chunk := f.read(min(left, 1 << 20))):
                    req.wfile.write(chunk)
                    left -= len(chunk)
                    seen["sent"] += len(chunk)
            self.stopped_at.set()
            if then == "wait":
                self.go_on.wait(120)
        except OSError:
            pass
        req.close_connection = True

    def close(self) -> None:
        self.go_on.set()
        self.http.shutdown()
        self.http.server_close()


def step_6e_fresh_pc(
    tools: Any,
    installer: Path | None,
    real_installer: Path | None,
    helpers_dir: Path,
    fixtures_dir: Path,
    models_dir: Path | None,
    prefix: Path,
    roaming_unix: Path,
    local_unix: Path,
    display: str,
    fb_file: Path | None,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "06e-fresh-pc.log"
    logs: list[str] = []
    checks = tools.AssertionLog()
    screenshots: list[str] = []
    t0 = time.monotonic()

    def finish(skipped: str = "") -> dict[str, Any]:
        lines = checks.lines()
        tools.append_log(logs, "Assertions", "\n".join(lines))
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        failed = checks.failed
        verdict, summary = "PASS", f"all {len(checks.items)} assertions passed"
        if skipped:
            verdict, summary = "SKIPPED", skipped
        elif failed:
            verdict = "FAIL"
            summary = f"{len(failed)} of {len(checks.items)} assertions failed: " + "; ".join(failed[:3])
        return {
            "id": "step6e",
            "name": "Virtual display: a fresh PC, from setup to the first dictation",
            "verdict": verdict,
            "summary": summary,
            "details": lines or [summary],
            "assertions": [{"ok": ok, "what": what, "detail": detail} for ok, what, detail in checks.items],
            "screenshots": screenshots,
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    model = models_dir / MODEL_FILE if models_dir else None
    if model is None or not model.is_file():
        return finish(f"no {MODEL_FILE} to serve (set INFLECT_MODELS_DIR)")
    if installer is None or not installer.is_file():
        checks.check(False, "the fresh PC setup program was built", str(installer))
        return finish()

    install_unix = local_unix / "Programs" / "Onset"
    data_unix = (roaming_unix / "Onset", local_unix / "Onset")
    app_log = local_unix / "Onset" / "logs" / "inflect.log"
    shell_log = local_unix / "Onset" / "logs" / "onset-crash.log"
    settings_file = roaming_unix / "Onset" / "settings.json"
    part = local_unix / "Onset" / "models" / (MODEL_FILE + ".part")
    scratch = prefix / "drive_c" / "onset-fresh"
    small_disk = prefix / "drive_c" / "onset-small"
    server = ModelServer(model)

    env = tools.base_wine_env(prefix, display=display)
    env["WINEDLLOVERRIDES"] += ";winemenubuilder.exe=d"
    env["ONSET_TEST_MODELS"] = server.origin
    env["INFLECT_HOTKEY_ACCEPT_INJECTED"] = "1"
    shutil.rmtree(scratch, ignore_errors=True)
    scratch.mkdir(parents=True)
    speech_secs, _ = tools.create_padded_wav(fixtures_dir / "normal-pace.wav", scratch / "speech.wav")
    env["INFLECT_AUDIO_WAV"] = r"C:\onset-fresh\speech.wav"
    expected = (fixtures_dir / "normal-pace.txt").read_text(encoding="utf-8").strip()

    helpers: list[Any] = []

    def helper(name: str, *args: str, ready: str) -> Any:
        proc = tools.LineProcess(["wine", str(helpers_dir / name), *args], env, name)
        helpers.append(proc)
        line, seen = proc.read_until(lambda ln: ln.startswith(ready), 30.0)
        if line is None:
            raise RuntimeError(f"{name} did not start: {seen} {proc.stderr_lines}")
        return proc

    def probe_cmd(cmd: str, timeout: float = 20.0) -> list[str]:
        probe.send(cmd)
        end, lines = probe.read_until(lambda ln: ln.startswith("END"), timeout)
        if end is None:
            raise RuntimeError(f"win-probe timed out on {cmd!r}: {lines}")
        return lines

    def shot(name: str, what: str) -> None:
        path = report_dir / f"06e-{name}.png"
        info = tools.capture_display_png(display, fb_file, path, logs, what)
        screenshots.append(path.name)
        checks.check(info["sampled_unique_colors"] >= 3, f"screenshot: {what} ({path.name})")

    def wait_until(pred: Any, timeout: float) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if pred():
                return True
            time.sleep(0.1)
        return bool(pred())

    def onset_pid() -> int:
        wins = [kv for tag, kv in map(tools.parse_kv_tokens, probe_cmd("LIST Onset.TrayHost 0")) if tag == "WIN"]
        return int(wins[0]["pid"]) if len(wins) == 1 else 0

    def dialog(what: str, timeout: float = 20.0) -> str:
        """The text of Onset's open message box, or nothing."""
        shown = probe_cmd(f"WAIT_VISIBLE #32770 {onset_pid()} 1 100 60 {int(timeout * 1000)}", timeout + 15)
        if not any(ln.startswith("VISIBLE") for ln in shown):
            return ""
        time.sleep(0.5)
        texts = []
        for tag, kv in map(tools.parse_kv_tokens, probe_cmd(f"DIALOG {onset_pid()}")):
            if tag == "CHILD" and tools.decode_hex_utf8(kv.get("class_hex", "")) == "Static":
                texts.append(tools.decode_hex_utf8(kv.get("text_hex", "")))
        text = max(texts, key=len, default="").replace("\r", "")
        tools.append_log(logs, f"Dialog: {what}", text)
        return text

    def press(button: int) -> None:
        lines = probe_cmd(f"DIALOG_PRESS {onset_pid()} {button}")
        gone = probe_cmd(f"WAIT_HIDDEN #32770 {onset_pid()} 5000")
        if "ok=1" not in lines[-1] or not any(ln.startswith("HIDDEN") for ln in gone):
            raise RuntimeError(f"the dialog did not take button {button}: {lines} {gone}")

    def menu(what: str, keys: list[str], name: str | None = None) -> None:
        """Opens the tray menu, moves by `keys`, takes a screenshot and closes it if still open."""
        pid = onset_pid()
        probe_cmd(f"TRAY_OPEN {pid}")
        shown = probe_cmd(f"WAIT_VISIBLE #32768 {pid} 1 40 20 5000")
        if not any(ln.startswith("VISIBLE") for ln in shown):
            raise RuntimeError(f"the tray menu did not open ({what})")
        time.sleep(0.3)
        chosen = bool(keys) and keys[-1] == "ENTER"
        for key in keys:
            if key == "ENTER" and name:
                shot(name, what)
            lines = probe_cmd(f"MENU_KEY {pid} {key}")
            if not any(" ok=1 " in ln for ln in lines):
                raise RuntimeError(f"{key} did not reach the menu ({what}): {lines}")
            time.sleep(0.15)
        if not chosen:
            if name:
                shot(name, what)
            for _ in range(1 + keys.count("RIGHT")):
                probe_cmd(f"MENU_KEY {pid} ESCAPE")
                time.sleep(0.1)
        probe_cmd(f"WAIT_HIDDEN #32768 {pid} 5000")

    def window(page: int, name: str, what: str, press: Any) -> None:
        """Opens Onset's window on a page, takes a screenshot, does `press` in it and closes it."""
        window = tools.OnsetWindow(probe_cmd, onset_pid())
        window.open(page)
        time.sleep(1.0)
        shot(name, what)
        press(window)
        window.close()

    def tap_and_shot(name: str, what: str) -> None:
        """Presses the shortcut for a moment, for what the bar says when no dictation can start."""
        send_key("ESC", "KEY_ESC")
        probe_cmd(f"WAIT_HIDDEN Onset.RecordingBar {onset_pid()} 8000")
        send_key("DOWN", "KEY_DOWN")
        probe_cmd(f"WAIT_VISIBLE Onset.RecordingBar {onset_pid()} 1 100 20 5000")
        time.sleep(0.4)
        shot(name, what)
        send_key("UP", "KEY_UP")

    def send_key(cmd: str, answer: str) -> None:
        keys.send(cmd)
        line, seen = keys.read_until(lambda ln: ln.startswith(answer), 10.0)
        if line is None:
            raise RuntimeError(f"send-key did not answer {cmd}: {seen}")

    def dictate(label: str) -> tuple[str, float]:
        """Holds the key for the whole recording, and returns the pasted text and how long after
        the release it came."""
        for cmd, answer in (("CLEAR", "CLEARED"), ("FOCUS", "FOCUSED")):
            target.send(cmd)
            target.read_until(lambda ln, a=answer: ln.startswith(a), 10.0)
        offset = len(tools.read_log_text(app_log))
        send_key("ESC", "KEY_ESC")
        time.sleep(0.1)
        send_key("DOWN", "KEY_DOWN")
        heard, _ = tools.wait_for_log_pattern(app_log, r"event=dictation\.first_audio\b", 15.0, start_offset=offset)
        if heard is not None:
            time.sleep(speech_secs + 0.7)
        target.drain_nowait()
        released = time.monotonic()
        send_key("UP", "KEY_UP")
        if heard is None:
            tools.append_log(logs, f"{label}: no recording started", tools.read_log_text(app_log)[offset:])
            return "", 0.0
        line, seen = target.read_until(lambda ln: ln.startswith("CHANGED"), 90.0)
        took = time.monotonic() - released
        _, kv = tools.parse_kv_tokens(line or "")
        text = tools.decode_hex_utf8(kv.get("text_hex", "")).strip()
        tools.append_log(logs, f"{label}: pasted after {took:.2f}s", f"{text}\n{seen}")
        probe_cmd(f"WAIT_HIDDEN Onset.RecordingBar {onset_pid()} 8000")
        return text, took

    def settings() -> dict[str, Any]:
        try:
            return json.loads(settings_file.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return {}

    def quit_onset() -> float:
        began = time.monotonic()
        probe_cmd("CLOSE Onset.TrayHost 0")
        gone, _ = tools.wait_procs_gone("Onset.exe", 15.0)
        if not gone:
            raise RuntimeError("Onset did not quit")
        return time.monotonic() - began

    def start_onset(**more: str) -> None:
        offset = len(tools.read_log_text(app_log))
        subprocess.Popen(
            ["wine", str(install_unix / "Onset.exe")], env={**env, **more},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        if "ONSET_TEST_OLD_PROCESSOR" not in more:
            tools.wait_for_log_pattern(app_log, tools.ARMED_PATTERN, 60.0, start_offset=offset)
        if not wait_until(lambda: onset_pid() != 0, 30.0):
            raise RuntimeError("Onset did not start")
        time.sleep(1.0)

    def forget_everything() -> None:
        for name in (shell_log, app_log):
            if name.is_file():
                tools.append_log(logs, f"{name.name} so far", tools.read_log_text(name)[-20000:])
        for folder in data_unix:
            shutil.rmtree(folder, ignore_errors=True)

    def words(text: str) -> list[str]:
        return re.findall(r"[a-z0-9']+", text.lower())

    try:
        for name in ("Onset.exe", "inflect-stt-worker.exe", "inflect-llm-worker.exe"):
            tools.kill_wine_procs(name)
        shutil.rmtree(install_unix, ignore_errors=True)
        forget_everything()
        tools.run_cmd(["wine", "reg", "delete", tools.MIC_NONPACKAGED_REG_KEY, "/v", "Value", "/f"], env=env, timeout=30.0)
        probe = helper("win-probe.exe", "--interactive", ready="PROBE_READY")
        keys = helper("send-key.exe", "--interactive", ready="SEND_KEY_READY")

        # === 1. Setup, with its pages ===
        setup = subprocess.Popen(
            ["wine", str(installer)], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
        probe_cmd("WAIT_VISIBLE #32770 0 1 300 200 60000", 75.0)
        time.sleep(1.5)

        def setup_button() -> None:
            # Next, Install and Finish are all button 1 of the setup window, the only dialog now.
            probe_cmd("DIALOG_PRESS 0 1")

        setup_button()
        wait_until(lambda: (install_unix / "Uninstall.exe").exists(), 180.0)
        time.sleep(3.0)
        shot("1-setup-done", "the last page of setup")
        setup_button()
        checks.check(setup.wait(timeout=60) == 0, "1: setup ends with code 0")
        checks.check(wait_until(lambda: onset_pid() != 0, 60.0), "1: setup starts Onset")
        first_pid = onset_pid()

        # === 2. The question, a No, and the next start ===
        text = dialog("the first question", 30.0)
        checks.check("528 MB" in text and text.endswith("Download it now?"), "2: Onset asks for the speech model once, with its size", text[:60])
        shot("2-question", "the first question")
        press(NO)
        time.sleep(1.0)
        checks.check(server.requests == [], "2: nothing was asked from the internet before a Yes")
        tap_and_shot("3-no-model", "the shortcut without a model")
        quit_onset()
        start_onset()
        checks.check(dialog("the start after a No", 4.0) == "", "2: a No is not asked again at the next start")
        checks.check(server.requests == [], "2: the next start downloads nothing")

        # === 3. The button on the first page, a quit in the middle, a lost connection, and the model ===
        server.plan = [(0.31, "wait"), (0.62, "close"), (1.0, "end")]
        # 6 is the button of the only notice on an empty History page.
        window(1, "4-window-no-model", "the window without a model", lambda w: w.press(6))
        checks.check(server.stopped_at.wait(120), "3: the button in the window starts the download", f"{len(server.requests)} requests")
        time.sleep(1.5)
        menu("the menu while it downloads", [], "5-menu-downloading")
        tap_and_shot("6-key-while-downloading", "the shortcut while it downloads")
        took = quit_onset()
        checks.check(took < 6.0, "3: Onset quits at once while the server is silent", f"{took:.1f}s")
        server.go_on.set()
        have = part.stat().st_size if part.is_file() else 0
        checks.check(have > server.size // 4, "3: what came is kept", f"{have} bytes")
        start_onset()
        checks.check(wait_until(lambda: len(server.requests) >= 2, 20.0), "3: the next start takes it up by itself")
        checks.check(len(server.requests) >= 2 and server.requests[1]["start"] == have, "3: it goes on where it stopped", f"Range from {server.requests[-1]['start']}, had {have}")
        first_pid = onset_pid()
        lost, _ = tools.wait_for_log_pattern(shell_log, r"\[models\] download of .* ended", 120.0)
        time.sleep(0.5)
        shot("7-connection-lost", "the bar when the connection is lost")
        menu("the menu after a lost connection", [], "8-menu-connection-lost")
        checks.check(lost is not None, "3: a lost connection ends the download with a word in the log")
        checks.check(wait_until(lambda: len(server.requests) >= 3, 90.0), "3: it is tried again without a click")
        text = dialog("the first words", 180.0)
        checks.check(server.requests[-1]["start"] > have, "3: and goes on where the connection was lost", f"{[r['start'] for r in server.requests]}")
        sent = sum(r["sent"] for r in server.requests)
        checks.check(sent < server.size * 1.1, "3: nearly nothing was sent twice", f"{sent} of {server.size} bytes")
        checks.check("Hold Right Ctrl and speak" in text and "near the clock" in text, "3: the first words say how to dictate and where Onset is", text[:60])
        shot("9-first-words", "the first words")
        press(OK)
        checks.check(settings().get("speech_model") == "cohere-transcribe-2.0-nano", "3: the model is set", str(settings().get("speech_model")))
        checks.check(onset_pid() == first_pid, "3: Onset did not restart")
        names = {k.lower() for r in server.requests for k in r["headers"]}
        agents = {r["headers"].get("User-Agent") for r in server.requests}
        checks.check(names <= {"host", "user-agent", "accept", "accept-encoding", "range"}, "3: a request carries nothing about the person", f"{sorted(names)} {agents}")

        # === 4. The first dictation ===
        target = helper("paste-target.exe", ready="READY")
        text, _ = dictate("4: the first dictation")
        checks.check(words(text) == words(expected), "4: holding the key and speaking pastes the right words", repr(text))
        checks.check(onset_pid() == first_pid, "4: in the process that asked for the model")

        # === 5. Another shortcut, from the Settings page ===
        # 9 is "Hold to talk", under the three tabs. F8 is the fourth of its keys.
        window(5, "10-window-settings", "the Settings page", lambda w: w.choose(9, 4))
        checks.check(wait_until(lambda: (settings().get("hotkey") or {}).get("key") == "F8", 5.0), "5: F8 is saved as the shortcut", str(settings().get("hotkey")))
        time.sleep(0.4)
        shot("11-new-shortcut", "the bar names the new shortcut")
        # Held for less than 5 s: after that, Wine drops the release (see step 6c).
        offset = len(tools.read_log_text(app_log))
        send_key("ESC", "KEY_ESC")
        send_key("DOWN", "KEY_DOWN")
        time.sleep(2.0)
        send_key("UP", "KEY_UP")
        time.sleep(0.3)
        checks.check("event=dictation.started" not in tools.read_log_text(app_log)[offset:], "5: the old key starts nothing")
        send_key("KEY F8", "KEY_SET")
        text, _ = dictate("5: F8")
        checks.check(words(text) == words(expected), "5: F8 starts the next dictation", repr(text))

        # === 5b. The speech helper ends while it finishes a dictation ===
        # A fast PC has the words before the key is up, and then there is nothing left to end in.
        # Here the helper hears the words only once Onset asks for them, and at 5% of one processor.
        quit_onset()
        start_onset(INFLECT_STT_NO_DECODE_AHEAD="1", INFLECT_STT_NO_LIVE_PREVIEW="1")
        target.send("CLEAR")
        target.read_until(lambda ln: ln.startswith("CLEARED"), 10.0)
        target.send("SEED_CLIP " + "before the failure".encode().hex())
        target.read_until(lambda ln: ln.startswith("CLIP_SET"), 10.0)
        target.send("FOCUS")
        target.read_until(lambda ln: ln.startswith("FOCUSED"), 10.0)
        offset = len(tools.read_log_text(app_log))
        send_key("ESC", "KEY_ESC")
        send_key("DOWN", "KEY_DOWN")
        tools.wait_for_log_pattern(app_log, r"event=dictation\.first_audio\b", 15.0, start_offset=offset)
        time.sleep(speech_secs)
        helper_before = {pid for pid, _ in tools.find_wine_procs("inflect-stt-worker.exe")}
        group = "/sys/fs/cgroup/onset-slow"
        slow = [f"mkdir -p {group}", f"echo '5000 100000' > {group}/cpu.max"]
        slow += [f"echo {pid} > {group}/cgroup.procs" for pid in helper_before]
        rc, _, err, _ = tools.run_cmd(["sudo", "-n", "sh", "-c", " && ".join(slow)], timeout=20.0)
        checks.check(bool(helper_before) and rc == 0, "5b: the helper is slowed down", err)
        time.sleep(0.7)
        target.drain_nowait()
        send_key("UP", "KEY_UP")
        released, _ = tools.wait_for_log_pattern(app_log, r"event=dictation\.released\b", 5.0, start_offset=offset)
        # By now Onset has sent the last sound and asked for the words. A helper that ends before
        # that costs nothing: a new one hears the recording again, and the words are pasted.
        time.sleep(1.5)
        tools.kill_wine_procs("inflect-stt-worker.exe")
        failed, _ = tools.wait_for_log_pattern(app_log, r"event=dictation\.failed .*stage=transcribing", 10.0, start_offset=offset)
        checks.check(released is not None and failed is not None, "5b: the helper ended while it finished a dictation", str(failed))
        time.sleep(0.4)
        shot("25-helper-ended", "the bar when the speech helper ended")
        entry: dict[str, Any] = {}

        def saved() -> bool:
            lines = tools.read_log_text(local_unix / "Onset" / "history.jsonl").splitlines()
            entry.clear()
            entry.update(json.loads(lines[-1]) if lines else {})
            return entry.get("status") == {"not_pasted": "delivery_failed"}

        checks.check(wait_until(saved, 60.0), "5b: its words are saved in History as not pasted", str(entry.get("status")))
        checks.check(words(entry.get("final_text", "")) == words(expected), "5b: all of them", repr(entry.get("final_text")))
        line, _ = target.read_until(lambda ln: ln.startswith("CHANGED"), 3.0)
        checks.check(line is None, "5b: nothing is pasted, not even later", str(line))
        helper_after = {pid for pid, _ in tools.find_wine_procs("inflect-stt-worker.exe")}
        checks.check(bool(helper_after) and not helper_after & helper_before, "5b: a new helper runs", f"{helper_before} {helper_after}")

        def clipboard() -> str:
            target.send("READ_CLIP")
            line, _ = target.read_until(lambda ln: ln.startswith("CLIP "), 10.0)
            return tools.decode_hex_utf8(tools.parse_kv_tokens(line or "")[1].get("text_hex", ""))

        checks.check(clipboard() == "before the failure", "5b: the clipboard is left alone")
        # 1 Status, 2 the newest dictation.
        menu("the menu with the words that were not pasted", ["DOWN", "DOWN", "ENTER"], "26-menu-not-pasted")
        checks.check(wait_until(lambda: words(clipboard()) == words(expected), 5.0), "5b: the tray's recent list has them, and choosing them copies them")
        text, _ = dictate("5b: after the failure")
        checks.check(words(text) == words(expected), "5b: the next dictation pastes", repr(text))
        text = tools.read_log_text(app_log)[offset:]
        checks.check("kept_audio_dropped" not in text and not any(w in text for w in ("final_text", expected[:20])), "5b: the log has none of the words")
        quit_onset()
        start_onset()

        # === 5c. A dictation while the window is open ===
        open_window = tools.OnsetWindow(probe_cmd, onset_pid())
        open_window.open(1)
        offset = len(tools.read_log_text(app_log))
        text, _ = dictate("5c: with the window open")
        checks.check(words(text) == words(expected), "5c: a dictation pastes with the window open on History", repr(text))
        polish = re.search(r"dictation\.polished .*polish_ms=(\d+)", tools.read_log_text(app_log)[offset:])
        checks.check(polish is not None and int(polish[1]) < 200, "5c: and is not slowed after the words were there", polish[0] if polish else "")
        shot("27-window-after-dictation", "the open window after a dictation")
        target.send("SEED_CLIP " + "before the copy".encode().hex())
        target.read_until(lambda ln: ln.startswith("CLIP_SET"), 10.0)
        # Above the dictations are 6, the search. 7 is the newest dictation, 8 copies it.
        open_window.press(8)
        checks.check(wait_until(lambda: words(clipboard()) == words(expected), 5.0), "5c: the new dictation is there, and its button copies it")
        shot("28-window-copied", "the window after the copy")
        open_window.close()

        # === 6. Professional without the rewriting model ===
        # Two dictations now, so 5 is Mode.
        menu("choose Professional", ["DOWN"] * 5 + ["RIGHT", "DOWN", "DOWN", "ENTER"], "12-menu-mode")
        checks.check(wait_until(lambda: settings().get("mode") == "professional", 5.0), "6: Professional is saved", str(settings().get("mode")))
        offset = len(tools.read_log_text(app_log))
        text, _ = dictate("6: Professional")
        checks.check(words(text) == words(expected), "6: Professional without the rewriting model pastes the clean words", repr(text))
        after = tools.read_log_text(app_log)[offset:]
        # The time after the words were there. The recognizer itself takes 1 to 6 s in this VM.
        polish = re.search(r"dictation\.polished .*polish_ms=(\d+)", after)
        checks.check(polish is not None and int(polish[1]) < 200, "6: and does not wait for it", polish[0] if polish else after[-300:])
        checks.check("event=error" not in after and "dictation.failed" not in after, "6: and logs no error")
        # 6 removes the speech model, 7-9 download the others, 10 downloads the rewriting model.
        before = len(server.requests)
        window(4, "13-window-models", "the Models page", lambda w: time.sleep(1.0))
        checks.check(len(server.requests) == before, "6: looking at the models downloads none")
        window(4, "14-window-models-again", "the Models page once more", lambda w: w.press(10))
        asked = wait_until(lambda: len(server.requests) > before, 20.0)
        path = server.requests[-1]["path"]
        checks.check(asked and "qwen2.5-1.5b" in path.lower(), "6: its button asks for the rewriting model", path)

        # === 7. Microphones ===
        quit_onset()
        real_mic = {**env}
        env.pop("INFLECT_AUDIO_WAV")
        start_onset()
        checks.check(dialog("a later start", 3.0) == "", "7: the first words do not come again")
        tap_and_shot("15-no-microphone", "the shortcut without a microphone")
        said, _ = tools.wait_for_log_pattern(app_log, r"No microphone found", 5.0)
        checks.check(said is not None, "7: a PC without a microphone says so")
        rc, _, err, _ = tools.run_cmd(
            ["wine", "reg", "add", tools.MIC_NONPACKAGED_REG_KEY, "/v", "Value", "/t", "REG_SZ", "/d", "Deny", "/f"], env=env, timeout=30.0
        )
        opened = scratch / "opened.txt"
        tools.run_cmd(["wine", "reg", "add", r"HKCR\ms-settings", "/v", "URL Protocol", "/d", "", "/f"], env=env, timeout=30.0)
        tools.run_cmd(
            ["wine", "reg", "add", r"HKCR\ms-settings\shell\open\command", "/ve", "/d",
             r'cmd.exe /c echo %1> C:\onset-fresh\opened.txt', "/f"], env=env, timeout=30.0
        )
        checks.check(rc == 0, "7: Windows' microphone switch is off", err)
        def settings_page_opened(what: str) -> None:
            wait_until(opened.is_file, 15.0)
            page = opened.read_text(errors="replace") if opened.is_file() else ""
            checks.check("ms-settings:privacy-microphone" in page, f"7: {what} opens Windows' microphone page", page)

        tap_and_shot("16-microphone-off", "the shortcut with the microphone switched off")
        clicked = probe_cmd(f"BAR_CLICK {onset_pid()}")
        checks.check("END ok=1" in clicked, "7: the bar has a button when the microphone is off", str(clicked))
        settings_page_opened("the button on the bar")
        gone = probe_cmd(f"WAIT_HIDDEN Onset.RecordingBar {onset_pid()} 2000")
        checks.check(any(ln.startswith("HIDDEN") for ln in gone), "7: the bar leaves when its button was used", str(gone))
        opened.unlink(missing_ok=True)
        # Above the dictations are 6, the search, and 7, the button of the notice.
        window(1, "17-window-microphone-off", "the window with the microphone switched off", lambda w: w.press(7))
        settings_page_opened("the button in the window")
        tools.run_cmd(["wine", "reg", "delete", tools.MIC_NONPACKAGED_REG_KEY, "/v", "Value", "/f"], env=env, timeout=30.0)
        menu("the menu after the switch is on again", [], "18-menu-microphone-on")
        quit_onset()
        env.update(real_mic)

        # === 8. A processor that cannot run it ===
        forget_everything()
        before = len(server.requests)
        start_onset(ONSET_TEST_OLD_PROCESSOR="1")
        text = dialog("an old processor", 15.0)
        checks.check("processor cannot run Onset" in text, "8: a PC that cannot run Onset is told so", text[:60])
        shot("19-old-processor", "a processor without AVX2")
        press(OK)
        menu("the menu on an old processor", [], "20-menu-old-processor")
        checks.check(len(server.requests) == before and not tools.find_wine_procs("inflect-stt-worker.exe"), "8: nothing is downloaded and no helper starts")
        quit_onset()

        # === 9. No internet, and no space ===
        forget_everything()
        start_onset(ONSET_TEST_MODELS="http://127.0.0.1:9")
        dialog("the question without internet", 15.0)
        press(YES)
        text = dialog("no internet", 40.0)
        checks.check("No answer came from the internet" in text, "9: without internet the person is told", text[:80])
        shot("21-no-internet", "no internet")
        press(OK)
        menu("the menu without internet", ["DOWN", "DOWN"], "22-menu-no-internet")
        quit_onset()

        forget_everything()
        small_disk.mkdir(exist_ok=True)
        rc, _, err, _ = tools.run_cmd(["sudo", "-n", "mount", "-t", "tmpfs", "-o", "size=100m,mode=0777", "tmpfs", str(small_disk)], timeout=20.0)
        if checks.check(rc == 0, "9: a disk with 100 MB is there", err):
            before = len(server.requests)
            start_onset(INFLECT_MODELS_DIR=r"C:\onset-small")
            dialog("the question on a full disk", 15.0)
            press(YES)
            text = dialog("a full disk", 20.0)
            checks.check("free disk space" in text, "9: a full disk is said with what is needed and what is there", text[:120])
            checks.check(len(server.requests) == before, "9: and nothing was downloaded")
            shot("23-full-disk", "a full disk")
            press(OK)
            quit_onset()

        # === 10. Only when asked for: what ships, from the real address ===
        if real_installer is not None:
            forget_everything()
            env.pop("ONSET_TEST_MODELS")
            before = len(server.requests)
            # Onset, which setup starts, would keep a pipe open.
            rc = subprocess.run(
                ["wine", str(real_installer), "/S"], env=env, timeout=180.0,
                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            ).returncode
            checks.check(rc == 0, "10: the real setup program ends with code 0", f"rc={rc}")
            dialog("the shipped Onset's question", 60.0)
            press(YES)
            began = time.monotonic()
            text = dialog("the shipped Onset's first words", 1500.0)
            took = time.monotonic() - began
            checks.check("Hold Right Ctrl and speak" in text, "10: the shipped Onset downloaded the model from its real address", f"{took:.0f}s")
            shot("24-real-download", "the first words after the real download")
            press(OK)
            got = local_unix / "Onset" / "models" / MODEL_FILE
            checks.check(got.is_file() and tools.sha256_file(got) == tools.sha256_file(model), "10: it is the same file as the one on the server here")
            checks.check(len(server.requests) == before, "10: and none of it came from there")
            send_key("KEY RCTRL", "KEY_SET")
            text, _ = dictate("10: the shipped Onset")
            checks.check(words(text) == words(expected), "10: and it dictates", repr(text))
            quit_onset()
    except Exception as exc:  # noqa: BLE001
        checks.check(False, "the step ran to the end without a runner error", repr(exc))
        try:
            shot("failed", "the display when the step stopped")
        except Exception:  # noqa: BLE001
            pass
    finally:
        tools.append_log(logs, "Requests", json.dumps(server.requests, indent=1))
        tools.append_log(logs, "onset-crash.log", tools.read_log_text(shell_log))
        tools.append_log(logs, "inflect.log", tools.read_log_text(app_log)[-20000:])
        for proc in helpers:
            proc.close()
        for name in ("Onset.exe", "inflect-stt-worker.exe", "inflect-llm-worker.exe", installer.name):
            tools.kill_wine_procs(name)
        server.close()
        tools.run_cmd(["sudo", "-n", "umount", str(small_disk)], timeout=20.0)
        tools.run_cmd(["wine", "reg", "delete", r"HKCR\ms-settings", "/f"], env=env, timeout=30.0)
        tools.run_cmd(["wine", "reg", "delete", tools.MIC_NONPACKAGED_REG_KEY, "/v", "Value", "/f"], env=env, timeout=30.0)
        tools.run_cmd(["wine", "reg", "delete", tools.UNINSTALL_KEY, "/f"], env=env, timeout=30.0)
        tools.run_cmd(["wine", "reg", "delete", tools.RUN_KEY, "/v", "Onset", "/f"], env=env, timeout=30.0)
        for folder in (install_unix, *data_unix, scratch, small_disk):
            shutil.rmtree(folder, ignore_errors=True)
    return finish()
