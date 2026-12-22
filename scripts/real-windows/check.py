#!/usr/bin/env python3
"""Proves the shipped setup program and app on a real Windows machine, from the first page of
setup to the uninstall, and measures the time from releasing the key to the text.

    python scripts/real-windows/check.py --setup Onset-Setup.exe --helpers <folder> --out <folder>

`.github/workflows/windows-real-check.yml` runs it on a machine of GitHub. It needs an account
that never had Onset, and stops at once when it finds one that has. It types, clicks and installs
on the desktop it runs on. `--helpers` holds paste-target.exe, send-key.exe and win-probe.exe,
built from `scripts/wine/*.c`, which the Wine check uses too.

Each part says pass, fail or "not possible on this machine". A machine that takes no simulated
key, gives no window the focus or has no microphone is not Onset's fault, so the part "machine"
tries keys, focus and a paste without Onset first, and what does not work there is never called
a fail later. A part that fails does not stop the ones after it. Everything that helps to find a
fault is printed, so the log is enough.

Ways this could pass when Onset is broken, and how each is closed:
1. Text of an earlier dictation counts for this one. -> The box is emptied and read back before
   each one, and the text must come after the release.
2. The model was there before. -> The account is empty, and `INFLECT_*` of the caller is dropped.
3. Nobody asked for the model, and the check put it there itself. -> It does that only after the
   part about the first start failed, so that the times are still measured.
4. A menu click hit nothing. -> Each choice is checked by what it did.
"""

from __future__ import annotations

import argparse
import ctypes
import datetime as dt
import importlib.util
import json
import math
import os
import re
import shutil
import statistics
import struct
import subprocess
import sys
import time
import traceback
import wave
import winreg
from pathlib import Path
from typing import Any, Callable

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path[:0] = [str(HERE), str(HERE.parent / "wine")]
import win32  # noqa: E402


def load_wine_tools() -> Any:
    """The Wine check's own helpers: the line protocol of the helper programs and the log reader."""
    spec = importlib.util.spec_from_file_location("wine_tools", HERE.parent / "wine" / "run-checks-in-vm.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


tools = load_wine_tools()

APP_DATA, LOCAL, TEMP = (Path(os.environ[name]) for name in ("APPDATA", "LOCALAPPDATA", "TEMP"))
INSTALL = LOCAL / "Programs" / "Onset"
DATA = (APP_DATA / "Onset", LOCAL / "Onset")
START_MENU = APP_DATA / "Microsoft" / "Windows" / "Start Menu" / "Programs"
APP_LOG, SHELL_LOG = (LOCAL / "Onset" / "logs" / name for name in ("inflect.log", "onset-crash.log"))
MODEL_ID = "cohere-transcribe-2.0-nano"
PROGRAMS = ("Onset.exe", "inflect.exe", "inflect-stt-worker.exe", "inflect-llm-worker.exe")
UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Onset"
RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
YES, NO, OK = 6, 7, 1
TARGET_MS = 250  # docs/ARCHITECTURE.md, "Latency and resource budget"
# The first two after the install are shown one by one: the first may have to wait for something
# that is there from then on.
FIRST, SECOND = "The first dictation after the install", "The second one"

WINE = win32.is_wine()
STARTED = time.monotonic()


def say(text: str = "") -> None:
    print(f"[{time.monotonic() - STARTED:7.1f}] {text}" if text else "", flush=True)


class NotPossible(Exception):
    """This machine cannot show it. Not a fault of Onset."""


class Part:
    def __init__(self, name: str) -> None:
        self.name = name
        self.lines: list[tuple[str, str]] = []  # "pass", "fail", "n/a" or "note", and the words

    def _add(self, mark: str, what: str, detail: Any = "") -> None:
        text = f"{what} ({detail})" if detail != "" else what
        self.lines.append((mark, text))
        say(f"{mark.upper():5} {text}")
        if mark in ("fail", "n/a") and not WINE:
            kind = "error" if mark == "fail" else "warning"
            print(f"::{kind} title={self.name}::{text}".replace("\n", " "), flush=True)

    def check(self, ok: Any, what: str, detail: Any = "") -> bool:
        self._add("pass" if ok else "fail", what, detail)
        return bool(ok)

    def note(self, what: str, detail: Any = "") -> None:
        self._add("note", what, detail)

    def not_possible(self, what: str, detail: Any = "") -> None:
        self._add("n/a", what, detail)

    @property
    def status(self) -> str:
        marks = {mark for mark, _ in self.lines}
        return "FAIL" if "fail" in marks else "pass" if "pass" in marks else "not possible"


def wait_until(ready: Callable[[], Any], timeout: float, every: float = 0.1) -> bool:
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        if ready():
            return True
        time.sleep(every)
    return bool(ready())


def powershell(script: str, timeout: float = 90.0) -> str:
    """What Windows PowerShell prints. Empty when it fails, which it always does under Wine."""
    try:
        done = subprocess.run(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
            capture_output=True, text=True, errors="replace", timeout=timeout, stdin=subprocess.DEVNULL,
        )
    except (OSError, subprocess.TimeoutExpired) as err:
        say(f"powershell: {err!r}")
        return ""
    if done.stderr.strip():
        say(f"powershell: {done.stderr.strip()[:500]}")
    return done.stdout.strip()


def registry(key: str, name: str) -> Any:
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as opened:
            return winreg.QueryValueEx(opened, name)[0]
    except OSError:
        return None


def words(text: str) -> list[str]:
    return re.findall(r"[a-z0-9']+", text.lower())


class Clip:
    """The recording that stands in for the microphone, with 8 s of silence after it."""

    def __init__(self, given: Path | None, scratch: Path) -> None:
        self.text = (REPO / "fixtures" / "normal-pace.txt").read_text(encoding="utf-8").strip()
        self.wav = scratch / "speech.wav"
        spoken = given
        self.source = "the macOS voice Samantha at 185 words per minute, as in fixtures/generate.sh"
        self.exact = True
        if spoken is None or not spoken.is_file():
            # Nobody has seen what Onset makes of this voice, so only the words must be right.
            self.exact = False
            self.source = "a Windows voice"
            spoken = scratch / "spoken.wav"
            say(powershell(
                "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer;"
                "'voices: ' + (($s.GetInstalledVoices() | % { $_.VoiceInfo.Name }) -join ', ');"
                "$f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, Sixteen, Mono;"
                f"$s.SetOutputToWaveFile('{spoken}', $f); $s.Speak('{self.text}'); $s.Dispose()"
            ))
            if not spoken.is_file():
                raise NotPossible("there is no clip and this machine has no voice to make one")
        tools.create_padded_wav(spoken, self.wav)
        with wave.open(str(spoken), "rb") as rd:
            rate = rd.getframerate()
            samples = struct.unpack(f"<{rd.getnframes()}h", rd.readframes(rd.getnframes()))
        step = rate // 100
        loud = [max(map(abs, samples[i : i + step])) for i in range(0, len(samples) - step, step)]
        # Where the last word ends: the last 10 ms that is louder than a fiftieth of the loudest.
        self.ends = (max(i for i, peak in enumerate(loud) if peak > max(loud) / 50) + 1) / 100


class Check:
    def __init__(self, args: argparse.Namespace) -> None:
        self.setup: Path = args.setup.resolve()
        self.helpers_dir: Path = args.helpers.resolve()
        self.out: Path = args.out.resolve()
        self.about = json.loads(args.about.read_text(encoding="utf-8")) if args.about else {}
        self.scratch = self.out / "scratch"
        self.scratch.mkdir(parents=True, exist_ok=True)
        self.parts: list[Part] = []
        self.part = Part("")
        self.machine_facts: list[tuple[str, str]] = []
        self.shots: list[str] = []
        self.runs: list[dict[str, Any]] = []
        self.helpers: list[Any] = []
        self.probe: Any = None
        self.keys: Any = None
        self.target: Any = None
        self.target_hwnd = 0
        self.can_type = self.can_focus = self.can_paste = False
        self.bar: dict[str, Any] = {}
        self.clip: Clip | None = None
        self.given_clip: Path | None = args.clip
        self.rounds: int = args.rounds
        self.env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("INFLECT_", "ONSET_"))}
        self.env["INFLECT_HOTKEY_ACCEPT_INJECTED"] = "1"

    # --- Running the parts and the report -----------------------------------------------------

    def run(self, name: str, work: Callable[[Part], None]) -> None:
        self.part = part = Part(name)
        self.parts.append(part)
        print("::group::" + name if not WINE else f"\n== {name}", flush=True)
        try:
            work(part)
        except NotPossible as why:
            part.not_possible(str(why))
        except Exception as err:  # noqa: BLE001
            part.check(False, "the check ran to the end of this part", repr(err))
            say(traceback.format_exc())
            say(win32.desktop())
            self.shot(f"stopped-{len(self.parts)}")
        print("::endgroup::" if not WINE else "", flush=True)
        say(f"{part.status}: {name}")
        self.keep_logs()
        self.report()

    def report(self) -> None:
        marks = {"pass": "✅ pass", "FAIL": "❌ **fail**", "not possible": "➖ not possible on this machine"}
        lines = ["# Onset on real Windows", ""]
        lines += [f"**{name}:** {value}  " for name, value in self.machine_facts]
        lines += ["", *self.times_table(), "## Parts", "", "| Part | Result | What did not pass |", "|---|---|---|"]
        for part in self.parts:
            open_points = [f"{mark}: {text}" for mark, text in part.lines if mark in ("fail", "n/a")]
            cell = "<br>".join(point.replace("|", "\\|").replace("\n", " ")[:400] for point in open_points)
            lines.append(f"| {part.name} | {marks[part.status]} | {cell} |")
        lines += ["", "## All checks", ""]
        for part in self.parts:
            lines += [f"<details><summary>{part.name}</summary>", "", "```"]
            lines += [f"{mark:5} {text}" for mark, text in part.lines] + ["```", "</details>", ""]
        lines += ["Pictures and logs are in the artifact `onset-on-windows`: " + ", ".join(self.shots), ""]
        (self.out / "summary.md").write_text("\n".join(lines), encoding="utf-8")
        result = {
            "setup": self.about, "machine": dict(self.machine_facts), "dictations": self.runs,
            "parts": [{"name": p.name, "status": p.status, "lines": p.lines} for p in self.parts],
        }
        (self.out / "result.json").write_text(json.dumps(result, indent=1), encoding="utf-8")

    def times_table(self) -> list[str]:
        if not self.runs:
            return []
        columns = (
            ("Release to text in the box", "box_ms"), ("Release to paste, Onset's own clock", "release_to_insert_ms"),
            ("Recognition", "stt_ms"), ("Delivery", "deliver_ms"), ("Key down to first sample", "first_sample_ms"),
        )
        lines = ["## Release to paste", "", "In ms. For more than one dictation: median / p90 / max. The project's "
                 f"target is {TARGET_MS} ms.", "", "| Released | n | " + " | ".join(name for name, _ in columns) + " |",
                 "|---|---|" + "---|" * len(columns)]
        for name in dict.fromkeys(run["series"] for run in self.runs):
            runs = [run for run in self.runs if run["series"] == name]
            cells = []
            for _, field in columns:
                values = [run[field] for run in runs if run.get(field) is not None]
                shown = summary_of(values) if len(runs) > 1 else values
                cells.append(" / ".join(f"{v:.0f}" for v in shown) or "none")
            slow = " ⚠️ **slower than the target**" if self.is_slow(runs) else ""
            lines.append(f"| {name}{slow} | {len(runs)} | " + " | ".join(cells) + " |")
        note = "The text box is read with a clock that ticks every 10 to 16 ms. Onset's own clock is exact."
        return [*lines, "", note + (" **These ran under Wine, so they say nothing about speed.**" if WINE else ""), ""]

    @staticmethod
    def is_slow(runs: list[dict[str, Any]]) -> bool:
        values = [run["release_to_insert_ms"] for run in runs if run.get("release_to_insert_ms") is not None]
        return bool(values) and statistics.median(values) > TARGET_MS

    def shot(self, name: str) -> None:
        path = self.out / f"{len(self.shots) + 1:02}-{name}.png"
        try:
            width, height, colours = win32.screenshot(path)
        except Exception as err:  # noqa: BLE001
            self.part.not_possible(f"a picture of the screen for {name}", repr(err))
            return
        self.shots.append(path.name)
        say(f"picture {path.name}: {width}x{height}, {colours} colours")
        if colours < 3:
            self.part.not_possible(f"{path.name} shows something", "the screen is blank")

    def keep_logs(self) -> None:
        """Copies what Onset and setup wrote. An uninstall may delete it."""
        folder = self.out / "logs"
        folder.mkdir(exist_ok=True)
        files = [APP_LOG, SHELL_LOG, DATA[0] / "settings.json", LOCAL / "Onset" / "history.jsonl"]
        for file in (*files, TEMP / "Onset-Setup.log", TEMP / "Onset-Uninstall.log"):
            if file.is_file():
                try:
                    shutil.copyfile(file, folder / f"{len(self.parts):02}-{file.name}")
                except OSError as err:
                    say(f"could not copy {file.name}: {err}")

    # --- The helper programs ------------------------------------------------------------------

    def helper(self, name: str, *args: str) -> Any:
        proc = tools.LineProcess([str(self.helpers_dir / name), *args], self.env, name)
        self.helpers.append(proc)
        return proc

    def ask_probe(self, command: str, timeout: float = 20.0) -> list[str]:
        self.probe.send(command)
        end, lines = self.probe.read_until(lambda ln: ln.startswith("END"), timeout)
        if end is None:
            raise RuntimeError(f"win-probe did not answer {command!r}: {lines} {self.probe.stderr_lines}")
        return lines

    def is_visible(self, cls: str, pid: int, width: int, height: int, timeout: float) -> bool:
        lines = self.ask_probe(f"WAIT_VISIBLE {cls} {pid} 1 {width} {height} {int(timeout * 1000)}", timeout + 15)
        return any(ln.startswith("VISIBLE") for ln in lines)

    def is_hidden(self, cls: str, pid: int, timeout: float) -> bool:
        lines = self.ask_probe(f"WAIT_HIDDEN {cls} {pid} {int(timeout * 1000)}", timeout + 15)
        return any(ln.startswith("HIDDEN") for ln in lines)

    def ask_target(self, command: str, answer: str) -> dict[str, str]:
        self.target.send(command)
        line, seen = self.target.read_until(lambda ln: ln.startswith(answer), 10.0)
        if line is None:
            raise RuntimeError(f"paste-target did not answer {command}: {seen}")
        return tools.parse_kv_tokens(line)[1]

    def press_shortcut(self, command: str) -> int:
        """DOWN or UP of the shortcut. Returns the tick at which Windows took it."""
        self.keys.send(command)
        line, seen = self.keys.read_until(lambda ln: ln.startswith("KEY_"), 10.0)
        values = tools.parse_kv_tokens(line or "")[1]
        if values.get("rc") != "0":
            raise NotPossible(f"Windows refused the simulated key: {seen}")
        return int(values["tick"])

    def start_target(self) -> bool:
        """Opens the small text box in front of everything. It gives up when it has no focus
        after 3 s, so this helps it meanwhile."""
        for attempt in range(1, 4):
            self.target = self.helper("paste-target.exe")
            until, how = time.monotonic() + 6, "by itself"
            while time.monotonic() < until:
                line, _ = self.target.read_until(lambda ln: ln.startswith(("READY", "FOCUS_FAILED")), 0.4)
                if line and line.startswith("READY"):
                    self.target_hwnd = int(tools.parse_kv_tokens(line)[1]["hwnd"], 16)
                    say(f"the text box has the focus, {how}")
                    return True
                if line:
                    say(f"attempt {attempt}: {line}")
                    break
                for hwnd in win32.windows("OnsetWinePasteTarget")[:1]:
                    how = win32.bring_to_front(hwnd) or how
        return False

    def focus_target(self) -> bool:
        state = self.ask_target("FOCUS", "FOCUSED")
        if state["is_fg"] != "1":
            say(f"the text box lost the foreground to {win32.describe(win32.user32.GetForegroundWindow())}")
            win32.bring_to_front(self.target_hwnd)
            state = self.ask_target("FOCUS", "FOCUSED")
        return state["is_fg"] == "1" and state["is_edit_focus"] == "1"

    # --- Onset --------------------------------------------------------------------------------

    def onset_pid(self) -> int:
        found = [kv for tag, kv in map(tools.parse_kv_tokens, self.ask_probe("LIST Onset.TrayHost 0")) if tag == "WIN"]
        return int(found[0]["pid"]) if len(found) == 1 else 0

    def onset_hwnd(self) -> int:
        found = [kv for tag, kv in map(tools.parse_kv_tokens, self.ask_probe("LIST Onset.TrayHost 0")) if tag == "WIN"]
        return int(found[0]["hwnd"], 16) if found else 0

    def dialog(self, pid: int, timeout: float) -> str:
        """The text of the message box that is open, or nothing."""
        if not self.is_visible("#32770", pid, 100, 60, timeout):
            return ""
        time.sleep(0.4)
        texts = [""]
        for tag, kv in map(tools.parse_kv_tokens, self.ask_probe(f"DIALOG {pid}")):
            if tag == "CHILD" and tools.decode_hex_utf8(kv.get("class_hex", "")) == "Static":
                texts.append(tools.decode_hex_utf8(kv.get("text_hex", "")))
        text = max(texts, key=len).replace("\r", "")
        say("the dialog says:\n    " + text.replace("\n", "\n    "))
        return text

    def press(self, pid: int, button: int, worked: Callable[[], bool] | None = None) -> None:
        """Presses a button of the dialog. A dialog that is not in front may ignore the message
        that stands for a click, so a real click and the button's command come after it."""
        dialogs = win32.windows("#32770", pid)
        if not dialogs:
            raise RuntimeError(f"no dialog to press {button} in")
        window = dialogs[0]
        done = worked or (lambda: window not in win32.windows("#32770", pid))

        def message() -> None:
            self.ask_probe(f"DIALOG_PRESS {pid} {button}")

        def mouse() -> None:
            win32.bring_to_front(window)
            win32.click(*win32.middle(win32.rect_of(win32.user32.GetDlgItem(window, button))))

        def command() -> None:
            win32.user32.PostMessageW(window, 0x0111, button, 0)

        for way in (message, mouse, command):
            way()
            # A window that is gone took the press, and what it does then may last a while.
            if wait_until(done, 4.0) or (window not in win32.windows("#32770", pid) and wait_until(done, 30)):
                say(f"button {button}: pressed by {way.__name__}")
                return
        raise RuntimeError(f"button {button} did nothing: {win32.desktop()}")

    def quit_onset(self) -> None:
        self.ask_probe("CLOSE Onset.TrayHost 0")
        if not wait_until(lambda: not win32.processes("Onset.exe"), 20):
            raise RuntimeError("Onset did not quit within 20 s")

    def start_onset(self, **more: str) -> None:
        offset = len(tools.read_log_text(APP_LOG))
        subprocess.Popen(
            [str(INSTALL / "Onset.exe")], env={**self.env, **more},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        armed, took = tools.wait_for_log_pattern(APP_LOG, tools.ARMED_PATTERN, 60.0, start_offset=offset)
        say(f"Onset started, shortcut on: {armed is not None} after {took:.1f} s")
        if not wait_until(self.onset_pid, 30):
            raise RuntimeError("Onset did not start")

    def need_onset(self) -> None:
        """A part before may have failed. This one can still run when Onset can be had."""
        if not (INSTALL / "Onset.exe").is_file():
            say("Onset is not installed, so setup runs again without its pages")
            self.run_silent_setup()
        if not self.onset_pid():
            if not (INSTALL / "Onset.exe").is_file():
                raise NotPossible("Onset is not installed")
            self.start_onset()

    def need_model(self) -> None:
        if self.has_model():
            return
        say("There is no speech model. The part about the first start has failed. `inflect` fetches it now, "
            "only so that the dictations can still be tried.")
        if self.onset_pid():
            self.quit_onset()
        for args in (("models", "pull", MODEL_ID), ("models", "use", MODEL_ID)):
            done = subprocess.run([str(INSTALL / "inflect.exe"), *args], env=self.env, stdin=subprocess.DEVNULL,
                                  capture_output=True, text=True, errors="replace", timeout=900)
            say(f"inflect {' '.join(args)}: {done.returncode} {done.stdout[-300:]} {done.stderr[-300:]}")
        self.start_onset()
        if self.dialog(self.onset_pid(), 5):
            self.press(self.onset_pid(), OK)
        if not self.has_model():
            raise NotPossible("without a speech model there is no dictation")
        self.part.note("the speech model came from `inflect models pull`, not from Onset's question")

    def has_model(self) -> bool:
        return self.settings().get("speech_model") == MODEL_ID and any((LOCAL / "Onset" / "models").glob("cohere*.gguf"))

    @staticmethod
    def settings() -> dict[str, Any]:
        try:
            return json.loads((DATA[0] / "settings.json").read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return {}

    def run_silent_setup(self) -> int:
        return subprocess.run([str(self.setup), "/S"], env=self.env, timeout=300, stdin=subprocess.DEVNULL,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode

    # --- Dictation ----------------------------------------------------------------------------

    def hold(self, gap: float, during: Callable[[], None] | None = None) -> tuple[int, int, str]:
        """Holds the shortcut from now until `gap` seconds after the last word. Returns the ticks
        of press and release, and an empty text or why no recording started."""
        assert self.clip is not None
        offset = len(tools.read_log_text(APP_LOG))
        down = self.press_shortcut("DOWN")
        try:
            heard, _ = tools.wait_for_log_pattern(
                APP_LOG, r"(\S+Z) event=dictation\.first_audio\b", 15.0, start_offset=offset)
            if heard is None:
                return down, 0, "no recording started: " + tools.read_log_text(APP_LOG)[offset:].strip()[-600:]
            began = dt.datetime.fromisoformat(heard[1]).timestamp()
            if during:
                during()
            time.sleep(max(0.0, began + self.clip.ends + gap - time.time()))
        finally:
            up = self.press_shortcut("UP")
        return down, up, ""

    def log_values(self, offset: int) -> dict[str, Any]:
        """The times Onset logged for the dictation after `offset`."""
        tools.wait_for_log_pattern(
            APP_LOG, r"event=dictation\.(delivered|failed|cancelled)\b[^\n]*\n", 15.0, start_offset=offset)
        text = tools.read_log_text(APP_LOG)[offset:]
        values: dict[str, Any] = {"log": [ln for ln in text.splitlines() if "event=dictation." in ln or "error" in ln]}
        for field, pattern in (
            ("first_sample_ms", r"key_down_to_first_sample_ms=(\d+)"), ("audio_ms", r"transcribed .*audio_ms=(\d+)"),
            ("stt_ms", r"delivered .*stt_ms=(\d+)"), ("deliver_ms", r"delivered .*deliver_ms=(\d+)"),
            ("release_to_insert_ms", r"release_to_insert_ms=(\d+)"),
        ):
            found = re.search(pattern, text)
            values[field] = int(found[1]) if found else None
        return values

    def dictate(self, series: str, gap: float, during: Callable[[], None] | None = None) -> dict[str, Any]:
        assert self.clip is not None
        self.ask_target("CLEAR", "CLEARED")
        if not self.focus_target():
            raise NotPossible(f"the text box cannot get the focus: {win32.desktop()}")
        if WINE:  # It drops the first key after 5 s without one. Windows does not.
            self.keys.send("ESC")
            self.keys.read_until(lambda ln: ln.startswith("KEY_ESC"), 10.0)
        offset = len(tools.read_log_text(APP_LOG))
        self.target.drain_nowait()
        _, released, problem = self.hold(gap, during)
        run: dict[str, Any] = {"series": series, "text": "", "problem": problem}
        self.runs.append(run)
        if not problem:
            line, until = None, time.monotonic() + 60
            while line is None and time.monotonic() < until:
                line, _ = self.target.read_until(lambda ln: ln.startswith("CHANGED"), 2.0)
                if line is None and re.search(r"dictation\.(failed|cancelled)", tools.read_log_text(APP_LOG)[offset:]):
                    break
            if line is None:
                run["problem"] = "no text came, see Onset's log"
            else:
                run["box_ms"] = int(tools.parse_kv_tokens(line)[1]["tick"]) - released
            time.sleep(0.2)
            run["text"] = tools.decode_hex_utf8(self.ask_target("STATUS", "STATUS").get("text_hex", "")).strip()
        run.update(self.log_values(offset))
        run["right"] = self.is_right(run["text"])
        if run.get("audio_ms"):
            run["after_last_word_ms"] = round(run["audio_ms"] - self.clip.ends * 1000)
        shown = ("box_ms", "release_to_insert_ms", "stt_ms", "deliver_ms", "first_sample_ms", "after_last_word_ms")
        say(f"{series}: " + " ".join(f"{name}={run.get(name)}" for name in shown) + f" {run['text']!r} {run['problem']}")
        if not run["right"]:
            say("\n    ".join(["Onset's log:", *run["log"]]))
            say(win32.desktop())
        self.is_hidden("Onset.RecordingBar", self.onset_pid(), 8)
        return run

    def is_right(self, text: str) -> bool:
        assert self.clip is not None
        return text == self.clip.text if self.clip.exact else words(text) == words(self.clip.text)

    def judge(self, part: Part, ok: bool, what: str, detail: Any = "") -> None:
        """A check that also needs the machine to take a paste. Only a machine that can is a judge."""
        if ok or self.can_paste:
            part.check(ok, what, detail)
        else:
            part.not_possible(what, f"this machine took no paste without Onset either; {detail}")

    # --- The parts ----------------------------------------------------------------------------

    def machine(self, part: Part) -> None:
        facts = self.machine_facts
        if self.about:
            facts.append(("Setup program", " ".join(f"{k} {v}" for k, v in self.about.items())))
        metrics = win32.user32.GetSystemMetrics

        def processor() -> str:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
                name = winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
            cores = powershell("(Get-CimInstance Win32_Processor | Measure-Object NumberOfCores -Sum).Sum") or "?"
            memory = powershell("[math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)")
            return f"{name}, {cores} cores, {os.cpu_count()} threads, {memory or '?'} GB of memory"

        def windows() -> str:
            system = powershell("$o = Get-CimInstance Win32_OperatingSystem; $o.Caption + ' ' + $o.Version")
            return "Wine, not Windows" if WINE else system or str(sys.getwindowsversion())

        def screen() -> str:
            return (f"session {win32.session_id()}, input desktop {win32.input_desktop()}, screen {metrics(0)}x{metrics(1)}, "
                    f"remote {bool(metrics(0x1000))}, taskbar {bool(win32.user32.FindWindowW('Shell_TrayWnd', None))}, "
                    f"administrator {bool(win32.shell32.IsUserAnAdmin())}")

        def sound() -> str:
            services = powershell("(Get-Service Audiosrv, AudioEndpointBuilder | % { $_.Name + ' ' + $_.Status }) -join ', '")
            return f"{services}, {self.microphones()} microphones"

        def told(tell: Callable[[], str]) -> str:
            """One fact. A machine that does not have it must not stop the check."""
            try:
                return tell()
            except Exception as err:  # noqa: BLE001
                return f"unknown: {err!r}"

        facts += [("Processor", told(processor)), ("Windows", told(windows))]
        part.note("processor: " + told(lambda: f"AVX2 {bool(win32.kernel32.IsProcessorFeaturePresent(40))}, "
                                               f"{win32.cpu_busy()}% busy"))
        part.note("screen: " + told(screen))
        part.note("sound: " + told(sound))
        part.note("defender: " + told(lambda: powershell(
            "$s = Get-MpComputerStatus; 'real time ' + $s.RealTimeProtectionEnabled + ', mode ' + $s.AMRunningMode")))
        say(win32.desktop())
        self.shot("desktop")

        self.probe = self.helper("win-probe.exe", "--interactive")
        self.keys = self.helper("send-key.exe", "--interactive")
        for proc, ready in ((self.probe, "PROBE_READY"), (self.keys, "SEND_KEY_READY")):
            line, seen = proc.read_until(lambda ln, r=ready: ln.startswith(r), 30.0)
            if line is None:
                raise RuntimeError(f"{proc.name} did not start: {seen} {proc.stderr_lines}")

        # The same three things Onset needs, without Onset.
        win32.key(0x78, False)  # F9
        time.sleep(0.05)
        self.can_type = win32.key_is_down(0x78)
        win32.key(0x78, True)
        self.can_focus = self.start_target()
        if self.can_focus:
            sample = "a paste without Onset"
            self.ask_target("SEED_CLIP " + sample.encode().hex(), "CLIP_SET")
            self.target.drain_nowait()
            win32.tap(0x11, 0x56)  # Ctrl+V
            line, _ = self.target.read_until(lambda ln: ln.startswith("CHANGED"), 5.0)
            pasted = tools.decode_hex_utf8(tools.parse_kv_tokens(line or "")[1].get("text_hex", ""))
            self.can_paste = pasted == sample
        for works, what in (
            (self.can_type, "simulated keys arrive"), (self.can_focus, "a window can get the focus"),
            (self.can_paste, "a simulated Ctrl+V pastes into the text box"),
        ):
            if works:
                part.check(True, what)
            else:
                part.not_possible(what, win32.desktop())
        self.clip = Clip(self.given_clip, self.scratch)
        self.env["INFLECT_AUDIO_WAV"] = str(self.clip.wav)
        facts.append(("Clip", f"“{self.clip.text}”, {self.clip.source}, the last word ends at {self.clip.ends} s"))

    @staticmethod
    def microphones() -> int:
        return ctypes.WinDLL("winmm").waveInGetNumDevs()

    def look_at_install(self, part: Part) -> None:
        missing = [name for name in tools.INSTALLED_FILES if not (INSTALL / name).is_file()]
        part.check(not missing, "every program is in place", f"missing {missing}" if missing else str(INSTALL))
        part.check((START_MENU / "Onset.lnk").is_file(), "Onset is in the Start menu")
        part.check(registry(UNINSTALL_KEY, "QuietUninstallString"), "Onset is in Windows' list of apps",
                   registry(UNINSTALL_KEY, "DisplayVersion"))
        part.check(registry(RUN_KEY, "Onset") == f'"{INSTALL / "Onset.exe"}"', "Onset starts at sign-in",
                   registry(RUN_KEY, "Onset"))
        if not part.check(wait_until(self.onset_pid, 60), "setup starts Onset, with its hidden window"):
            say(win32.desktop())
            return
        shown = [h for h in win32.windows("Onset.TrayHost")]
        part.check(not shown, "that window is hidden", shown or "")
        if WINE or not win32.user32.FindWindowW("Shell_TrayWnd", None):
            part.not_possible("the icon near the clock", "this machine has no taskbar")
        else:
            hwnd = self.onset_hwnd()
            part.check(wait_until(lambda: win32.tray_icon_rect(hwnd), 20), "the icon is near the clock",
                       win32.tray_icon_rect(hwnd))

    def setup_silent(self, part: Part) -> None:
        began = time.monotonic()
        code = self.run_silent_setup()
        part.check(code == 0, "setup without its pages ends with code 0", f"{code}, {time.monotonic() - began:.1f} s")
        self.look_at_install(part)
        pid = self.onset_pid()
        if pid and self.dialog(pid, 20):
            self.press(pid, NO)
            part.check(not (LOCAL / "Onset" / "models").exists() or not any((LOCAL / "Onset" / "models").iterdir()),
                       "a No downloads nothing")
        self.keep_logs()
        self.uninstall(part, purge=True)

    def setup_pages(self, part: Part) -> None:
        setup = subprocess.Popen([str(self.setup)], env=self.env, stdin=subprocess.DEVNULL,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        def page() -> str:
            shown = win32.windows("#32770", setup.pid)
            return "\n".join(filter(None, map(win32.text_of, win32.children(shown[0])))) if shown else ""

        if not part.check(self.is_visible("#32770", setup.pid, 300, 200, 60), "setup shows its first page"):
            raise RuntimeError(f"no setup window; setup runs: {setup.poll() is None}")
        time.sleep(1.0)
        self.shot("setup-first-page")
        first = page()
        self.press(setup.pid, 1, lambda: page() != first)
        part.check(wait_until(lambda: "Launch Onset" in page(), 180), "setup gets to its last page",
                   page().replace("\n", " / ")[:300])
        time.sleep(0.5)
        self.shot("setup-last-page")
        self.press(setup.pid, 1, lambda: setup.poll() is not None)
        part.check(setup.wait(60) == 0, "setup ends with code 0", setup.returncode)
        self.look_at_install(part)

    def first_start(self, part: Part) -> None:
        self.need_onset()
        pid = self.onset_pid()
        text = self.dialog(pid, 30)
        if not part.check("Download it now?" in text, "Onset asks for the speech model", text[:80] or
                          "no question in 30 s; a setup program from before the first-start question has none"):
            say(win32.desktop())
            self.shot("no-question")
            return
        in_front = win32.user32.GetForegroundWindow() == win32.windows("#32770", pid)[0]
        part.note("the question is in front of the other windows" if in_front else "the question is not in front",
                  win32.describe(win32.user32.GetForegroundWindow()))
        self.shot("first-question")
        self.press(pid, YES)
        began = time.monotonic()
        models, told, text = LOCAL / "Onset" / "models", 0.0, ""
        while time.monotonic() - began < 1200 and not text:
            text = self.dialog(pid, 0.5)
            if time.monotonic() - told > 10:
                told = time.monotonic()
                say("downloading: " + ", ".join(f"{f.name} {f.stat().st_size:,}" for f in models.glob("*")))
        took = time.monotonic() - began
        part.check("Onset is ready" in text, "the model comes from its real address, and Onset says that it is ready",
                   f"{took:.0f} s. {text[:80]!r}" if text else "no word after 20 minutes")
        self.shot("onset-is-ready")
        if text:
            self.press(pid, OK)
        files = [f"{f.name} {f.stat().st_size:,} bytes" for f in models.glob("*")]
        part.check(self.has_model(), "the model is there and chosen", files)
        part.check(self.onset_pid() == pid, "Onset did not restart")
        loaded = re.findall(r"event=model\.loaded[^\n]*", tools.read_log_text(APP_LOG))
        part.note("Onset's log about the model", loaded or tools.read_log_text(SHELL_LOG)[-600:])

    def dictation(self, part: Part) -> None:
        self.need_onset()
        self.need_model()
        if not (self.can_type and self.can_focus and self.clip):
            raise NotPossible("this machine takes no simulated keys or gives no window the focus")
        clipboard = "what was copied before"
        self.ask_target("SEED_CLIP " + clipboard.encode().hex(), "CLIP_SET")

        def look_at_the_bar() -> None:
            pid = self.onset_pid()
            self.bar["shown"] = self.is_visible("Onset.RecordingBar", pid, 100, 20, 3)
            time.sleep(1.0)
            self.bar["foreground"] = win32.describe(win32.user32.GetForegroundWindow())
            self.bar["target"] = self.ask_target("STATUS", "STATUS")
            self.bar["rects"] = [win32.rect_of(h) for h in win32.windows("Onset.RecordingBar", pid)]
            self.shot("recording-bar")

        # The picture and the questions about the bar come while the key is held, not after it.
        first = self.dictate(FIRST, 0.7, look_at_the_bar)
        self.shot("text-in-the-box")
        self.judge(part, first["right"], "the first dictation is in the text box, word for word",
                   first["problem"] or repr(first["text"]))
        time.sleep(1.0)
        kept = tools.decode_hex_utf8(self.ask_target("READ_CLIP", "CLIP ").get("text_hex", ""))
        self.judge(part, kept == clipboard, "what was copied before is back in the clipboard", repr(kept))

        second = self.dictate(SECOND, 0.7)
        self.judge(part, second["right"], "the second one too", second["problem"] or repr(second["text"]))
        part.note("release to paste by Onset's own clock: " + ", ".join(
            f"{run['series'].lower()} {run['release_to_insert_ms']} ms" for run in (first, second)))

        for series, gap in (("right after the last word", 0.05), ("0.7 s after the last word", 0.7)):
            say(f"{self.rounds} dictations, released {series}. Processors {win32.cpu_busy()}% busy before.")
            runs = [self.dictate(series, gap) for _ in range(self.rounds)]
            wrong = [run["problem"] or run["text"] for run in runs if not run["right"]]
            self.judge(part, not wrong, f"released {series}: {self.rounds} of {self.rounds} are right",
                       f"{len(wrong)} wrong: {wrong}" if wrong else "")
            values = [run["release_to_insert_ms"] for run in runs if run.get("release_to_insert_ms") is not None]
            if values:
                median, p90, most = summary_of(values)
                part.note(f"released {series}: release to paste median {median:.0f} ms, p90 {p90:.0f} ms, max {most:.0f} ms"
                          + (f". SLOWER than the target of {TARGET_MS} ms" if self.is_slow(runs) else ""))

    def recording_bar(self, part: Part) -> None:
        if not self.bar:
            raise NotPossible("no recording ran, so there was no bar to look at")
        part.check(self.bar["shown"], "the bar shows while the key is held", self.bar["rects"])
        state = self.bar["target"]
        part.check(state["is_fg"] == "1" and state["is_edit_focus"] == "1", "the text box keeps the focus",
                   self.bar["foreground"])
        part.check(self.is_hidden("Onset.RecordingBar", self.onset_pid(), 8), "the bar goes away again")

    def notepad(self, part: Part) -> None:
        self.need_onset()
        self.need_model()
        if not (self.can_type and self.can_focus and self.clip):
            raise NotPossible("this machine takes no simulated keys or gives no window the focus")
        file = self.scratch / "onset-notepad.txt"
        file.write_text("")
        subprocess.Popen(["notepad.exe", str(file)], env=self.env)
        found: list[int] = []

        def opened() -> bool:
            found[:] = [h for h in win32.windows("Notepad") if file.stem in win32.text_of(h)]
            return bool(found)

        if not wait_until(opened, 30):
            raise NotPossible(f"Notepad did not open: {win32.desktop()}")
        window = found[0]
        try:
            time.sleep(1.5)
            boxes = [h for h in win32.children(window) if win32.class_name(h) in ("Edit", "RichEditD2DPT")]
            if not boxes:
                kinds = sorted({win32.class_name(h) for h in win32.children(window)})
                raise NotPossible(f"this Notepad has no text box that another program can read: {kinds}")
            how = win32.bring_to_front(window)
            win32.click(*win32.middle(win32.rect_of(boxes[0])))
            time.sleep(0.3)
            if win32.user32.GetForegroundWindow() != window:
                raise NotPossible(f"Notepad cannot get the focus: {win32.desktop()}")
            say(f"Notepad is in front ({how}), its text box is a {win32.class_name(boxes[0])}")
            if WINE:
                self.keys.send("ESC")
                self.keys.read_until(lambda ln: ln.startswith("KEY_ESC"), 10.0)
            offset = len(tools.read_log_text(APP_LOG))
            _, _, problem = self.hold(0.7)
            if not problem:
                wait_until(lambda: win32.text_of(boxes[0]), 60, 0.02)
                time.sleep(0.3)
            text = win32.text_of(boxes[0]).strip()
            log = self.log_values(offset)
            self.shot("notepad")
            self.judge(part, self.is_right(text), "the words are in Notepad", problem or f"{text!r} {log['log'][-1:]}")
            part.note(f"release to paste {log['release_to_insert_ms']} ms by Onset's own clock")
        finally:
            subprocess.run(["taskkill", "/F", "/PID", str(win32.pid_of(window))], capture_output=True, timeout=30)

    # --- The tray menu ------------------------------------------------------------------------

    def popup(self, timeout: float = 5.0) -> int:
        """The open menu of Onset, or 0."""
        pid = self.onset_pid()
        shown = self.is_visible("#32768", pid, 40, 20, timeout)
        return next(iter(win32.windows("#32768", pid)), 0) if shown else 0

    def close_menu(self) -> None:
        pid = self.onset_pid()
        for _ in range(3):
            if self.is_hidden("#32768", pid, 0.3):
                return
            self.ask_probe(f"MENU_KEY {pid} ESCAPE")
        win32.tap(0x1B)
        if not self.is_hidden("#32768", pid, 3):
            raise RuntimeError(f"the menu stays open: {win32.desktop()}")

    def open_menu(self) -> tuple[int, list[tuple[str, tuple[int, int, int, int]]]]:
        """Opens the menu with the message the taskbar sends for a right click on the icon."""
        self.ask_probe(f"TRAY_OPEN {self.onset_pid()}")
        popup = self.popup()
        if not popup:
            raise RuntimeError(f"the tray menu did not open: {win32.desktop()}")
        time.sleep(0.3)
        return popup, win32.menu_items(popup)

    def tray_menu(self, part: Part) -> None:
        self.need_onset()
        hwnd = self.onset_hwnd()
        place = None if WINE else win32.tray_icon_rect(hwnd)
        if place:
            # The icon of a new program is behind the small arrow, and this is then where the
            # arrow is. A click on it opens the rest of the icons.
            win32.click(*win32.middle(place), right=True)
            if not self.popup(2):
                win32.tap(0x1B)
                win32.click(*win32.middle(place))
                time.sleep(1.5)
                self.shot("behind-the-arrow")
                win32.click(*win32.middle(win32.tray_icon_rect(hwnd) or place), right=True)
            if self.popup(3):
                part.check(True, "a right click on the icon opens the menu")
                self.close_menu()
            else:
                part.not_possible("a right click on the icon itself", f"icon at {place}, see the picture")
                win32.tap(0x1B)
        else:
            part.not_possible("a right click on the icon itself", "the taskbar does not say where it is")
        _, items = self.open_menu()
        self.shot("tray-menu")
        texts = [text.replace("\t", "  ") for text, _ in items if text]
        if texts:
            part.check(any("Check for updates" in t or "pdate" in t for t in texts) and "Settings" in " ".join(texts),
                       "the menu has its items", texts)
        else:
            part.check(True, "the menu opens")
            part.not_possible("the words of the menu", "this Windows does not let another program read them")
        self.close_menu()

    def updates(self, part: Part) -> None:
        self.need_onset()
        offset = len(tools.read_log_text(SHELL_LOG))

        def answer(items: list[Any]) -> str:
            lines = [text for text, _ in items if re.search(
                r"Up to date|Update ready|is available|Downloading \d|Checking for|Could not|newer format|Installing", text)]
            return " / ".join(lines).replace("\t", "  ")

        popup, items = self.open_menu()
        # Onset also checks by itself 15 s after its start, so it may know already.
        say(f"the menu said: {answer(items)!r}")
        offered = [rect for text, rect in items if text.startswith("Check for updates")]
        where = [rect for rect in offered if rect[2] > rect[0]]
        if where:
            win32.click(*win32.middle(where[0]))
            if not self.is_hidden("#32768", self.onset_pid(), 3):
                part.note("the click on Check for updates did nothing, so the keyboard chooses it")
                self.choose_updates_by_key(popup)
        elif offered or not items:
            self.choose_updates_by_key(popup)
        else:
            part.note("the menu has no Check for updates now", answer(items))
            self.close_menu()
        said, until = "", time.monotonic() + 90
        while time.monotonic() < until:
            time.sleep(2)
            _, items = self.open_menu()
            said = answer(items)
            waiting = not items and time.monotonic() < until - 75 or re.search(r"Checking|Downloading", said)
            if not waiting:
                self.shot("tray-menu-updates")
            self.close_menu()
            if not waiting:
                break
        log = [ln for ln in tools.read_log_text(SHELL_LOG)[offset:].splitlines() if "[update]" in ln]
        failed = [ln for ln in log if "failed" in ln]
        if any("error 404" in ln for ln in failed) and self.about.get("source", "").startswith("built from"):
            # Such a program asks the Stable feed, which is not there before the first Stable release.
            part.not_possible("an answer from the real address", f"no release is published there yet: {log}")
        elif failed or said:
            part.check(not failed and re.search(r"Up to date|Update ready|is available", said),
                       "the check with the real address gives an answer", f"menu: {said!r}, log: {log}")
        else:
            part.not_possible("reading the answer in the menu", f"see the picture; no error in the log: {log}")

    def choose_updates_by_key(self, popup: int) -> None:
        """The item after status, up to two dictations, Pause, Mode and Settings."""
        pid = self.onset_pid()
        history = tools.read_log_text(LOCAL / "Onset" / "history.jsonl").splitlines()
        for _ in range(5 + min(2, len(history))):
            self.ask_probe(f"MENU_KEY {pid} DOWN")
            time.sleep(0.15)
        self.ask_probe(f"MENU_KEY {pid} ENTER")
        if not self.is_hidden("#32768", pid, 3):
            win32.bring_to_front(popup)
            win32.tap(0x0D)
        if not self.is_hidden("#32768", pid, 3):
            self.close_menu()
            raise NotPossible("no key or click reaches the menu")

    def microphone(self, part: Part) -> None:
        self.need_onset()
        self.need_model()
        self.quit_onset()
        clip = self.env.pop("INFLECT_AUDIO_WAV", None)
        try:
            self.start_onset()
            if not self.can_type:
                raise NotPossible("this machine takes no simulated keys")
            if WINE:
                self.keys.send("ESC")
                self.keys.read_until(lambda ln: ln.startswith("KEY_ESC"), 10.0)
            pid, offset = self.onset_pid(), len(tools.read_log_text(APP_LOG))
            allowed = re.findall(r"event=readiness[^\n]* microphone=(\w+)", tools.read_log_text(APP_LOG))[-1:]
            self.press_shortcut("DOWN")
            time.sleep(1.5)
            self.shot("microphone")
            self.press_shortcut("UP")
            time.sleep(2)
            log = tools.read_log_text(APP_LOG)[offset:].strip()
            say(f"Onset's log:\n{log}")
            part.check(self.onset_pid() == pid, "Onset still runs")
            devices = self.microphones()
            if devices:
                part.check("first_audio" in log, f"it records from one of the {devices} microphones", log[-300:])
            else:
                part.not_possible("recording from a microphone", "this machine has none")
                if allowed == ["denied"]:
                    part.not_possible("the words for a PC without a microphone",
                                      f"Windows' microphone switch is off here, which Onset says first. {log[-300:]}")
                else:
                    part.check("No microphone found" in log, "Onset says that there is no microphone", log[-300:])
            _, items = self.open_menu()
            self.shot("tray-menu-microphone")
            part.note("the first lines of the menu", [text for text, _ in items if text][:3])
            self.close_menu()
        finally:
            if clip:
                self.env["INFLECT_AUDIO_WAV"] = clip

    # --- The end ------------------------------------------------------------------------------

    def uninstall(self, part: Part, purge: bool) -> None:
        command = registry(UNINSTALL_KEY, "QuietUninstallString")
        if not command:
            raise NotPossible("Onset is not installed")
        before = {path: path.exists() for path in (*DATA, LOCAL / "Onset" / "models", DATA[0] / "settings.json")}
        began = time.monotonic()
        # As Windows' list of apps does it, plus /PURGE for the box "Also remove my settings".
        subprocess.run(command + (" /PURGE" if purge else ""), env=self.env, timeout=120, stdin=subprocess.DEVNULL,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        # It works on in a copy of itself, and its last step deletes the entry or the data.
        gone = wait_until(lambda: not INSTALL.exists() and registry(UNINSTALL_KEY, "DisplayName") is None, 90)
        part.check(gone, "the uninstall removes the programs", f"{time.monotonic() - began:.1f} s"
                   if gone else [p.name for p in INSTALL.glob("*")])
        part.check(wait_until(lambda: not win32.processes(*PROGRAMS), 15), "nothing of Onset runs", win32.processes(*PROGRAMS))
        part.check(not (START_MENU / "Onset.lnk").exists() and registry(RUN_KEY, "Onset") is None,
                   "the Start menu entry and the start at sign-in are gone")
        if purge:
            part.check(wait_until(lambda: not any(d.exists() for d in DATA), 60),
                       "settings, history and models are gone when that was asked", [str(d) for d in DATA if d.exists()])
        else:
            lost = [str(path) for path, was in before.items() if was and not path.exists()]
            part.check(not lost, "settings, history and models stay, as the uninstall says", lost or "")
        left = [p for p in self.traces() if purge or not any(p.is_relative_to(d) for d in DATA)]
        logs = {TEMP / "Onset-Setup.log", TEMP / "Onset-Uninstall.log"}
        part.check(not [p for p in left if p.is_relative_to(START_MENU) or p.is_relative_to(INSTALL.parent)],
                   "no file of Onset is left where programs are")
        others = [str(p) for p in left if p not in logs]
        part.note("other files with Onset in the name, from Windows or the check itself", others or "none")
        part.note("logs that setup leaves in the temporary folder", [p.name for p in left if p in logs])

    def traces(self) -> list[Path]:
        found = []
        for root in {APP_DATA, LOCAL, Path(os.environ["USERPROFILE"]) / "Desktop"}:
            for folder, names, files in os.walk(root):
                hits = [n for n in (*names, *files) if re.search(r"onset|inflect", n, re.IGNORECASE)]
                found += [p for n in hits if not (p := Path(folder) / n).is_relative_to(self.out)]
                names[:] = [n for n in names if n not in hits]
        return sorted(set(found))

    def last_uninstall(self, part: Part) -> None:
        self.uninstall(part, purge=False)

    def crashes(self, part: Part) -> None:
        panics = [ln for file in sorted((self.out / "logs").glob("*onset-crash.log"))
                  for ln in tools.read_log_text(file).splitlines() if "[panic]" in ln]
        part.check(not panics, "Onset wrote no crash of its own", sorted(set(panics))[:3] or "")
        events = powershell(
            "'asked'; Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='Application Error',"
            "'Application Hang','Windows Error Reporting'} -ErrorAction SilentlyContinue | "
            "? { $_.Message -match 'Onset|inflect-' } | % { $_.TimeCreated.ToString('u') + ' ' + $_.Message }")
        if not events.startswith("asked"):
            part.not_possible("reading Windows' list of crashes")
            return
        seen = events[len("asked"):].strip()
        part.check(not seen, "Windows lists no crash of an Onset program", seen[:800])

    def close(self) -> None:
        for proc in self.helpers:
            proc.close()
        for pid in win32.processes(*PROGRAMS):
            subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True, timeout=30)
        shutil.rmtree(self.scratch, ignore_errors=True)


def summary_of(values: list[int]) -> tuple[float, float, float]:
    """Median, the value that nine of ten are not above, and the largest."""
    ordered = sorted(values)
    return statistics.median(ordered), ordered[math.ceil(0.9 * len(ordered)) - 1], ordered[-1]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--setup", type=Path, required=True, help="the setup program to test")
    parser.add_argument("--helpers", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--clip", type=Path, help="fixtures/normal-pace.txt, spoken. Without it a Windows voice does it")
    parser.add_argument("--rounds", type=int, default=10, help="dictations for each of the two rows of times")
    parser.add_argument("--about", type=Path, help="setup.json from get-setup.py")
    args = parser.parse_args()
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")

    there = [str(p) for p in (INSTALL, *DATA) if p.exists()]
    if there or win32.processes(*PROGRAMS):
        print(f"This account has Onset already, and the check would change it: {there}", file=sys.stderr)
        return 2

    check = Check(args)
    try:
        check.run("The machine, without Onset", check.machine)
        if check.probe is None or check.keys is None:
            return 1
        check.run("Setup without its pages, and an uninstall that removes everything", check.setup_silent)
        check.run("Setup with its pages", check.setup_pages)
        check.run("The first question, and the speech model from its real address", check.first_start)
        check.run("Hold, speak, release: the text is in the box", check.dictation)
        check.run("The recording bar takes no focus", check.recording_bar)
        check.run("The same in Notepad", check.notepad)
        check.run("The icon near the clock and its menu", check.tray_menu)
        check.run("Check for updates", check.updates)
        check.run("Without the recorded clip: the microphone", check.microphone)
        check.run("Uninstall", check.last_uninstall)
        check.run("Nothing crashed", check.crashes)
    finally:
        check.close()
    print((check.out / "summary.md").read_text(encoding="utf-8"), flush=True)
    return 1 if any(part.status == "FAIL" for part in check.parts) else 0


if __name__ == "__main__":
    sys.exit(main())
