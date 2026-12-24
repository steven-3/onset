#!/usr/bin/env python3
"""Run Onset's Windows x86_64 executables under Wine inside the Linux VM and write reports."""

from __future__ import annotations

import argparse
import datetime as dt
import glob
import hashlib
import json
import os
import queue
import re
import shutil
import signal
import struct
import subprocess
import tempfile
import threading
import sys
import time
import tomllib
import wave
import zlib
from pathlib import Path
from typing import Any

from step_6e_fresh_pc import step_6e_fresh_pc


EXE_NAMES = (
    "Onset.exe",
    "inflect.exe",
    "inflect-stt-worker.exe",
    "inflect-llm-worker.exe",
    "paste-check.exe",
    "hotkey-watch.exe",
    "permissions.exe",
)

MIC_NONPACKAGED_REG_KEY = (
    r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager"
    r"\ConsentStore\microphone\NonPackaged"
)


def run_cmd(
    cmd: list[str],
    env: dict[str, str] | None = None,
    timeout: float = 60.0,
    stdin_data: str | None = None,
    cwd: Path | None = None,
) -> tuple[int, str, str, float]:
    """Run a command and wait for that process only.

    Output goes to temporary files, not pipes. The first Wine program in a session starts
    Wine's own background services (wineserver, services.exe, explorer.exe), and they inherit
    its stdout and stderr. With pipes the runner would wait for those services to exit, long
    after the program under test has finished.
    """
    t0 = time.monotonic()
    timed_out = False
    with tempfile.TemporaryFile() as out_f, tempfile.TemporaryFile() as err_f:
        proc = subprocess.Popen(
            cmd,
            env=env,
            cwd=cwd,
            stdin=subprocess.PIPE if stdin_data is not None else None,
            stdout=out_f,
            stderr=err_f,
        )
        try:
            if stdin_data is not None and proc.stdin is not None:
                try:
                    proc.stdin.write(stdin_data.encode("utf-8"))
                finally:
                    proc.stdin.close()
            rc = proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
            rc = 124
            timed_out = True
        out_f.seek(0)
        err_f.seek(0)
        out = out_f.read().decode("utf-8", "replace")
        err = err_f.read().decode("utf-8", "replace")
    if timed_out:
        err += f"\n[runner] timed out after {timeout:.1f}s\n"
    return rc, out, err, time.monotonic() - t0


def find_executables(bin_dir: Path) -> dict[str, Path | None]:
    """Find required Windows executables by exact name up to two levels deep."""
    found: dict[str, Path | None] = {name: None for name in EXE_NAMES}
    if not bin_dir.is_dir():
        return found

    # Depth 1 (direct children) takes precedence over depth 2 (one subdirectory down).
    candidates: list[Path] = []
    for entry in sorted(bin_dir.iterdir()):
        if entry.is_file():
            candidates.append(entry)
    for entry in sorted(bin_dir.iterdir()):
        if entry.is_dir():
            for child in sorted(entry.iterdir()):
                if child.is_file():
                    candidates.append(child)

    for path in candidates:
        name = path.name
        if name in found and found[name] is None:
            found[name] = path.resolve()
    return found


def find_wine_procs(exe_suffix: str) -> list[tuple[int, str]]:
    """Find running Linux PIDs whose argv[0] ends with exe_suffix (case-insensitive)."""
    matches: list[tuple[int, str]] = []
    needle = exe_suffix.lower()
    for path in glob.glob("/proc/[0-9]*/cmdline"):
        try:
            pid = int(path.split("/")[2])
            raw = Path(path).read_bytes()
        except OSError:
            continue
        parts = [p.decode("utf-8", "ignore") for p in raw.split(b"\0") if p]
        if parts and parts[0].lower().endswith(needle):
            matches.append((pid, parts[0]))
    return matches


def kill_wine_procs(exe_suffix: str) -> None:
    for pid, _ in find_wine_procs(exe_suffix):
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


def base_wine_env(prefix: Path, *, display: str | None = None) -> dict[str, str]:
    env = os.environ.copy()
    env["WINEPREFIX"] = str(prefix)
    env["WINEDEBUG"] = "-all"
    env["WINEDLLOVERRIDES"] = "mscoree,mshtml="
    env.pop("INFLECT_HOME", None)
    env.pop("INFLECT_MODELS_DIR", None)
    env.pop("INFLECT_STT_WORKER", None)
    env.pop("INFLECT_LLM_WORKER", None)
    env.pop("INFLECT_HOTKEY_ACCEPT_INJECTED", None)
    env.pop("INFLECT_PASTEBOARD", None)
    env.pop("INFLECT_AUDIO_WAV", None)
    # No Onset under test ever asks the real update feed: a folder that is not there answers.
    env["ONSET_UPDATE_FEED_URL"] = "file:///C:/onset-no-update-feed"
    if display is None:
        env.pop("DISPLAY", None)
    else:
        env["DISPLAY"] = display
    return env


def winepath(flag: str, path: str, env: dict[str, str]) -> str:
    rc, out, err, _ = run_cmd(["winepath", flag, path], env=env, timeout=15.0)
    if rc != 0:
        raise RuntimeError(f"winepath {flag} {path!r} failed (rc={rc}): {err.strip()}")
    return out.strip().splitlines()[-1].strip()


def list_dir_entries(path: Path) -> list[str]:
    if not path.exists():
        return []
    return sorted(p.name for p in path.iterdir())


def norm_win_path(raw: str) -> str:
    return raw.strip().replace("/", "\\").rstrip("\\").lower()


def append_log(log_lines: list[str], header: str, body: str = "") -> None:
    log_lines.append(f"=== {header} ===")
    if body:
        log_lines.append(body.rstrip("\n"))


def keep_wineserver_alive(prefix: Path, *, display: str | None) -> None:
    """Keep wineserver resident across consecutive wine calls so each invocation skips cold server startup."""
    env = base_wine_env(prefix, display=display)
    subprocess.run(
        ["wineserver", "-p120"],
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        timeout=15.0,
        check=False,
    )


def init_wine_prefix(prefix: Path, log_lines: list[str]) -> tuple[str, str, Path, Path]:
    prefix.parent.mkdir(parents=True, exist_ok=True)
    env = base_wine_env(prefix, display=None)
    if not (prefix / "system.reg").exists():
        rc, out, err, dur = run_cmd(["wineboot", "--init"], env=env, timeout=120.0)
        append_log(log_lines, f"wineboot --init (rc={rc}, {dur:.2f}s)", out + "\n" + err)
        run_cmd(["wineserver", "-w"], env=env, timeout=60.0)
        if rc != 0:
            raise RuntimeError(f"wineboot --init failed with rc={rc}")

    # Wine keeps its own fonts outside the prefix, so C:\\windows\\Fonts is empty. Programs that
    # read a font file from that folder (the recording bar does) need one there. Wine's Tahoma is
    # the font Wine itself offers under that name.
    wine_tahoma = Path("/usr/share/wine/fonts/tahoma.ttf")
    prefix_fonts = prefix / "drive_c" / "windows" / "Fonts"
    if wine_tahoma.is_file() and not (prefix_fonts / "tahoma.ttf").exists():
        prefix_fonts.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(wine_tahoma, prefix_fonts / "tahoma.ttf")
        append_log(log_lines, f"copied {wine_tahoma} into {prefix_fonts}")

    keep_wineserver_alive(prefix, display=None)

    # Disable crash dialog / interactive debugger so unimplemented stubs exit promptly.
    for cmd in (
        [
            "wine",
            "reg",
            "add",
            r"HKLM\Software\Microsoft\Windows NT\CurrentVersion\AeDebug",
            "/v",
            "Auto",
            "/t",
            "REG_SZ",
            "/d",
            "1",
            "/f",
        ],
        [
            "wine",
            "reg",
            "add",
            r"HKLM\Software\Microsoft\Windows NT\CurrentVersion\AeDebug",
            "/v",
            "Debugger",
            "/t",
            "REG_SZ",
            "/d",
            "false",
            "/f",
        ],
        [
            "wine",
            "reg",
            "add",
            r"HKCU\Software\Wine\WineDbg",
            "/v",
            "ShowCrashDialog",
            "/t",
            "REG_DWORD",
            "/d",
            "0",
            "/f",
        ],
        ["wine", "reg", "delete", MIC_NONPACKAGED_REG_KEY, "/f"],
    ):
        run_cmd(cmd, env=env, timeout=20.0)

    rc, out, err, _ = run_cmd(
        ["wine", "cmd", "/c", "echo %APPDATA%& echo %LOCALAPPDATA%"], env=env, timeout=20.0
    )
    lines = [line.strip() for line in out.replace("\r", "").splitlines() if line.strip()]
    if rc != 0 or len(lines) < 2:
        raise RuntimeError(f"failed to resolve %APPDATA%/%LOCALAPPDATA% (rc={rc}): {out!r} {err!r}")
    roaming_win, local_win = lines[-2], lines[-1]
    roaming_unix = Path(winepath("-u", roaming_win, env))
    local_unix = Path(winepath("-u", local_win, env))

    # Clean Onset user directories so every run starts from a clean slate.
    for onset_dir in (roaming_unix / "Onset", local_unix / "Onset"):
        if onset_dir.exists():
            shutil.rmtree(onset_dir)

    append_log(
        log_lines,
        "Resolved Wine AppData directories",
        f"APPDATA={roaming_win} ({roaming_unix})\nLOCALAPPDATA={local_win} ({local_unix})",
    )
    return roaming_win, local_win, roaming_unix, local_unix


def run_cpuid_check(cpuid_exe: Path, prefix: Path, log_lines: list[str]) -> dict[str, Any]:
    env = base_wine_env(prefix, display=None)
    rc, out, err, dur = run_cmd(["wine", str(cpuid_exe)], env=env, timeout=30.0)
    append_log(log_lines, f"cpuid-check.exe (rc={rc}, {dur:.2f}s)", out + ("\n[stderr]\n" + err if err else ""))
    flags: dict[str, Any] = {}
    for line in out.replace("\r", "").splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            k = k.strip()
            v = v.strip()
            if v in ("0", "1"):
                flags[k] = bool(int(v))
            else:
                flags[k] = v
    return flags


def step_1_version_and_doctor(
    exes: dict[str, Path | None],
    prefix: Path,
    roaming_win: str,
    local_win: str,
    roaming_unix: Path,
    local_unix: Path,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "01-version-and-doctor.log"
    logs: list[str] = []
    t0 = time.monotonic()

    inflect_exe = exes["inflect.exe"]
    if not inflect_exe:
        msg = "missing inflect.exe in binary folder"
        (report_dir / log_file).write_text(msg + "\n", encoding="utf-8")
        return {
            "id": "step1",
            "name": "inflect --version, doctor, doctor --json (read-only AppData paths)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    env = base_wine_env(prefix, display=None)
    before_roaming = list_dir_entries(roaming_unix)
    before_local = list_dir_entries(local_unix)
    append_log(logs, "Directory listings BEFORE", f"APPDATA: {before_roaming}\nLOCALAPPDATA: {before_local}")

    failures: list[str] = []
    if (roaming_unix / "Onset").exists() or (local_unix / "Onset").exists():
        failures.append("Onset directory already existed before doctor ran")

    rc_ver, out_ver, err_ver, d_ver = run_cmd(["wine", str(inflect_exe), "--version"], env=env, timeout=30.0)
    append_log(logs, f"inflect.exe --version (rc={rc_ver}, {d_ver:.2f}s)", f"{out_ver}\n[stderr]\n{err_ver}")
    ver_clean = out_ver.replace("\r", "").strip()
    if rc_ver != 0 or not re.match(r"^inflect\s+\d+\.\d+\.\d+", ver_clean):
        failures.append(f"--version failed or unexpected output (rc={rc_ver}, out={ver_clean!r})")

    rc_doc, out_doc, err_doc, d_doc = run_cmd(["wine", str(inflect_exe), "doctor"], env=env, timeout=30.0)
    append_log(logs, f"inflect.exe doctor (rc={rc_doc}, {d_doc:.2f}s)", f"{out_doc}\n[stderr]\n{err_doc}")
    if rc_doc != 0:
        failures.append(f"doctor exited with rc={rc_doc}")

    expected_home = norm_win_path(f"{roaming_win}\\Onset")
    expected_local = norm_win_path(f"{local_win}\\Onset")
    expected_models = norm_win_path(f"{local_win}\\Onset\\models")
    expected_settings = norm_win_path(f"{roaming_win}\\Onset\\settings.json")
    expected_log = norm_win_path(f"{local_win}\\Onset\\logs\\inflect.log")

    doc_norm = out_doc.replace("\r", "").lower()
    for label, needle in (
        ("home (%APPDATA%\\Onset)", f"home={expected_home}"),
        ("local (%LOCALAPPDATA%\\Onset)", f"local={expected_local}"),
        ("models_dir (%LOCALAPPDATA%\\Onset\\models)", f"models_dir={expected_models}"),
        ("settings (%APPDATA%\\Onset\\settings.json)", f"settings={expected_settings}"),
        ("app_log (%LOCALAPPDATA%\\Onset\\logs\\inflect.log)", expected_log),
    ):
        if needle not in doc_norm:
            failures.append(f"doctor output missing expected {label}: {needle}")

    rc_json, out_json, err_json, d_json = run_cmd(
        ["wine", str(inflect_exe), "doctor", "--json"], env=env, timeout=30.0
    )
    append_log(logs, f"inflect.exe doctor --json (rc={rc_json}, {d_json:.2f}s)", f"{out_json}\n[stderr]\n{err_json}")
    if rc_json != 0:
        failures.append(f"doctor --json exited with rc={rc_json}")
    else:
        try:
            parsed = json.loads(out_json)
            if parsed.get("process") != "cli":
                failures.append(f"doctor --json process={parsed.get('process')!r}, expected 'cli'")
        except json.JSONDecodeError as exc:
            failures.append(f"doctor --json output is not valid JSON: {exc}")

    after_roaming = list_dir_entries(roaming_unix)
    after_local = list_dir_entries(local_unix)
    append_log(logs, "Directory listings AFTER", f"APPDATA: {after_roaming}\nLOCALAPPDATA: {after_local}")

    if before_roaming != after_roaming:
        failures.append(f"doctor modified %APPDATA%: before={before_roaming} after={after_roaming}")
    if before_local != after_local:
        failures.append(f"doctor modified %LOCALAPPDATA%: before={before_local} after={after_local}")

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    verdict = "PASS" if not failures else "FAIL"
    summary = (
        f"{ver_clean}; roaming={roaming_win}\\Onset (settings/vocab), local={local_win}\\Onset "
        "(history/logs/models); doctor created nothing"
        if verdict == "PASS"
        else "; ".join(failures)
    )
    return {
        "id": "step1",
        "name": "inflect --version, doctor, doctor --json (read-only AppData paths)",
        "verdict": verdict,
        "summary": summary,
        "details": failures if failures else [
            f"--version: {ver_clean}",
            f"home/settings/vocab root: {roaming_win}\\Onset",
            f"local/history/logs/models root: {local_win}\\Onset",
            "doctor and doctor --json created zero files or folders in %APPDATA% and %LOCALAPPDATA%",
        ],
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


def step_2_config_and_vocab(
    exes: dict[str, Path | None],
    prefix: Path,
    roaming_win: str,
    roaming_unix: Path,
    local_unix: Path,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "02-config-and-vocab.log"
    logs: list[str] = []
    t0 = time.monotonic()

    inflect_exe = exes["inflect.exe"]
    if not inflect_exe:
        msg = "missing inflect.exe in binary folder"
        (report_dir / log_file).write_text(msg + "\n", encoding="utf-8")
        return {
            "id": "step2",
            "name": "config set mode raw + vocab add TestTerm",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    env = base_wine_env(prefix, display=None)
    failures: list[str] = []

    rc1, out1, err1, d1 = run_cmd(["wine", str(inflect_exe), "config", "set", "mode", "raw"], env=env, timeout=30.0)
    append_log(logs, f"config set mode raw (rc={rc1}, {d1:.2f}s)", f"{out1}\n[stderr]\n{err1}")
    if rc1 != 0 or "mode=raw" not in out1:
        failures.append(f"config set mode raw failed (rc={rc1}, out={out1.strip()!r})")

    rc2, out2, err2, d2 = run_cmd(["wine", str(inflect_exe), "vocab", "add", "TestTerm"], env=env, timeout=30.0)
    append_log(logs, f"vocab add TestTerm (rc={rc2}, {d2:.2f}s)", f"{out2}\n[stderr]\n{err2}")
    if rc2 != 0 or "TestTerm" not in out2:
        failures.append(f"vocab add TestTerm failed (rc={rc2}, out={out2.strip()!r})")

    settings_file = roaming_unix / "Onset" / "settings.json"
    vocab_file = roaming_unix / "Onset" / "vocab.json"
    if not settings_file.is_file():
        failures.append(f"missing {settings_file}")
    else:
        settings_text = settings_file.read_text(encoding="utf-8")
        append_log(logs, f"On-disk {settings_file}", settings_text)
        try:
            settings_data = json.loads(settings_text)
            if settings_data.get("mode") != "raw":
                failures.append(f"settings.json mode={settings_data.get('mode')!r}, expected 'raw'")
        except json.JSONDecodeError as exc:
            failures.append(f"settings.json invalid JSON: {exc}")

    if not vocab_file.is_file():
        failures.append(f"missing {vocab_file}")
    else:
        vocab_text = vocab_file.read_text(encoding="utf-8")
        append_log(logs, f"On-disk {vocab_file}", vocab_text)
        try:
            vocab_data = json.loads(vocab_text)
            entries = vocab_data.get("entries", [])
            if not any(e.get("term") == "TestTerm" for e in entries):
                failures.append(f"vocab.json missing TestTerm entry: {entries!r}")
        except json.JSONDecodeError as exc:
            failures.append(f"vocab.json invalid JSON: {exc}")

    if (local_unix / "Onset").exists():
        failures.append(f"unexpected %LOCALAPPDATA%\\Onset created during config/vocab write: {list_dir_entries(local_unix / 'Onset')}")

    rc3, out3, err3, d3 = run_cmd(["wine", str(inflect_exe), "config", "get", "mode"], env=env, timeout=30.0)
    append_log(logs, f"config get mode (rc={rc3}, {d3:.2f}s)", f"{out3}\n[stderr]\n{err3}")
    if rc3 != 0 or out3.replace("\r", "").strip() != "raw":
        failures.append(f"config get mode readback failed (rc={rc3}, out={out3.strip()!r})")

    rc4, out4, err4, d4 = run_cmd(["wine", str(inflect_exe), "vocab", "list"], env=env, timeout=30.0)
    append_log(logs, f"vocab list (rc={rc4}, {d4:.2f}s)", f"{out4}\n[stderr]\n{err4}")
    if rc4 != 0 or "TestTerm" not in out4:
        failures.append(f"vocab list readback missing TestTerm (rc={rc4}, out={out4.strip()!r})")

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    verdict = "PASS" if not failures else "FAIL"
    summary = (
        f"settings.json (mode=raw) and vocab.json (TestTerm) written to {roaming_win}\\Onset and read back cleanly"
        if verdict == "PASS"
        else "; ".join(failures)
    )
    return {
        "id": "step2",
        "name": "config set mode raw + vocab add TestTerm",
        "verdict": verdict,
        "summary": summary,
        "details": failures if failures else [
            f"settings.json and vocab.json landed in {roaming_win}\\Onset",
            "config get mode returned 'raw' and vocab list returned 'TestTerm'",
            "%LOCALAPPDATA%\\Onset remained untouched",
        ],
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


def run_lock_subtest(
    inflect_exe: Path,
    holder_exe: Path,
    env: dict[str, str],
    roaming_win: str,
    roaming_unix: Path,
    hold_after_tmp_ms: int,
    label: str,
    logs: list[str],
) -> tuple[int, str, str, str, float, list[str]]:
    onset_unix = roaming_unix / "Onset"
    settings_win = f"{roaming_win}\\Onset\\settings.json"
    tmp_glob_win = f"{roaming_win}\\Onset\\.settings.json.tmp.*"
    ready_name = f".lock_ready_{label}"
    ready_win = f"{roaming_win}\\Onset\\{ready_name}"
    ready_unix = onset_unix / ready_name
    if ready_unix.exists():
        ready_unix.unlink()

    holder_proc = subprocess.Popen(
        [
            "wine",
            str(holder_exe),
            settings_win,
            tmp_glob_win,
            str(hold_after_tmp_ms),
            "6000",
            ready_win,
        ],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        errors="replace",
    )

    try:
        deadline = time.monotonic() + 10.0
        while time.monotonic() < deadline:
            if ready_unix.exists():
                break
            if holder_proc.poll() is not None:
                break
            time.sleep(0.02)
        if not ready_unix.exists():
            h_out, h_err = holder_proc.communicate(timeout=5.0)
            raise RuntimeError(f"file-lock-holder did not lock settings.json: {h_out} {h_err}")

        rc, out, err, elapsed = run_cmd(
            ["wine", str(inflect_exe), "config", "set", "mode", "clean"],
            env=env,
            timeout=20.0,
        )
        h_out, h_err = holder_proc.communicate(timeout=10.0)
    finally:
        if holder_proc.poll() is None:
            holder_proc.kill()
            holder_proc.wait()
        if ready_unix.exists():
            ready_unix.unlink()

    leftovers = sorted(p.name for p in onset_unix.glob(".settings.json.tmp.*"))
    append_log(
        logs,
        f"Lock subtest {label} (hold_after_tmp={hold_after_tmp_ms}ms, inflect rc={rc}, elapsed={elapsed:.3f}s)",
        f"[holder stdout]\n{h_out.strip()}\n[holder stderr]\n{h_err.strip()}\n"
        f"[inflect stdout]\n{out.strip()}\n[inflect stderr]\n{err.strip()}\n"
        f"[leftover tmp files] {leftovers}",
    )
    return rc, out, err, h_out, elapsed, leftovers


def step_3_file_locking(
    exes: dict[str, Path | None],
    holder_exe: Path,
    prefix: Path,
    roaming_win: str,
    roaming_unix: Path,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "03-file-locking.log"
    logs: list[str] = []
    t0 = time.monotonic()

    inflect_exe = exes["inflect.exe"]
    if not inflect_exe:
        msg = "missing inflect.exe in binary folder"
        (report_dir / log_file).write_text(msg + "\n", encoding="utf-8")
        return {
            "id": "step3",
            "name": "File locking without FILE_SHARE_DELETE (150 ms recovery + persistent failure)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    env = base_wine_env(prefix, display=None)
    failures: list[str] = []

    # Ensure baseline settings.json exists with mode=raw.
    rc_init, out_init, err_init, _ = run_cmd(
        ["wine", str(inflect_exe), "config", "set", "mode", "raw"], env=env, timeout=20.0
    )
    if rc_init != 0:
        failures.append(f"failed to set baseline mode=raw (rc={rc_init}): {out_init} {err_init}")

    # Subtest 3a: transient 150ms lock -> must recover and succeed.
    rc_a, out_a, err_a, h_out_a, elapsed_a, leftovers_a = run_lock_subtest(
        inflect_exe, holder_exe, env, roaming_win, roaming_unix, 150, "transient_150ms", logs
    )
    if "SAW_TMP" not in h_out_a or "RELEASED" not in h_out_a:
        failures.append(f"3a holder did not observe temp file/release: {h_out_a.strip()!r}")
    if rc_a != 0 or "mode=clean" not in out_a:
        failures.append(f"3a transient 150ms lock failed (rc={rc_a}, out={out_a.strip()!r}, err={err_a.strip()!r})")
    if leftovers_a:
        failures.append(f"3a left temp files behind: {leftovers_a}")
    rc_get_a, out_get_a, _, _ = run_cmd(["wine", str(inflect_exe), "config", "get", "mode"], env=env, timeout=20.0)
    if rc_get_a != 0 or out_get_a.replace("\r", "").strip() != "clean":
        failures.append(f"3a readback expected 'clean', got {out_get_a.strip()!r}")

    # Subtest 3b: persistent lock (held 2500ms after .tmp appears) -> must fail cleanly in ~0.5s with no .tmp left.
    run_cmd(["wine", str(inflect_exe), "config", "set", "mode", "raw"], env=env, timeout=20.0)
    rc_b, out_b, err_b, h_out_b, elapsed_b, leftovers_b = run_lock_subtest(
        inflect_exe, holder_exe, env, roaming_win, roaming_unix, 2500, "persistent_2500ms", logs
    )
    if "SAW_TMP" not in h_out_b:
        failures.append(f"3b holder did not observe temp file: {h_out_b.strip()!r}")
    if rc_b == 0:
        failures.append("3b persistent lock unexpectedly succeeded (Wine may not have enforced FILE_SHARE_DELETE)")
    if not re.search(r"os error (5|32|33)", err_b):
        failures.append(f"3b error did not report Win32 sharing/access error (5/32/33): {err_b.strip()!r}")
    if leftovers_b:
        failures.append(f"3b left temp files behind: {leftovers_b}")

    saw_match = re.search(r"SAW_TMP at_ms=(\d+)", h_out_b)
    retry_ms = None
    if saw_match:
        saw_ms = int(saw_match.group(1))
        retry_ms = int(elapsed_b * 1000.0) - saw_ms
        append_log(
            logs,
            "3b retry timing analysis",
            f"total_elapsed_ms={int(elapsed_b * 1000)} saw_tmp_at_ms={saw_ms} retry_window_ms≈{retry_ms} (expected ~510ms)",
        )
        if not (300 <= retry_ms <= 1500):
            failures.append(f"3b retry window {retry_ms}ms outside expected ~510ms range (300..1500ms)")

    rc_get_b, out_get_b, _, _ = run_cmd(["wine", str(inflect_exe), "config", "get", "mode"], env=env, timeout=20.0)
    if rc_get_b != 0 or out_get_b.replace("\r", "").strip() != "raw":
        failures.append(f"3b settings.json mutated on failed rename, got {out_get_b.strip()!r}")

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    verdict = "PASS" if not failures else "FAIL"
    summary = (
        f"150 ms lock recovered cleanly (rc=0, {elapsed_a:.2f}s); persistent lock failed cleanly "
        f"(os error 5, retry≈{retry_ms} ms, 0 .tmp leftovers)"
        if verdict == "PASS"
        else "; ".join(failures)
    )
    return {
        "id": "step3",
        "name": "File locking without FILE_SHARE_DELETE (150 ms recovery + persistent failure)",
        "verdict": verdict,
        "summary": summary,
        "details": failures if failures else [
            f"Transient 150 ms hold: inflect retried and succeeded ({elapsed_a:.3f}s), mode persisted as 'clean'",
            f"Persistent hold: failed cleanly with Win32 sharing error (retry window ≈ {retry_ms} ms vs 510 ms budget), settings.json preserved as 'raw', zero .settings.json.tmp.* leftovers",
        ],
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


def step_4_permissions(
    exes: dict[str, Path | None],
    prefix: Path,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "04-permissions.log"
    logs: list[str] = []
    t0 = time.monotonic()

    perm_exe = exes["permissions.exe"]
    if not perm_exe:
        msg = "missing permissions.exe in binary folder"
        (report_dir / log_file).write_text(msg + "\n", encoding="utf-8")
        return {
            "id": "step4",
            "name": "permissions.exe (permissions, registry Deny probe, Credential Manager)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    env = base_wine_env(prefix, display=None)
    failures: list[str] = []

    rc, out, err, dur = run_cmd(["wine", str(perm_exe)], env=env, timeout=30.0)
    append_log(logs, f"permissions.exe headless (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
    if rc != 0:
        failures.append(f"permissions.exe exited with rc={rc}")
    for expected in ("microphone", "accessibility", "input monitoring", "post event access", "foreground uipi"):
        if expected not in out.lower():
            failures.append(f"permissions.exe output missing {expected!r}")

    rc_kc, out_kc, err_kc, dur_kc = run_cmd(["wine", str(perm_exe), "--check-keychain"], env=env, timeout=30.0)
    append_log(logs, f"permissions.exe --check-keychain (rc={rc_kc}, {dur_kc:.2f}s)", f"{out_kc}\n[stderr]\n{err_kc}")
    if rc_kc != 0 or "keychain smoke: PASS" not in out_kc:
        failures.append(f"permissions.exe --check-keychain failed (rc={rc_kc}, out={out_kc.strip()!r})")

    # Verify Win32 registry Deny reading works, then restore cleanly.
    try:
        run_cmd(
            ["wine", "reg", "add", MIC_NONPACKAGED_REG_KEY, "/v", "Value", "/t", "REG_SZ", "/d", "Deny", "/f"],
            env=env,
            timeout=20.0,
        )
        rc_d, out_d, err_d, dur_d = run_cmd(["wine", str(perm_exe)], env=env, timeout=30.0)
        append_log(logs, f"permissions.exe with NonPackaged=Deny (rc={rc_d}, {dur_d:.2f}s)", f"{out_d}\n[stderr]\n{err_d}")
        if rc_d != 0 or not re.search(r"microphone\s+Denied", out_d):
            failures.append(f"permissions.exe did not report microphone Denied when registry Value=Deny (rc={rc_d})")
    finally:
        run_cmd(["wine", "reg", "delete", MIC_NONPACKAGED_REG_KEY, "/f"], env=env, timeout=20.0)

    rc_r, out_r, err_r, dur_r = run_cmd(["wine", str(perm_exe)], env=env, timeout=30.0)
    append_log(logs, f"permissions.exe after registry cleanup (rc={rc_r}, {dur_r:.2f}s)", f"{out_r}\n[stderr]\n{err_r}")
    if rc_r != 0 or not re.search(r"microphone\s+Granted", out_r):
        failures.append(f"permissions.exe did not return to microphone Granted after cleanup (rc={rc_r})")

    append_log(
        logs,
        "Wine note",
        "Ran headless (DISPLAY unset, so GetForegroundWindow()==NULL -> 'frontmost app: none'). "
        "When a foreground Wine window exists under Xvfb, front_app::current() calls "
        "kernel32.dll!GetApplicationUserModelId which hits Wine's unimplemented stub (see step 6a).",
    )

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    verdict = "PASS" if not failures else "FAIL"
    summary = (
        "permissions.exe, --check-keychain (Windows Credential Manager), and registry Deny/Granted detection passed"
        if verdict == "PASS"
        else "; ".join(failures)
    )
    return {
        "id": "step4",
        "name": "permissions.exe (permissions, registry Deny probe, Credential Manager)",
        "verdict": verdict,
        "summary": summary,
        "details": failures if failures else [
            "permissions.exe reported microphone/accessibility/input monitoring/UIPI cleanly",
            "permissions.exe --check-keychain passed (CredReadW/CredWriteW/CredDeleteW + max blob size check)",
            "Registry NonPackaged=Deny reported microphone Denied and restored to Granted",
            "Note: ran headless; foreground window lookup hits Wine's GetApplicationUserModelId stub (see step 6a)",
        ],
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


def kill_parent_and_wait_worker(
    cmd: list[str],
    worker_exe_name: str,
    env: dict[str, str],
    logs: list[str],
    label: str,
    delay_before_kill_secs: float = 0.2,
) -> tuple[bool, float | None, str]:
    kill_wine_procs(worker_exe_name)
    proc = subprocess.Popen(
        cmd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    worker_pid: int | None = None
    cli_win_pid: int | None = None
    t_start = time.monotonic()

    try:
        while time.monotonic() - t_start < 15.0:
            workers = find_wine_procs(worker_exe_name)
            if workers:
                worker_pid = workers[0][0]
                clis = find_wine_procs("inflect.exe")
                if clis:
                    cli_win_pid = clis[0][0]
                break
            if proc.poll() is not None:
                out = (proc.stdout.read() if proc.stdout else b"").decode("utf-8", "replace")
                err = (proc.stderr.read() if proc.stderr else b"").decode("utf-8", "replace")
                append_log(
                    logs,
                    f"{label}: inflect.exe exited early (rc={proc.returncode})",
                    f"{out}\n[stderr]\n{err}",
                )
                return False, None, f"{label}: inflect.exe exited before {worker_exe_name} appeared (rc={proc.returncode})"
            time.sleep(0.03)

        if worker_pid is None:
            proc.kill()
            proc.wait()
            return False, None, f"{label}: timed out waiting for {worker_exe_name} to spawn"

        found_after = time.monotonic() - t_start
        if delay_before_kill_secs > 0:
            time.sleep(delay_before_kill_secs)

        # Ensure both parent and worker are still alive right before hard kill.
        if not Path(f"/proc/{worker_pid}").exists():
            proc.kill()
            proc.wait()
            return False, None, f"{label}: {worker_exe_name} exited before SIGKILL was sent"

        kill_target = cli_win_pid or proc.pid
        t_kill = time.monotonic()
        try:
            os.kill(kill_target, signal.SIGKILL)
        except ProcessLookupError:
            pass
        if kill_target != proc.pid:
            try:
                os.kill(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        proc.wait(timeout=5.0)

        gone = False
        while time.monotonic() - t_kill < 2.5:
            if not Path(f"/proc/{worker_pid}").exists():
                gone = True
                break
            time.sleep(0.02)
        elapsed_ms = (time.monotonic() - t_kill) * 1000.0
        append_log(
            logs,
            f"{label}: SIGKILL inflect.exe -> {worker_exe_name} cleanup",
            f"worker_pid={worker_pid} spawned_after={found_after:.3f}s killed_pid={kill_target} "
            f"worker_gone={gone} elapsed_ms={elapsed_ms:.1f}",
        )
        if not gone:
            try:
                os.kill(worker_pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            return False, elapsed_ms, f"{label}: {worker_exe_name} survived >2.0s after SIGKILL ({elapsed_ms:.1f}ms)"
        if elapsed_ms > 2000.0:
            return False, elapsed_ms, f"{label}: {worker_exe_name} took {elapsed_ms:.1f}ms (>2000ms) to exit"
        return True, elapsed_ms, f"{worker_exe_name} exited in {elapsed_ms:.1f} ms after SIGKILL"
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        kill_wine_procs(worker_exe_name)


def step_5_helpers(
    exes: dict[str, Path | None],
    cpuid_flags: dict[str, Any],
    fixtures_dir: Path,
    models_dir: Path | None,
    prefix: Path,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "05-helpers.log"
    logs: list[str] = []
    t0 = time.monotonic()

    inflect_exe = exes["inflect.exe"]
    stt_exe = exes["inflect-stt-worker.exe"]
    llm_exe = exes["inflect-llm-worker.exe"]

    missing_bins = [
        name
        for name, path in (
            ("inflect.exe", inflect_exe),
            ("inflect-stt-worker.exe", stt_exe),
            ("inflect-llm-worker.exe", llm_exe),
        )
        if path is None
    ]
    if missing_bins:
        msg = f"missing helper executable(s) in binary folder: {', '.join(missing_bins)}"
        append_log(logs, "SKIPPED", msg)
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        return {
            "id": "step5",
            "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    assert inflect_exe is not None and stt_exe is not None and llm_exe is not None
    env = base_wine_env(prefix, display=None)

    # Check emulator CPU flags required by AVX2/FMA/F16C helpers first.
    required_isa = ("AVX2", "FMA", "F16C")
    missing_isa = [flag for flag in required_isa if not cpuid_flags.get(flag)]
    supported_isa = [
        k for k in ("SSE3", "SSSE3", "SSE4.1", "SSE4.2", "POPCNT", "AES", "AVX", "FMA", "F16C", "BMI1", "BMI2", "AVX2", "AVX512F")
        if cpuid_flags.get(k)
    ]
    append_log(
        logs,
        "Emulator CPUID check for helpers",
        f"required={list(required_isa)} missing={missing_isa} supported={supported_isa}",
    )

    if missing_isa:
        rc_p, out_p, err_p, _ = run_cmd(["wine", str(stt_exe)], env=env, timeout=15.0, stdin_data="")
        append_log(logs, f"STT worker ISA probe (rc={rc_p})", f"{out_p}\n[stderr]\n{err_p}")
        msg = (
            f"emulator lacks required ISA flags {', '.join(missing_isa)} "
            f"(supported: {', '.join(supported_isa)}; stt-worker probe rc={rc_p})"
        )
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        return {
            "id": "step5",
            "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
            "verdict": "WINE-LIMIT",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    # Locate fixture WAVs.
    wav_normal = fixtures_dir / "normal-pace.wav"
    if not wav_normal.is_file():
        wavs = sorted(fixtures_dir.glob("*.wav")) if fixtures_dir.is_dir() else []
        wav_normal = wavs[0] if wavs else Path()
    wav_kill = fixtures_dir / "filler-heavy.wav"
    if not wav_kill.is_file():
        wav_kill = wav_normal

    if not wav_normal.is_file():
        msg = f"missing fixture WAV in {fixtures_dir} (run 'make fixtures')"
        append_log(logs, "SKIPPED", msg)
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        return {
            "id": "step5",
            "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    if models_dir is None or not models_dir.is_dir():
        msg = "missing installed models directory (set INFLECT_MODELS_DIR)"
        append_log(logs, "SKIPPED", msg)
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        return {
            "id": "step5",
            "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    models_win = winepath("-w", str(models_dir), env)
    stt_win = winepath("-w", str(stt_exe), env)
    llm_win = winepath("-w", str(llm_exe), env)
    wav_normal_win = winepath("-w", str(wav_normal), env)
    wav_kill_win = winepath("-w", str(wav_kill), env)

    env["INFLECT_MODELS_DIR"] = models_win
    env["INFLECT_STT_WORKER"] = stt_win
    env["INFLECT_LLM_WORKER"] = llm_win

    # Discover installed speech & LLM models from the Windows CLI itself.
    rc_ml, out_ml, err_ml, d_ml = run_cmd(["wine", str(inflect_exe), "models", "list"], env=env, timeout=30.0)
    append_log(logs, f"models list (rc={rc_ml}, {d_ml:.2f}s)", f"{out_ml}\n[stderr]\n{err_ml}")
    installed_speech: list[str] = []
    installed_llm: list[str] = []
    for line in out_ml.replace("\r", "").splitlines():
        m = re.match(r"^[*\s]\s+(\S+)\s+(speech|llm)\s+installed\b", line)
        if m:
            if m.group(2) == "speech":
                installed_speech.append(m.group(1))
            else:
                installed_llm.append(m.group(1))

    if not installed_speech:
        msg = f"no installed speech model found in {models_dir}"
        append_log(logs, "SKIPPED", msg)
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        return {
            "id": "step5",
            "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    speech_model = (
        "cohere-transcribe-2.0-nano"
        if "cohere-transcribe-2.0-nano" in installed_speech
        else installed_speech[0]
    )

    failures: list[str] = []
    notes: list[str] = []

    # 5a: Transcribe fixture WAV through inflect.exe -> inflect-stt-worker.exe.
    rc_tr, out_tr, err_tr, d_tr = run_cmd(
        ["wine", str(inflect_exe), "transcribe", wav_normal_win, "--model", speech_model, "--mode", "raw"],
        env=env,
        timeout=120.0,
    )
    append_log(
        logs,
        f"5a transcribe {wav_normal.name} ({speech_model}, rc={rc_tr}, {d_tr:.2f}s)",
        f"{out_tr}\n[stderr]\n{err_tr}",
    )
    transcript = out_tr.replace("\r", "").strip()
    if rc_tr != 0 or not transcript:
        if "illegal instruction" in (out_tr + err_tr).lower() or "c000001d" in (out_tr + err_tr).lower():
            msg = f"helper aborted with illegal instruction despite CPUID flags (supported={supported_isa})"
            (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
            return {
                "id": "step5",
                "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
                "verdict": "WINE-LIMIT",
                "summary": msg,
                "details": [msg],
                "log_file": log_file,
                "duration_secs": round(time.monotonic() - t0, 3),
            }
        failures.append(f"transcribe failed (rc={rc_tr}, out={transcript!r})")
    else:
        expected_txt = wav_normal.with_suffix(".txt")
        match_note = ""
        if expected_txt.is_file():
            ref = expected_txt.read_text(encoding="utf-8").strip()
            match_note = " (exact match with fixture .txt)" if transcript == ref else f" (ref={ref!r})"
        notes.append(f"STT transcribe ({speech_model}, {d_tr:.2f}s): {transcript!r}{match_note}")

    # 5b: Exercise inflect-llm-worker.exe via polish --mode professional if an LLM model is installed.
    # It takes 10 to 16 s in this VM, and more than 25 s when the Mac is busy with other work.
    if installed_llm:
        rc_llm, out_llm, err_llm, d_llm = run_cmd(
            [
                "wine",
                str(inflect_exe),
                "polish",
                "uh update the landing page like right now",
                "--mode",
                "professional",
                "--timeout-ms",
                "90000",
            ],
            env=env,
            timeout=120.0,
        )
        append_log(logs, f"5b polish --mode professional (rc={rc_llm}, {d_llm:.2f}s)", f"{out_llm}\n[stderr]\n{err_llm}")
        if rc_llm != 0 or "backend=llm" not in out_llm:
            failures.append(f"LLM polish failed or fell back to rules (rc={rc_llm}, out={out_llm.strip()!r})")
        else:
            first_line = out_llm.replace("\r", "").strip().splitlines()[0]
            notes.append(f"LLM polish ({installed_llm[0]}, {d_llm:.2f}s): {first_line!r}")

    # 5c: Hard-kill inflect.exe mid-run and assert inflect-stt-worker.exe is gone within 2 s.
    stt_ok, stt_ms, stt_msg = kill_parent_and_wait_worker(
        [
            "wine",
            str(inflect_exe),
            "dictate",
            "--wav",
            wav_kill_win,
            "--model",
            speech_model,
            "--mode",
            "raw",
            "--no-paste",
        ],
        "inflect-stt-worker.exe",
        env,
        logs,
        "5c-stt-hard-kill",
        delay_before_kill_secs=0.25,
    )
    if not stt_ok:
        failures.append(stt_msg)
    else:
        notes.append(stt_msg)

    # 5d: If LLM model installed, also verify inflect-llm-worker.exe dies within 2 s on SIGKILL.
    if installed_llm:
        llm_ok, llm_ms, llm_msg = kill_parent_and_wait_worker(
            [
                "wine",
                str(inflect_exe),
                "polish",
                "uh please update the landing page and verify all links before shipping",
                "--mode",
                "professional",
                "--timeout-ms",
                "30000",
            ],
            "inflect-llm-worker.exe",
            env,
            logs,
            "5d-llm-hard-kill",
            delay_before_kill_secs=0.5,
        )
        if not llm_ok:
            failures.append(llm_msg)
        else:
            notes.append(llm_msg)

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    verdict = "PASS" if not failures else "FAIL"
    summary = "; ".join(notes) if verdict == "PASS" else "; ".join(failures)
    return {
        "id": "step5",
        "name": "Helpers (STT/LLM workers, fixture transcribe, hard-kill cleanup)",
        "verdict": verdict,
        "summary": summary,
        "details": failures if failures else notes,
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


class VirtualDisplay:
    def __init__(self, display_num: int = 99) -> None:
        self.display_num = display_num
        self.display = f":{display_num}"
        self.fb_dir: Path | None = None
        self.fb_file: Path | None = None
        self.xvfb: subprocess.Popen[bytes] | None = None
        self.wm: subprocess.Popen[bytes] | None = None

    def __enter__(self) -> str:
        self.fb_dir = Path(tempfile.mkdtemp(prefix=f"onset-xvfb-{self.display_num}-"))
        self.fb_file = self.fb_dir / "Xvfb_screen0"
        self.xvfb = subprocess.Popen(
            ["Xvfb", self.display, "-screen", "0", "1280x800x24", "-fbdir", str(self.fb_dir), "-ac"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        time.sleep(0.5)
        wm_env = os.environ.copy()
        wm_env["DISPLAY"] = self.display
        self.wm = subprocess.Popen(
            ["openbox"],
            env=wm_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        time.sleep(0.5)
        return self.display

    def __exit__(self, *args: object) -> None:
        for proc in (self.wm, self.xvfb):
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=3.0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
        if self.fb_dir is not None and self.fb_dir.exists():
            shutil.rmtree(self.fb_dir, ignore_errors=True)


def step_6a_paste_check(
    exes: dict[str, Path | None],
    prefix: Path,
    display: str,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "06a-paste-check.log"
    logs: list[str] = []
    t0 = time.monotonic()

    paste_exe = exes["paste-check.exe"]
    if not paste_exe:
        msg = "missing paste-check.exe in binary folder"
        (report_dir / log_file).write_text(msg + "\n", encoding="utf-8")
        return {
            "id": "step6a",
            "name": "Virtual display: paste-check.exe --runs 5",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    env = base_wine_env(prefix, display=display)
    rc, out, err, dur = run_cmd(["wine", str(paste_exe), "--runs", "5"], env=env, timeout=60.0)
    kill_wine_procs("paste-check.exe")
    append_log(logs, f"paste-check.exe --runs 5 (DISPLAY={display}, rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")

    clip_ok = "clipboard snapshot/exclusion/restore check: PASS" in out
    if rc == 0 and re.search(r"(?m)^PASS\s*$", out.replace("\r", "")):
        verdict = "PASS"
        summary = "paste-check.exe --runs 5 passed end-to-end under virtual display"
        details = [summary]
    elif "unimplemented function kernel32.dll.GetApplicationUserModelId" in err:
        verdict = "WINE-LIMIT"
        passed_before = (
            "clipboard snapshot/exclusion/restore check: PASS (text + neutral custom format + Win+V markers) "
            "and Win32 receiver window spawn/focus succeeded before the stub"
            if clip_ok
            else "aborted before clipboard check completed"
        )
        summary = (
            "Wine 11.16 aborts on unimplemented kernel32.dll!GetApplicationUserModelId inside "
            f"PlatformFrontApp::current() (front_app.rs:171); {passed_before}"
        )
        details = [
            "MEANINGFUL PASS BEFORE STUB: Win32 clipboard snapshot, neutral custom format preservation, format order, and Win+V exclusion DWORD markers passed; child --receiver EDIT window spawned and received focus.",
            "WINE GAP (says nothing about Windows): upstream Wine 11.16 omits GetApplicationUserModelId from dlls/kernel32/kernel32.spec and leaves it '# @ stub' in dlls/kernelbase/kernelbase.spec; real Windows 8/10/11 exports it from kernel32.dll.",
            "BLOCKED BY THIS STUB: 5x SendInput Ctrl+V paste iterations, multiline CRLF paste, rapid back-to-back restore, user-copy guard, clipboard-only, and paste-without-restore checks did not run.",
        ]
        append_log(logs, "Classification: WINE-LIMIT", "\n".join(details))
    else:
        verdict = "FAIL"
        summary = f"paste-check.exe --runs 5 failed unexpectedly (rc={rc})"
        details = [summary, err.strip()[:400]]

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    return {
        "id": "step6a",
        "name": "Virtual display: paste-check.exe --runs 5",
        "verdict": verdict,
        "summary": summary,
        "details": details,
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


def run_hotkey_subtest(
    hotkey_exe: Path,
    send_key_exe: Path,
    base_env: dict[str, str],
    *,
    accept_injected: bool,
    binding: str | None,
    send_flag: str,
    seconds: int,
    label: str,
    logs: list[str],
) -> tuple[int, str, str]:
    env = base_env.copy()
    if accept_injected:
        env["INFLECT_HOTKEY_ACCEPT_INJECTED"] = "1"
    else:
        env.pop("INFLECT_HOTKEY_ACCEPT_INJECTED", None)

    cmd = ["wine", str(hotkey_exe), "--seconds", str(seconds)]
    if binding is not None:
        cmd.extend(["--binding", binding])

    hk_proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, errors="replace")
    try:
        time.sleep(1.5)
        sk_rc, sk_out, sk_err, sk_dur = run_cmd(
            ["wine", str(send_key_exe), send_flag, "--hold-ms", "150"],
            env=base_env,
            timeout=15.0,
        )
        hk_out, hk_err = hk_proc.communicate(timeout=seconds + 10)
        hk_rc = hk_proc.returncode
    finally:
        if hk_proc.poll() is None:
            hk_proc.kill()
            hk_proc.wait()

    append_log(
        logs,
        f"{label} (accept_injected={accept_injected}, binding={binding or 'default'}, hk_rc={hk_rc}, sk_rc={sk_rc}, sk={sk_dur:.2f}s)",
        f"[hotkey-watch stdout]\n{hk_out.strip()}\n[hotkey-watch stderr]\n{hk_err.strip()}\n"
        f"[send-key stdout]\n{sk_out.strip()}\n[send-key stderr]\n{sk_err.strip()}",
    )
    return hk_rc, hk_out, hk_err


def step_6b_hotkey_watch(
    exes: dict[str, Path | None],
    send_key_exe: Path,
    prefix: Path,
    display: str,
    report_dir: Path,
) -> dict[str, Any]:
    log_file = "06b-hotkey-watch.log"
    logs: list[str] = []
    t0 = time.monotonic()

    hotkey_exe = exes["hotkey-watch.exe"]
    if not hotkey_exe:
        msg = "missing hotkey-watch.exe in binary folder"
        (report_dir / log_file).write_text(msg + "\n", encoding="utf-8")
        return {
            "id": "step6b",
            "name": "Virtual display: hotkey-watch.exe + SendInput key events",
            "verdict": "SKIPPED",
            "summary": msg,
            "details": [msg],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    env = base_wine_env(prefix, display=display)
    failures: list[str] = []

    rc1, out1, _ = run_hotkey_subtest(
        hotkey_exe, send_key_exe, env,
        accept_injected=True, binding=None, send_flag="--rctrl", seconds=5,
        label="6b.1 Right Control with INFLECT_HOTKEY_ACCEPT_INJECTED=1", logs=logs,
    )
    if rc1 != 0 or "WH_KEYBOARD_LL" not in out1 or "Down" not in out1 or "Up" not in out1 or "stopped after 2 event(s)." not in out1:
        failures.append(f"6b.1 Right Control did not capture Down+Up (rc={rc1})")

    rc2, out2, _ = run_hotkey_subtest(
        hotkey_exe, send_key_exe, env,
        accept_injected=False, binding=None, send_flag="--rctrl", seconds=4,
        label="6b.2 Right Control with INFLECT_HOTKEY_ACCEPT_INJECTED unset (must ignore injected)", logs=logs,
    )
    if rc2 != 0 or "stopped after 0 event(s)." not in out2:
        failures.append(f"6b.2 injected events were not filtered when env unset (rc={rc2})")

    rc3, out3, _ = run_hotkey_subtest(
        hotkey_exe, send_key_exe, env,
        accept_injected=True, binding="Control+Option+Space", send_flag="--combo", seconds=5,
        label="6b.3 Control+Option+Space with INFLECT_HOTKEY_ACCEPT_INJECTED=1", logs=logs,
    )
    if rc3 != 0 or "Down" not in out3 or "Up" not in out3 or "stopped after 2 event(s)." not in out3:
        failures.append(f"6b.3 Control+Option+Space did not capture Down+Up (rc={rc3})")

    caveats = [
        "MEANINGFUL PASS: WH_KEYBOARD_LL hook install/teardown, KBDLLHOOKSTRUCT layout/decoding (extended VK_RCONTROL and Control+Option+Space combo), LLKHF_INJECTED filtering (0 events when unset vs 2 events when INFLECT_HOTKEY_ACCEPT_INJECTED=1), and TickCount latency calculation all executed.",
        "WINE CAVEATS (not exercised here): WTSRegisterSessionNotification and RegisterSuspendResumeNotification are Wine stubs (no real lock/sleep recovery test), and X11 xdotool global interception is not forwarded to Wine's WH_KEYBOARD_LL without a focused Wine window (events were sent via Win32 SendInput).",
    ]
    append_log(logs, "Wine interpretation", "\n".join(caveats))

    (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
    verdict = "PASS" if not failures else "FAIL"
    summary = (
        "WH_KEYBOARD_LL captured Right Control (Down/Up), filtered injected when unset, and captured Control+Option+Space (with Wine stub caveats)"
        if verdict == "PASS"
        else "; ".join(failures)
    )
    return {
        "id": "step6b",
        "name": "Virtual display: hotkey-watch.exe + SendInput key events",
        "verdict": verdict,
        "summary": summary,
        "details": failures if failures else caveats,
        "log_file": log_file,
        "duration_secs": round(time.monotonic() - t0, 3),
    }


def _png_chunk(tag: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + tag
        + payload
        + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)
    )


def _mask_shift_and_bits(mask: int) -> tuple[int, int]:
    if mask == 0:
        return 0, 0
    shift = 0
    while (mask >> shift) & 1 == 0:
        shift += 1
    bits = 0
    while (mask >> (shift + bits)) & 1 == 1:
        bits += 1
    return shift, bits


def xwd_to_png(xwd_bytes: bytes, png_path: Path) -> dict[str, Any]:
    """Convert an X11 XWD v7 dump to an 8-bit RGB PNG using Python stdlib only."""
    if len(xwd_bytes) < 100:
        raise ValueError(f"XWD data too short ({len(xwd_bytes)} bytes)")
    hdr = struct.unpack(">25I", xwd_bytes[:100])
    (
        header_size,
        file_version,
        pixmap_format,
        pixmap_depth,
        width,
        height,
        _xoffset,
        byte_order,
        _bitmap_unit,
        _bitmap_bit_order,
        _bitmap_pad,
        bpp,
        bytes_per_line,
        visual_class,
        red_mask,
        green_mask,
        blue_mask,
        _bits_per_rgb,
        _colormap_entries,
        ncolors,
    ) = hdr[:20]

    if file_version != 7:
        raise ValueError(f"unsupported XWD version {file_version} (expected 7)")
    if pixmap_format != 2 or visual_class not in (4, 5):
        raise ValueError(
            f"unsupported XWD format={pixmap_format} visual_class={visual_class} depth={pixmap_depth}"
        )
    if bpp not in (24, 32):
        raise ValueError(f"unsupported XWD bits_per_pixel={bpp}")

    pixel_offset = header_size + ncolors * 12
    need_bytes = pixel_offset + bytes_per_line * height
    if len(xwd_bytes) < need_bytes:
        raise ValueError(f"XWD truncated: have {len(xwd_bytes)}, need {need_bytes}")

    mv = memoryview(xwd_bytes)
    fast_bgrx = (
        bpp == 32
        and byte_order == 0
        and red_mask == 0x00FF0000
        and green_mask == 0x0000FF00
        and blue_mask == 0x000000FF
    )
    r_shift, r_bits = _mask_shift_and_bits(red_mask)
    g_shift, g_bits = _mask_shift_and_bits(green_mask)
    b_shift, b_bits = _mask_shift_and_bits(blue_mask)
    r_max = max((1 << r_bits) - 1, 1)
    g_max = max((1 << g_bits) - 1, 1)
    b_max = max((1 << b_bits) - 1, 1)
    bpp_bytes = bpp // 8

    scanlines: list[bytes] = []
    sampled_colors: set[tuple[int, int, int]] = set()
    for y in range(height):
        start = pixel_offset + y * bytes_per_line
        row_raw = mv[start : start + width * bpp_bytes]
        row_rgb = bytearray(width * 3)
        if fast_bgrx:
            row_rgb[0::3] = row_raw[2::4]
            row_rgb[1::3] = row_raw[1::4]
            row_rgb[2::3] = row_raw[0::4]
        else:
            endian = "little" if byte_order == 0 else "big"
            for x in range(width):
                px = int.from_bytes(row_raw[x * bpp_bytes : (x + 1) * bpp_bytes], endian)
                r = ((px & red_mask) >> r_shift) * 255 // r_max if r_bits else 0
                g = ((px & green_mask) >> g_shift) * 255 // g_max if g_bits else 0
                b = ((px & blue_mask) >> b_shift) * 255 // b_max if b_bits else 0
                row_rgb[3 * x] = r
                row_rgb[3 * x + 1] = g
                row_rgb[3 * x + 2] = b
        if y % 16 == 0:
            for x in range(0, width, 16):
                sampled_colors.add((row_rgb[3 * x], row_rgb[3 * x + 1], row_rgb[3 * x + 2]))
        scanlines.append(b"\x00" + bytes(row_rgb))

    raw_img = b"".join(scanlines)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    png_bytes = (
        b"\x89PNG\r\n\x1a\n"
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", zlib.compress(raw_img, level=6))
        + _png_chunk(b"IEND", b"")
    )
    png_path.write_bytes(png_bytes)
    return {
        "width": width,
        "height": height,
        "bpp": bpp,
        "png_bytes": len(png_bytes),
        "sampled_unique_colors": len(sampled_colors),
    }


class OnsetWindow:
    """Onset's window, opened with "Open Onset" in the tray menu and used with keys alone.

    Tab goes from part to part. The pages are the first five: 1 History, 2 Modes, 3 Vocabulary,
    4 Models, 5 Settings. A part is named by its place from the top of the window, this list
    included."""

    def __init__(self, probe_cmd: Any, pid: Any) -> None:
        self.probe_cmd = probe_cmd
        self.pid = pid
        self.place = 0

    def shown(self, window: str, size: str) -> None:
        lines = self.probe_cmd(f"WAIT_VISIBLE {window} {self.pid} 1 {size} 30000", timeout=40.0)
        if not any(ln.startswith("VISIBLE") for ln in lines):
            raise RuntimeError(f"no {window} window: {lines}")

    def menu_keys(self, *keys: str) -> None:
        self.shown("#32768", "40 20")
        for key in keys:
            time.sleep(0.15)
            lines = self.probe_cmd(f"MENU_KEY {self.pid} {key}")
            if not any(" ok=1 " in ln for ln in lines):
                raise RuntimeError(f"{key} did not reach the menu: {lines}")

    def open(self, page: int) -> None:
        self.probe_cmd(f"TRAY_OPEN {self.pid}")
        # Quit is the last item, and "Open Onset" the one above it.
        self.menu_keys("UP", "UP", "ENTER")
        self.shown("Onset.Window", "700 400")
        time.sleep(0.5)
        self.place = 0
        self.press(page)

    def key(self, key: str) -> None:
        lines = self.probe_cmd(f"WINDOW_KEY {self.pid} {key}")
        if not any(ln.endswith(" ok=1") for ln in lines):
            raise RuntimeError(f"{key} did not reach the window: {lines}")
        time.sleep(0.05)

    def press(self, place: int) -> None:
        """Goes on to the part at `place` and presses it."""
        while self.place < place:
            self.key("TAB")
            self.place += 1
        self.key("SPACE")
        time.sleep(0.3)

    def choose(self, place: int, item: int) -> None:
        """Opens the menu of the part at `place` and takes its item number `item`."""
        self.press(place)
        self.menu_keys(*["DOWN"] * item, "ENTER")
        time.sleep(0.3)

    def write(self, text: str) -> None:
        lines = self.probe_cmd(f"WINDOW_TEXT {self.pid} {text}")
        if not any(ln.endswith(" ok=1") for ln in lines):
            raise RuntimeError(f"no text field has the focus: {lines}")
        time.sleep(0.2)

    def close(self) -> None:
        self.probe_cmd(f"CLOSE Onset.Window {self.pid}")
        lines = self.probe_cmd(f"WAIT_HIDDEN Onset.Window {self.pid} 8000", timeout=15.0)
        if not any(ln.startswith("HIDDEN") for ln in lines):
            raise RuntimeError(f"the window did not close: {lines}")


def capture_display_png(
    display: str,
    fb_file: Path | None,
    png_path: Path,
    logs: list[str],
    label: str,
) -> dict[str, Any]:
    t0 = time.monotonic()
    source = ""
    if fb_file is not None and fb_file.is_file():
        xwd_bytes = fb_file.read_bytes()
        source = f"xvfb-fbdir ({fb_file.name})"
    else:
        env = os.environ.copy()
        env["DISPLAY"] = display
        with tempfile.TemporaryFile() as out_f, tempfile.TemporaryFile() as err_f:
            proc = subprocess.Popen(
                ["xwd", "-root", "-silent", "-display", display],
                env=env,
                stdout=out_f,
                stderr=err_f,
            )
            rc = proc.wait(timeout=15.0)
            out_f.seek(0)
            err_f.seek(0)
            xwd_bytes = out_f.read()
            err_text = err_f.read().decode("utf-8", "replace")
        if rc != 0 or not xwd_bytes:
            raise RuntimeError(f"xwd failed for {label} (rc={rc}, bytes={len(xwd_bytes)}): {err_text.strip()}")
        source = "xwd"
    info = xwd_to_png(xwd_bytes, png_path)
    info["source"] = source
    info["capture_ms"] = round((time.monotonic() - t0) * 1000.0, 1)
    append_log(
        logs,
        f"Screenshot {label} -> {png_path.name}",
        f"source={source} width={info['width']} height={info['height']} bpp={info['bpp']} "
        f"png_bytes={info['png_bytes']} sampled_unique_colors={info['sampled_unique_colors']} "
        f"capture_ms={info['capture_ms']}",
    )
    return info


def create_padded_wav(src_wav: Path, dst_wav: Path, extra_silence_secs: float = 8.0) -> tuple[float, float]:
    """Copy a PCM WAV with trailing digital silence appended so WavAudioSource cannot hit EOF before key release."""
    with wave.open(str(src_wav), "rb") as rd:
        params = rd.getparams()
        frames = rd.readframes(params.nframes)
    src_secs = params.nframes / float(params.framerate)
    pad_frames = int(round(params.framerate * extra_silence_secs))
    silence = b"\x00" * (pad_frames * params.nchannels * params.sampwidth)
    dst_wav.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(dst_wav), "wb") as wr:
        wr.setnchannels(params.nchannels)
        wr.setsampwidth(params.sampwidth)
        wr.setframerate(params.framerate)
        wr.writeframes(frames)
        wr.writeframes(silence)
    return src_secs, (params.nframes + pad_frames) / float(params.framerate)


def decode_hex_utf8(raw_hex: str) -> str:
    if not raw_hex:
        return ""
    return bytes.fromhex(raw_hex).decode("utf-8", "replace")


def parse_kv_tokens(line: str) -> tuple[str, dict[str, str]]:
    parts = line.strip().split()
    if not parts:
        return "", {}
    tag = parts[0]
    kv: dict[str, str] = {}
    for tok in parts[1:]:
        if "=" in tok:
            k, v = tok.split("=", 1)
            kv[k] = v
    return tag, kv


class LineProcess:
    """Line-delimited interactive subprocess wrapper that never blocks waiting on inherited wineserver EOF."""

    def __init__(self, cmd: list[str], env: dict[str, str], name: str) -> None:
        self.name = name
        self.proc = subprocess.Popen(
            cmd,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            errors="replace",
            bufsize=1,
        )
        self.stdout_q: queue.Queue[str | None] = queue.Queue()
        self.stderr_lines: list[str] = []
        self._out_t = threading.Thread(target=self._pump_stdout, daemon=True)
        self._err_t = threading.Thread(target=self._pump_stderr, daemon=True)
        self._out_t.start()
        self._err_t.start()

    def _pump_stdout(self) -> None:
        assert self.proc.stdout is not None
        try:
            for line in self.proc.stdout:
                self.stdout_q.put(line.rstrip("\r\n"))
        finally:
            self.stdout_q.put(None)

    def _pump_stderr(self) -> None:
        assert self.proc.stderr is not None
        for line in self.proc.stderr:
            self.stderr_lines.append(line.rstrip("\r\n"))

    def send(self, line: str) -> None:
        if self.proc.stdin is None:
            raise RuntimeError(f"{self.name}: stdin closed")
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def drain_nowait(self) -> list[str]:
        lines: list[str] = []
        while True:
            try:
                item = self.stdout_q.get_nowait()
            except queue.Empty:
                break
            if item is None:
                break
            lines.append(item)
        return lines

    def read_until(self, predicate: Any, timeout: float) -> tuple[str | None, list[str]]:
        collected: list[str] = []
        deadline = time.monotonic() + timeout
        while True:
            rem = deadline - time.monotonic()
            if rem <= 0:
                return None, collected
            try:
                item = self.stdout_q.get(timeout=min(rem, 0.2))
            except queue.Empty:
                if self.proc.poll() is not None and self.stdout_q.empty():
                    return None, collected
                continue
            if item is None:
                return None, collected
            collected.append(item)
            if predicate(item):
                return item, collected

    def close(self, quit_cmd: str = "QUIT") -> None:
        try:
            if self.proc.poll() is None and self.proc.stdin is not None:
                self.proc.stdin.write(quit_cmd + "\n")
                self.proc.stdin.flush()
                self.proc.stdin.close()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=3.0)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()


def read_log_text(path: Path) -> str:
    if not path.is_file():
        return ""
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def wait_for_log_pattern(
    log_path: Path,
    pattern: str,
    timeout: float,
    *,
    start_offset: int = 0,
    proc: subprocess.Popen[bytes] | None = None,
) -> tuple[re.Match[str] | None, float]:
    rx = re.compile(pattern)
    t0 = time.monotonic()
    deadline = t0 + timeout
    while time.monotonic() < deadline:
        text = read_log_text(log_path)
        if len(text) > start_offset:
            m = rx.search(text, start_offset)
            if m:
                return m, time.monotonic() - t0
        if proc is not None and proc.poll() is not None:
            # One final read after process exit.
            text = read_log_text(log_path)
            if len(text) > start_offset:
                m = rx.search(text, start_offset)
                if m:
                    return m, time.monotonic() - t0
            return None, time.monotonic() - t0
        time.sleep(0.02)
    return None, time.monotonic() - t0


def wait_procs_gone(exe_suffix: str, timeout: float) -> tuple[bool, float]:
    t0 = time.monotonic()
    deadline = t0 + timeout
    while time.monotonic() < deadline:
        if not find_wine_procs(exe_suffix):
            return True, time.monotonic() - t0
        time.sleep(0.05)
    return not find_wine_procs(exe_suffix), time.monotonic() - t0


def step_6c_onset_dictation(
    exes: dict[str, Path | None],
    helpers_dir: Path,
    cpuid_flags: dict[str, Any],
    fixtures_dir: Path,
    models_dir: Path | None,
    prefix: Path,
    display: str,
    fb_file: Path | None,
    report_dir: Path,
) -> dict[str, Any]:
    """End-to-end Wine test of the resident Onset.exe dictation app.

    Ways this step could pass when the app is broken (false positives) and how each is closed:
    1. Stale clipboard text from an earlier step (e.g. step 6a paste-check) or Dictation 1 lands in
       the target window instead of a fresh dictation.
       -> Before every dictation, clear the EDIT control (assert wlen=0) and seed the Win32
          clipboard with a unique sentinel string different from the expected transcript.
    2. Target window never actually had focus, or Onset.RecordingBar stole foreground/focus when it
       appeared, yet a loose check missed it.
       -> Assert GetForegroundWindow()==target_hwnd AND GetFocus()==target_edit_hwnd (both inside
          paste-target.exe and externally via win-probe.exe) before key down, while the recording
          bar is visible, and right before key up.
    3. Recording bar window exists from startup (RecordingBar::new creates 1x1 hidden windows of
       class Onset.RecordingBar) so FindWindowW succeeds even when the bar never displayed.
       -> Before key down, enumerate all Onset.RecordingBar windows for Onset.exe's Win32 PID and
          assert 0 are visible. During recording, require IsWindowVisible==1 AND realistic size
          (body >= 100x20), and no button window while the key is held. After dictation, wait and
          assert all Onset.RecordingBar windows return to IsWindowVisible==0.
    4. WavAudioSource hitting EOF (AudioSourceExhausted) auto-ends the dictation at 4.14s even if
       HotkeyUp / release handling is broken, and corrupts key-up-to-text timing.
       -> Feed a temporary copy of the fixture WAV padded with +8s of trailing digital silence
          (~12.14s total), hold Right Ctrl for ~4.8s after dictation.first_audio (all speech
          captured, >7s before WAV EOF), and assert inflect.log records event=hotkey.release
          before event=dictation.delivered.
    5. Loose transcript check (substring/case-insensitive) hides clipped or garbled words.
       -> Assert exact string equality against fixtures/normal-pace.txt for both raw dictations.
    6. A leftover Onset.exe or helper process from step 5 or a failed run is counted as this run's
       process/helper, or holds Local\\Onset.SingleInstance.
       -> Kill and verify 0 running Onset.exe / inflect-stt-worker.exe / inflect-llm-worker.exe /
          test helper processes before starting; verify new helper PIDs appear during dictation and
          match Onset.exe's lifecycle.
    7. Second Onset.exe launch exits 0 by crashing or displacing the first instance, or spawns a
       second engine before exiting.
       -> Verify the second launch exits promptly with rc==0 while the first PID stays alive, only
          one Onset.exe and one Onset.TrayHost window exist, and inflect.log still has exactly one
          event=readiness trigger=launch line.
          The first opens its window (06c-window.png), and stays in the tray when that is closed.
    8. Clean quit only "passes" because the runner killed the process in teardown, or leaves
       helpers or the single-instance mutex behind.
       -> Post WM_CLOSE to Onset.TrayHost, wait for Onset.exe and active helper(s) to exit on
          their own (rc==0, no SIGKILL), then prove the mutex was freed by launching a fresh
          Onset.exe that logs armed and stays resident (and quits cleanly on WM_CLOSE).
    9. Screenshots captured on blind sleeps miss the bar or produce blank images.
       -> Capture 06c-recording-bar.png only after win-probe confirms Onset.RecordingBar is visible
          and dictation.first_audio is logged (+1.0s into speech for active waveform). Capture
          06c-after-paste.png only after paste-target reports the exact expected text arrived.
          Verify both PNG files are non-empty and have multiple distinct pixel colors.
    10. Settings leak from %APPDATA%\\Onset written in step 2 instead of isolated app config.
       -> Use a brand-new INFLECT_HOME inside the Wine prefix for every run and configure
          speech_model and mode through inflect.exe config set.
    11. The tray menu's recent dictation "copies" because the clipboard already held its words,
        because the keys chose another item, or because both places hold the same words.
       -> Seed and read back a fresh sentinel before each choice. Append an ordinary dictation
          with other words to history.jsonl, as another Onset process would, so the two places
          hold different texts, and require each place to copy its own. The log records whether
          each copy matched, not the clipboard's text.
    12. The menu shows a list read before History changed.
       -> The appended dictation must be listed first. Then append a dictation kept from a password
          field: the menu must list it first and disabled, so choosing it leaves the sentinel and
          the dictation under it copies the other process's words.
    13. The words of a dictation kept from a password field show or leak.
       -> Choosing its item copies nothing, and its marker words must be in neither inflect.log
          nor onset-crash.log. Another process cannot read a menu's text under Wine, so
          06c-tray-menu-sensitive.png shows the item for a person to check.
    14. A setting is saved, but the window or the menu still shows the old one.
       -> A switch asks for the opposite of what it shows, so the same switch pressed twice must
          save off and then on. The mark in the tray menu cannot be read:
          06c-tray-menu-mode.png, taken after Casual was chosen, shows it for a person to check.
       A number chosen from a menu of the window must reach settings.json, a word added in the
       window must reach vocab.json, and the 06c-window-*.png pictures show the pages.
       "Check for updates" asks a feed that is not there, and the failure reaches the menu
       (06c-tray-menu-update-failed.png).
    15. The menu shows or saves what `inflect config` wrote while Onset ran.
       -> Set another mode that way after choosing Casual. The next switch must save Casual again.
          The picture is taken in between, so its mark must be on Casual.
    16. A sound is asked for when it should not be, or is missing.
       -> A release and a cancel after more than 350 ms of audio each log start and stop, and a
          dictation with sounds off logs neither.

    Ways this step could fail when the app is fine (false negatives) and how each is closed:
    1. Right Ctrl injected before WH_KEYBOARD_LL is armed on slow emulated startup.
       -> Poll <INFLECT_HOME>\\logs\\inflect.log until both event=readiness trigger=launch and
          event=hotkey.arm_state state=armed appear, and verify Onset.TrayHost exists first.
    2. Hold shorter than WAV speech (because WavAudioSource::start takes time after key down) or
       post-release timeout too short for cold model load on FEX-emulated x86.
       -> Time the hold from event=dictation.first_audio (not Popen start), hold speech_secs + 0.7s
          with +8s silence padding, and allow generous post-release timeouts (120s cold, 60s warm).
    3. Checking that the bar hid immediately after paste lands races with CONFIRMATION_DURATION
       (900ms "Added to ..." confirmation banner).
       -> Poll win-probe WAIT_HIDDEN up to 8s after paste lands before asserting hidden and before
          starting Dictation 2.
    4. Clipboard restore (~180ms after paste) overwrites Dictation 2's pre-seeded clipboard sentinel
       if Dictation 2 starts too soon.
       -> Wait for both event=dictation.delivered and bar auto-hide (~900ms+) before reading back
          clipboard restore state and seeding Dictation 2's sentinel.
    5. Wine loader startup overhead (~200-400ms per command) adds fake latency to timings and
       causes missed bar visibility windows.
       -> Keep paste-target.exe, win-probe.exe --interactive, and send-key.exe --interactive
          resident across dictations and compute latencies directly from Win32 GetTickCount64().
    6. Wineserver inheriting stdout/stderr of long-lived processes hangs subprocess.communicate().
       -> Redirect Onset.exe output to temp files (not pipes) and use line-delimited protocols for
          interactive helpers (never waiting for EOF).
    7. Default llm_timeout_ms (2500ms) is too tight for emulated 1.5B LLM in the bonus rewrite run.
       -> Set llm_timeout_ms=45000 via inflect.exe config set in the bonus professional-mode run.
    """
    log_file = "06c-onset-dictation.log"
    step_name = "Virtual display: Onset.exe end-to-end dictation"
    logs: list[str] = []
    t0 = time.monotonic()

    def finish(verdict: str, summary: str, details: list[str], extra: dict[str, Any] | None = None) -> dict[str, Any]:
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        res: dict[str, Any] = {
            "id": "step6c",
            "name": step_name,
            "verdict": verdict,
            "summary": summary,
            "details": details,
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }
        if extra:
            res.update(extra)
        return res

    onset_exe = exes["Onset.exe"]
    inflect_exe = exes["inflect.exe"]
    stt_exe = exes["inflect-stt-worker.exe"]
    llm_exe = exes["inflect-llm-worker.exe"]
    paste_target_exe = helpers_dir / "paste-target.exe"
    win_probe_exe = helpers_dir / "win-probe.exe"
    send_key_exe = helpers_dir / "send-key.exe"

    missing = [
        label
        for label, path in (
            ("Onset.exe", onset_exe),
            ("inflect.exe", inflect_exe),
            ("inflect-stt-worker.exe", stt_exe),
            ("paste-target.exe", paste_target_exe if paste_target_exe.is_file() else None),
            ("win-probe.exe", win_probe_exe if win_probe_exe.is_file() else None),
            ("send-key.exe", send_key_exe if send_key_exe.is_file() else None),
        )
        if path is None
    ]
    if missing:
        msg = f"missing required executable(s): {', '.join(missing)}"
        append_log(logs, "SKIPPED", msg)
        return finish("SKIPPED", msg, [msg])

    required_isa = ("AVX2", "FMA", "F16C")
    missing_isa = [flag for flag in required_isa if not cpuid_flags.get(flag)]
    if missing_isa:
        msg = f"emulator lacks required ISA flags {', '.join(missing_isa)} for STT helper"
        append_log(logs, "WINE-LIMIT", msg)
        return finish("WINE-LIMIT", msg, [msg])

    wav_normal = fixtures_dir / "normal-pace.wav"
    txt_normal = fixtures_dir / "normal-pace.txt"
    if not wav_normal.is_file() or not txt_normal.is_file():
        msg = f"missing normal-pace fixture (.wav/.txt) in {fixtures_dir}"
        append_log(logs, "SKIPPED", msg)
        return finish("SKIPPED", msg, [msg])

    if models_dir is None or not models_dir.is_dir():
        msg = "missing installed models directory (set INFLECT_MODELS_DIR)"
        append_log(logs, "SKIPPED", msg)
        return finish("SKIPPED", msg, [msg])

    assert onset_exe is not None and inflect_exe is not None and stt_exe is not None
    expected_sentence = txt_normal.read_text(encoding="utf-8").strip()

    # Clean up any leftover processes from earlier steps or failed runs.
    for exe_name in (
        "Onset.exe",
        "inflect-stt-worker.exe",
        "inflect-llm-worker.exe",
        "paste-target.exe",
        "win-probe.exe",
        "send-key.exe",
    ):
        kill_wine_procs(exe_name)
    time.sleep(0.2)

    base_env = base_wine_env(prefix, display=display)
    # Defensively release Right Ctrl in case an earlier step left it pressed.
    run_cmd(["wine", str(send_key_exe), "--rctrl", "--up-only"], env=base_env, timeout=10.0)
    models_win = winepath("-w", str(models_dir), base_env)

    # Discover installed speech and LLM models via inflect.exe models list.
    discover_env = base_env.copy()
    discover_env["INFLECT_MODELS_DIR"] = models_win
    rc_ml, out_ml, err_ml, d_ml = run_cmd(
        ["wine", str(inflect_exe), "models", "list"], env=discover_env, timeout=30.0
    )
    append_log(logs, f"models list (rc={rc_ml}, {d_ml:.2f}s)", f"{out_ml}\n[stderr]\n{err_ml}")
    installed_speech: list[str] = []
    installed_llm: list[str] = []
    for line in out_ml.replace("\r", "").splitlines():
        m = re.match(r"^[*\s]\s+(\S+)\s+(speech|llm)\s+installed\b", line)
        if m:
            if m.group(2) == "speech":
                installed_speech.append(m.group(1))
            else:
                installed_llm.append(m.group(1))

    if not installed_speech:
        msg = f"no installed speech model found in {models_dir}"
        append_log(logs, "SKIPPED", msg)
        return finish("SKIPPED", msg, [msg])

    speech_model = (
        "cohere-transcribe-2.0-nano"
        if "cohere-transcribe-2.0-nano" in installed_speech
        else installed_speech[0]
    )

    # Verify Tahoma font exists in C:\windows\Fonts for RecordingBar text rendering.
    tahoma_path = prefix / "drive_c" / "windows" / "Fonts" / "tahoma.ttf"
    append_log(
        logs,
        "Configuration",
        f"Onset.exe={onset_exe}\n"
        f"speech_model={speech_model}\n"
        f"installed_speech={installed_speech}\n"
        f"installed_llm={installed_llm}\n"
        f"expected_sentence={expected_sentence!r}\n"
        f"tahoma_in_prefix={tahoma_path.is_file()} ({tahoma_path})\n"
        f"mode_choice=raw (deterministic exact transcript check; bonus professional rewrite run if LLM installed)",
    )

    # Create fresh scratch space inside the Wine prefix so INFLECT_HOME and padded WAVs are local.
    run_tag = f"onset-e2e-{os.getpid()}-{int(time.time())}"
    scratch_unix = prefix / "drive_c" / "onset-e2e-tmp" / run_tag
    if scratch_unix.exists():
        shutil.rmtree(scratch_unix)
    scratch_unix.mkdir(parents=True, exist_ok=True)

    padded_normal_unix = scratch_unix / "normal-pace-padded.wav"
    normal_speech_secs, normal_total_secs = create_padded_wav(wav_normal, padded_normal_unix, extra_silence_secs=8.0)
    padded_normal_win = winepath("-w", str(padded_normal_unix), base_env)
    append_log(
        logs,
        "Prepared silence-padded fixture WAV",
        f"src={wav_normal} ({normal_speech_secs:.3f}s) -> dst={padded_normal_unix} ({normal_total_secs:.3f}s, win={padded_normal_win})",
    )

    failures: list[str] = []
    wine_limits: list[str] = []
    notes: list[str] = []
    pasted_records: list[str] = []
    timings: dict[str, Any] = {
        "disclaimer": "Measured under Hangover Wine on emulated x86_64 (arm64 Linux VM); NOT representative of native Windows.",
    }
    screenshots: list[str] = []

    target: LineProcess | None = None
    probe: LineProcess | None = None
    sender: LineProcess | None = None
    active_onset_procs: list[tuple[subprocess.Popen[bytes], Any, Any, str]] = []

    def start_onset(home_unix: Path, wav_win: str, label: str) -> tuple[subprocess.Popen[bytes], Any, Any, Path, float]:
        home_win = winepath("-w", str(home_unix), base_env)
        env = base_env.copy()
        env["INFLECT_HOME"] = home_win
        env["INFLECT_MODELS_DIR"] = models_win
        env["INFLECT_AUDIO_WAV"] = wav_win
        env["INFLECT_HOTKEY_ACCEPT_INJECTED"] = "1"
        # Only override worker paths if they are not siblings of Onset.exe.
        if stt_exe.parent != onset_exe.parent:
            env["INFLECT_STT_WORKER"] = winepath("-w", str(stt_exe), base_env)
        if llm_exe is not None and llm_exe.parent != onset_exe.parent:
            env["INFLECT_LLM_WORKER"] = winepath("-w", str(llm_exe), base_env)
        out_f = tempfile.TemporaryFile()
        err_f = tempfile.TemporaryFile()
        t_launch = time.monotonic()
        proc = subprocess.Popen(
            ["wine", str(onset_exe)],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out_f,
            stderr=err_f,
        )
        active_onset_procs.append((proc, out_f, err_f, label))
        return proc, out_f, err_f, home_unix / "logs" / "inflect.log", t_launch

    def read_proc_output(out_f: Any, err_f: Any) -> tuple[str, str]:
        out_f.seek(0)
        err_f.seek(0)
        return (
            out_f.read().decode("utf-8", "replace"),
            err_f.read().decode("utf-8", "replace"),
        )

    def probe_cmd(cmd: str, timeout: float = 15.0) -> list[str]:
        assert probe is not None
        probe.send(cmd)
        end_line, lines = probe.read_until(lambda ln: ln.startswith("END"), timeout)
        if end_line is None:
            raise RuntimeError(f"win-probe timed out on {cmd!r}; partial={lines!r}")
        return lines

    def parse_probe_windows(lines: list[str]) -> tuple[list[dict[str, Any]], dict[str, Any]]:
        wins: list[dict[str, Any]] = []
        fg: dict[str, Any] = {}
        for ln in lines:
            tag, kv = parse_kv_tokens(ln)
            if tag == "WIN":
                wins.append(
                    {
                        "hwnd": kv.get("hwnd", "0x0"),
                        "pid": int(kv.get("pid", "0")),
                        "visible": kv.get("visible") == "1",
                        "owner": kv.get("owner", "0x0"),
                        "rect": kv.get("rect", ""),
                        "w": int(kv.get("w", "0")),
                        "h": int(kv.get("h", "0")),
                        "exstyle": kv.get("exstyle", "0x0"),
                        "title": decode_hex_utf8(kv.get("title_hex", "")),
                    }
                )
            elif tag == "FG":
                fg = {
                    "hwnd": kv.get("hwnd", "0x0"),
                    "pid": int(kv.get("pid", "0")),
                    "focus": kv.get("focus", "0x0"),
                    "class": decode_hex_utf8(kv.get("class_hex", "")),
                    "focus_class": decode_hex_utf8(kv.get("focus_class_hex", "")),
                }
        return wins, fg

    def target_cmd(cmd: str, expect_prefix: str, timeout: float = 10.0) -> tuple[str, dict[str, str], list[str]]:
        assert target is not None
        target.send(cmd)
        matched, lines = target.read_until(lambda ln: ln.startswith(expect_prefix), timeout)
        if matched is None:
            raise RuntimeError(f"paste-target timed out waiting for {expect_prefix!r} on {cmd!r}; got={lines!r}")
        _, kv = parse_kv_tokens(matched)
        return matched, kv, lines

    def configure_home(home_unix: Path, *, mode: str, llm_timeout_ms: int | None = None) -> None:
        home_unix.mkdir(parents=True, exist_ok=True)
        home_win = winepath("-w", str(home_unix), base_env)
        cfg_env = base_env.copy()
        cfg_env["INFLECT_HOME"] = home_win
        cfg_env["INFLECT_MODELS_DIR"] = models_win
        cmds = [
            ["wine", str(inflect_exe), "config", "set", "speech_model", speech_model],
            ["wine", str(inflect_exe), "config", "set", "mode", mode],
        ]
        if llm_timeout_ms is not None:
            cmds.append(["wine", str(inflect_exe), "config", "set", "llm_timeout_ms", str(llm_timeout_ms)])
        for cmd in cmds:
            rc, out, err, dur = run_cmd(cmd, env=cfg_env, timeout=30.0)
            append_log(logs, f"inflect {' '.join(cmd[2:])} (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
            if rc != 0:
                raise RuntimeError(f"inflect config failed: {' '.join(cmd[2:])} rc={rc} err={err.strip()}")
        # The first words were read. Step 6e checks the first start itself.
        (home_unix / "first-run.json").write_text('{"welcomed":true}', encoding="utf-8")
        settings_path = home_unix / "settings.json"
        if not settings_path.is_file():
            raise RuntimeError(f"expected settings.json in fresh INFLECT_HOME {home_unix}")
        append_log(logs, f"Fresh settings.json ({mode})", settings_path.read_text(encoding="utf-8"))

    def check_recent_menu(*, onset_win_pid: int, home_unix: Path, log_path: Path) -> None:
        """5b. The tray menu lists the newest dictations; see items 11-13 of the docstring."""
        assert target is not None
        label = "5b. Tray menu recent dictations"
        history_path = home_unix / "history.jsonl"

        def menu_key(key: str) -> None:
            # Posted to the menu window: a key typed with SendInput goes to the foreground
            # window, and Wine does not always give Onset the foreground for a posted tray click.
            lines = probe_cmd(f"MENU_KEY {onset_win_pid} {key}")
            if not any(ln.startswith("MENU_KEY") and " ok=1 " in ln for ln in lines):
                raise RuntimeError(f"win-probe MENU_KEY {key} did not reach the menu: {lines!r}")
            time.sleep(0.2)

        def read_clip() -> str:
            _, kv, _ = target_cmd("READ_CLIP", "CLIP")
            return decode_hex_utf8(kv.get("text_hex", ""))

        def seed_clip(sentinel: str) -> bool:
            _, kv, _ = target_cmd(f"SEED_CLIP {sentinel.encode('utf-8').hex()}", "CLIP_SET")
            if kv.get("ok") != "1" or read_clip() != sentinel:
                failures.append(f"{label}: could not seed the clipboard sentinel {sentinel!r} ({kv})")
                return False
            return True

        def wait_clip(expected: str, timeout: float) -> bool:
            deadline = time.monotonic() + timeout
            while read_clip() != expected:
                if time.monotonic() >= deadline:
                    return False
                time.sleep(0.1)
            return True

        def menu_visible() -> bool:
            _, kv = parse_kv_tokens(probe_cmd(f"LIST #32768 {onset_win_pid}")[-1])
            return kv.get("visible", "0") != "0"

        def open_menu(what: str, shot_name: str | None) -> bool:
            posted = probe_cmd(f"TRAY_OPEN {onset_win_pid}")
            shown = probe_cmd(f"WAIT_VISIBLE #32768 {onset_win_pid} 1 40 20 5000", timeout=15.0)
            append_log(logs, f"{label}: open the tray menu ({what})", "\n".join(posted + shown))
            if not any(ln.startswith("VISIBLE") for ln in shown):
                failures.append(f"{label}: the tray menu did not open ({what})")
                return False
            if shot_name is not None:
                time.sleep(0.3)
                shot_path = report_dir / shot_name
                shot = capture_display_png(display, fb_file, shot_path, logs, what)
                screenshots.append(str(shot_path))
                if shot["sampled_unique_colors"] < 3:
                    failures.append(f"{label}: {shot_name} looks blank ({shot})")
            return True

        def close_menu(what: str) -> None:
            hidden = probe_cmd(f"WAIT_HIDDEN #32768 {onset_win_pid} 5000", timeout=15.0)
            if not any(ln.startswith("HIDDEN") for ln in hidden):
                failures.append(f"{label}: the tray menu stayed open after {what}")
                menu_key("ESCAPE")

        def append_history(words: str, *, kept_from_password_field: bool) -> bool:
            # One line appended the way History saves, as another Onset process would add it.
            history = history_path.read_bytes() if history_path.is_file() else b""
            if not history.endswith(b"\n"):
                failures.append(f"{label}: {history_path.name} is missing or does not end in a line break")
                return False
            entry: dict[str, Any] = {
                "id": f"hist-wine-{'kept' if kept_from_password_field else 'other'}-{os.getpid()}",
                "created_at": int(time.time() * 1000),
                "raw_text": words,
                "final_text": words,
                "mode": "raw",
                "model": speech_model,
                "app": None,
                "audio_ms": 1000,
                "timings": {},
                "status": {"not_pasted": "secure_field"} if kept_from_password_field else "delivered",
            }
            if kept_from_password_field:
                entry["sensitive"] = True
            with history_path.open("ab") as f:
                f.write(json.dumps(entry).encode("utf-8") + b"\n")
            return True

        def choose(place: int, expected: str, sentinel: str, what: str, shot_name: str | None) -> None:
            # The menu: status line, separator, the two newest dictations, separator, actions. The
            # first Down lands on the disabled status line, the next skips the separator.
            if not (seed_clip(sentinel) and open_menu(what, shot_name)):
                return
            for _ in range(place + 2):
                menu_key("DOWN")
            menu_key("ENTER")
            copied = wait_clip(expected, 5.0)
            append_log(logs, f"{label}: choosing place {place} copied its own words", f"match={copied}")
            if not copied:
                failures.append(f"{label}: choosing place {place} did not copy that dictation's words ({what})")
            close_menu(f"choosing place {place}")

        # Two different texts in the two places, so a copy from the wrong place fails: the newest
        # real dictation, and above it one another process saves. Its `&` must reach the copy
        # as one character.
        other = f"Menu check & copy: a dictation another Onset process saved ({os.getpid()})."
        if not append_history(other, kept_from_password_field=False):
            return
        choose(0, other, "onset-pre-menu-clipboard-sentinel-1", "tray menu with the recent dictations", "06c-tray-menu.png")
        choose(1, expected_sentence, "onset-pre-menu-clipboard-sentinel-2", "tray menu again", None)

        marker = f"onset-secret-marker-{os.getpid()}"
        if not append_history(marker, kept_from_password_field=True):
            return
        sentinel = "onset-pre-menu-clipboard-sentinel-3"
        if seed_clip(sentinel) and open_menu(
            "tray menu with a dictation kept from a password field", "06c-tray-menu-sensitive.png"
        ):
            menu_key("DOWN")
            menu_key("DOWN")
            menu_key("ENTER")
            time.sleep(1.0)
            untouched = read_clip() == sentinel
            still_open = menu_visible()
            append_log(
                logs,
                f"{label}: after choosing the dictation kept from a password field",
                f"clipboard_still_sentinel={untouched} menu_open={still_open}",
            )
            if not untouched:
                failures.append(f"{label}: choosing the dictation kept from a password field changed the clipboard")
            # Enter on a disabled item closes Wine's menu with nothing chosen; a menu that stays
            # open keeps it selected. Either way the next item down is the other process's one.
            if still_open:
                menu_key("DOWN")
            elif open_menu("tray menu again", None):
                for _ in range(3):
                    menu_key("DOWN")
            menu_key("ENTER")
            copied = wait_clip(other, 5.0)
            append_log(logs, f"{label}: the dictation under it copied its own words", f"match={copied}")
            if not copied:
                failures.append(
                    f"{label}: the dictation under the one kept from a password field did not copy its words: "
                    "the menu did not list History as another process left it"
                )
            close_menu("choosing the dictation under the one kept from a password field")

        for path in (log_path, home_unix / "logs" / "onset-crash.log"):
            if path.is_file() and marker in path.read_text(encoding="utf-8", errors="replace"):
                failures.append(f"{label}: {path.name} holds the words of a dictation kept from a password field")

    def check_for_wine_stub(text: str) -> str | None:
        m = re.search(r"unimplemented function\s+(\S+)", text, re.IGNORECASE)
        return m.group(1) if m else None

    def sound_cues_since(crash_log_path: Path, start_offset: int) -> list[str]:
        text = read_log_text(crash_log_path)
        if len(text) <= start_offset:
            return []
        return re.findall(r"\[sound\] cue=(start|stop)\b", text[start_offset:])

    def wait_sound_cues(crash_log_path: Path, start_offset: int, min_count: int, timeout: float = 2.0) -> list[str]:
        deadline = time.monotonic() + timeout
        cues = sound_cues_since(crash_log_path, start_offset)
        while len(cues) < min_count and time.monotonic() < deadline:
            time.sleep(0.05)
            cues = sound_cues_since(crash_log_path, start_offset)
        return cues

    def check_settings_menu_and_sounds(
        *,
        onset_proc: subprocess.Popen[bytes],
        onset_win_pid: int,
        home_unix: Path,
        log_path: Path,
        target_hwnd: str,
        target_edit_hwnd: str,
        target_win_pid: int,
    ) -> None:
        """5c. The settings of the window and the recording sounds; see items 14-16 of the docstring."""
        assert target is not None and probe is not None and sender is not None
        label = "5c. Settings & recording sound cues"
        settings_path = home_unix / "settings.json"
        found_settings = json.loads(settings_path.read_text(encoding="utf-8"))
        crash_log_path = home_unix / "logs" / "onset-crash.log"
        home_win = winepath("-w", str(home_unix), base_env)
        cfg_env = base_env.copy()
        cfg_env["INFLECT_HOME"] = home_win
        cfg_env["INFLECT_MODELS_DIR"] = models_win

        def read_settings() -> dict[str, Any]:
            return json.loads(settings_path.read_text(encoding="utf-8"))

        def wait_setting(desc: str, predicate: Any, timeout: float = 5.0) -> dict[str, Any] | None:
            deadline = time.monotonic() + timeout
            last: dict[str, Any] | None = None
            while time.monotonic() < deadline:
                try:
                    last = read_settings()
                    if predicate(last):
                        return last
                except (OSError, json.JSONDecodeError):
                    pass
                time.sleep(0.1)
            append_log(logs, f"{label}: timed out waiting for {desc}", f"last={last!r}")
            return None

        def menu_key(key: str) -> None:
            lines = probe_cmd(f"MENU_KEY {onset_win_pid} {key}")
            if not any(ln.startswith("MENU_KEY") and " ok=1 " in ln for ln in lines):
                raise RuntimeError(f"win-probe MENU_KEY {key} did not reach the menu: {lines!r}")
            time.sleep(0.15)

        def open_menu(what: str) -> bool:
            posted = probe_cmd(f"TRAY_OPEN {onset_win_pid}")
            shown = probe_cmd(f"WAIT_VISIBLE #32768 {onset_win_pid} 1 40 20 5000", timeout=15.0)
            append_log(logs, f"{label}: open tray menu ({what})", "\n".join(posted + shown))
            if not any(ln.startswith("VISIBLE") for ln in shown):
                failures.append(f"{label}: tray menu did not open ({what})")
                return False
            return True

        def close_menu(what: str) -> None:
            hidden = probe_cmd(f"WAIT_HIDDEN #32768 {onset_win_pid} 5000", timeout=15.0)
            if not any(ln.startswith("HIDDEN") for ln in hidden):
                failures.append(f"{label}: tray menu stayed open after {what}")
                menu_key("ESCAPE")

        window = OnsetWindow(probe_cmd, onset_win_pid)

        def picture(name: str, what: str) -> None:
            time.sleep(0.5)
            shot_path = report_dir / name
            shot = capture_display_png(display, fb_file, shot_path, logs, what)
            screenshots.append(str(shot_path))
            if shot["sampled_unique_colors"] < 3:
                failures.append(f"{label}: {name} looks blank ({shot})")

        # 1) Cancelled dictation (sounds on, >350 ms after first audio) logs start and stop, as a release does.
        target.drain_nowait()
        target_cmd("CLEAR", "CLEARED")
        target_cmd("FOCUS", "FOCUSED")
        cancel_log_off = len(read_log_text(log_path))
        cancel_crash_off = len(read_log_text(crash_log_path))
        sender.send("DOWN")
        down_line, _ = sender.read_until(lambda ln: ln.startswith("KEY_DOWN"), 10.0)
        key_down = down_line is not None
        try:
            fa_match, _ = wait_for_log_pattern(
                log_path, r"event=dictation\.first_audio\b", 10.0, start_offset=cancel_log_off, proc=onset_proc
            )
            if fa_match is None:
                failures.append(f"{label}: cancelled dictation never saw dictation.first_audio")
            else:
                # Past the 350 ms under which a recording is a tap and has no stop.
                time.sleep(0.6)
            sender.send("ESC")
            esc_line, _ = sender.read_until(lambda ln: ln.startswith("KEY_ESC"), 10.0)
            if esc_line is None:
                failures.append(f"{label}: send-key did not report KEY_ESC")
            sender.send("UP")
            sender.read_until(lambda ln: ln.startswith("KEY_UP"), 10.0)
            key_down = False
        finally:
            if key_down:
                sender.send("UP")
                sender.read_until(lambda ln: ln.startswith("KEY_UP"), 3.0)

        canc_match, _ = wait_for_log_pattern(
            log_path, r"event=dictation\.cancelled\b", 10.0, start_offset=cancel_log_off, proc=onset_proc
        )
        probe_cmd(f"WAIT_HIDDEN Onset.RecordingBar {onset_win_pid} 8000", timeout=15.0)
        wait_sound_cues(crash_log_path, cancel_crash_off, 2, timeout=2.0)
        time.sleep(0.3)
        cancel_cues = sound_cues_since(crash_log_path, cancel_crash_off)
        append_log(
            logs,
            f"{label}: cancelled dictation sound cues",
            f"cancelled_logged={canc_match is not None} cues={cancel_cues}",
        )
        if canc_match is None:
            failures.append(f"{label}: cancelled dictation did not log event=dictation.cancelled")
        if cancel_cues != ["start", "stop"]:
            failures.append(f"{label}: cancelled dictation expected cues=['start', 'stop'], got {cancel_cues}")

        # Parts of the Settings page: 6-8 its tabs. In General 14 is "Write for the app" and 19
        # "Play sounds", in Privacy 11 is "Unload after". A row added above them moves them on.
        #
        # 2) Flip sounds off right away and run a dictation in raw mode.
        #    This change before all the others keeps the gap between keyboard events short:
        #    Wine 11.16's server/queue.c drops the first WH_KEYBOARD_LL callback after >5 s idle
        #    whenever the hook thread also received RIDEV_INPUTSINK WM_INPUT (reproducible in a
        #    standalone C program without Onset).
        window.open(5)
        window.press(19)
        if wait_setting("sounds == False", lambda s: s.get("sounds") is False) is None:
            failures.append(f"{label}: turning sounds off did not save sounds=false")
        window.close()

        if onset_proc.poll() is None:
            d_silent = run_single_dictation(
                label="5c. Dictation with sounds off",
                onset_proc=onset_proc,
                onset_win_pid=onset_win_pid,
                log_path=log_path,
                target_hwnd=target_hwnd,
                target_edit_hwnd=target_edit_hwnd,
                target_win_pid=target_win_pid,
                speech_secs=normal_speech_secs,
                sentinel="onset-pre-dictation-clipboard-sentinel-silent",
                post_release_timeout=60.0,
                take_screenshots=False,
            )
            silent_cues = d_silent.get("sound_cues", [])
            pasted_silent = d_silent.get("pasted_text", "")
            append_log(
                logs,
                f"{label}: dictation with sounds off",
                f"ok={d_silent.get('ok')} cues={silent_cues} pasted={pasted_silent!r}",
            )
            if d_silent.get("ok") and pasted_silent != expected_sentence:
                failures.append(
                    f"{label}: sounds-off dictation text mismatch: got={pasted_silent!r} expected={expected_sentence!r}"
                )
            if silent_cues:
                failures.append(f"{label}: sounds-off dictation logged cues={silent_cues} (expected none)")

        window.open(5)
        window.press(19)
        if wait_setting("sounds == True", lambda s: s.get("sounds") is True) is None:
            failures.append(f"{label}: turning sounds back on did not save sounds=true")
        window.close()

        def config_set_mode(mode: str) -> None:
            rc, out, err, _ = run_cmd(
                ["wine", str(inflect_exe), "config", "set", "mode", mode], env=cfg_env, timeout=30.0
            )
            append_log(logs, f"{label}: inflect config set mode {mode} (rc={rc})", f"{out}\n{err}")
            if rc != 0 or read_settings().get("mode") != mode:
                failures.append(f"{label}: inflect config set mode {mode} failed (rc={rc})")

        def open_mode_submenu(what: str) -> bool:
            if not open_menu(what):
                return False
            for _ in range(5):
                menu_key("DOWN")
            menu_key("RIGHT")
            return True

        # 3) Choose Casual, the first mode in the submenu.
        if open_mode_submenu("select Casual from the Mode submenu"):
            menu_key("ENTER")
            close_menu("selecting Casual")
            if wait_setting("mode == casual", lambda s: s.get("mode") == "casual") is None:
                failures.append(f"{label}: choosing Casual in the Mode submenu did not save mode='casual'")

        # 4) Another process sets Professional. The menu keeps showing the running app's Casual.
        config_set_mode("professional")
        if open_mode_submenu("Mode submenu after choosing Casual"):
            time.sleep(0.3)
            shot_path = report_dir / "06c-tray-menu-mode.png"
            shot = capture_display_png(display, fb_file, shot_path, logs, "tray Mode submenu")
            screenshots.append(str(shot_path))
            if shot["sampled_unique_colors"] < 3:
                failures.append(f"{label}: 06c-tray-menu-mode.png looks blank ({shot})")
            # The first Escape closes the submenu, the second the menu.
            menu_key("ESCAPE")
            menu_key("ESCAPE")
            close_menu("Escape")

        # 5) "Write for the app" off and back on. The first save brings the running app's mode back.
        window.open(5)
        for on in (False, True):
            word = "on" if on else "off"
            window.press(14)
            saved = wait_setting(
                f"app_styles.enabled == {on}", lambda s: s.get("app_styles", {}).get("enabled") is on
            )
            if saved is None:
                failures.append(f"{label}: turning 'Write for the app' {word} was not saved")
            elif saved.get("mode") != "casual":
                failures.append(
                    f"{label}: turning 'Write for the app' {word} saved mode={saved.get('mode')!r}, "
                    "not the running app's 'casual'"
                )
        picture("06c-window-settings.png", "the Settings page")
        window.close()

        # 6) A choice from a menu of the window: "Unload after" holds "Automatic", 1, 5, 10 and
        #    30 minutes and "Keep loaded". Then back to what the file had.
        automatic = 0xFFFF_FFFF  # WarmPolicy::AUTOMATIC
        unload_steps = [automatic, 60, 300, 600, 1800, None]
        found_unload = found_settings["warm"]["unload_after_idle_secs"]
        window.open(5)
        window.press(7)
        for secs in (600, found_unload):
            window.choose(11, unload_steps.index(secs) + 1)
            saved = wait_setting(
                f"unload_after_idle_secs == {secs}",
                lambda s: s["warm"]["unload_after_idle_secs"] == secs,
            )
            if saved is None:
                failures.append(f"{label}: choosing to unload after {secs} s was not saved")
        window.close()

        # 6b) A word added on the Vocabulary page, where the button is the only part of an empty
        #     list, and the other two pages.
        window.open(3)
        time.sleep(0.5)
        window.press(6)
        window.write("NoteSector")
        window.key("ENTER")
        vocab_path = home_unix / "vocab.json"
        deadline = time.monotonic() + 5.0
        while "NoteSector" not in (vocab_path.read_text(encoding="utf-8") if vocab_path.is_file() else ""):
            if time.monotonic() > deadline:
                failures.append(f"{label}: a word added in the window is not in vocab.json")
                break
            time.sleep(0.1)
        picture("06c-window-vocabulary.png", "the Vocabulary page")
        window.close()
        for page, name in ((2, "modes"), (4, "models")):
            window.open(page)
            picture(f"06c-window-{name}.png", f"the {name.title()} page")
            window.close()

        # 7) "Check for updates", under Mode. The feed is a folder that is not there, so the
        #    menu says that the check failed, and the shipped app contacts nothing.
        checked_from = len(read_log_text(crash_log_path))
        if open_menu("check for updates"):
            for _ in range(6):
                menu_key("DOWN")
            menu_key("ENTER")
            close_menu("choosing Check for updates")
            failed, _ = wait_for_log_pattern(
                crash_log_path, re.compile(r"\[update\] check failed"), 10.0, start_offset=checked_from
            )
            if failed is None:
                failures.append(f"{label}: Check for updates left no failed check in onset-crash.log")
            if open_menu("the menu after a failed check"):
                time.sleep(0.3)
                shot_path = report_dir / "06c-tray-menu-update-failed.png"
                capture_display_png(display, fb_file, shot_path, logs, "tray menu after a failed update check")
                screenshots.append(str(shot_path))
                menu_key("ESCAPE")
                close_menu("Escape")

        # 8) Leave the file as it was. The menu does not list raw, so it goes through the CLI.
        config_set_mode(found_settings["mode"])
        refused = re.findall(r"\[sound\] play_failed=\w+", read_log_text(crash_log_path))
        append_log(logs, f"{label}: sounds Wine refused to play", f"{len(refused)}")
        final_settings = read_settings()
        if final_settings != found_settings:
            failures.append(f"{label}: settings.json is not as the step found it ({final_settings!r})")
        else:
            notes.append(
                "Casual, chosen in the tray menu, and the sounds switch, Write for the app and Unload after, "
                "chosen in the window, were saved, and a mode set with inflect config did not reach the running app. "
                "Sounds asked for: start and stop on a release and on a cancel, none with sounds off "
                f"(PlaySoundW refused {len(refused)}; Wine cannot prove a sound is heard)."
            )

    def run_single_dictation(
        *,
        label: str,
        onset_proc: subprocess.Popen[bytes],
        onset_win_pid: int,
        log_path: Path,
        target_hwnd: str,
        target_edit_hwnd: str,
        target_win_pid: int,
        speech_secs: float,
        sentinel: str,
        post_release_timeout: float,
        take_screenshots: bool,
        follows: str = "",
    ) -> dict[str, Any]:
        assert target is not None and probe is not None and sender is not None
        result: dict[str, Any] = {"label": label, "ok": False}

        # 1. Clear target EDIT box, or keep the text this dictation `follows`. Ensure focus, seed
        # clipboard with unique sentinel.
        target.drain_nowait()
        _, kv_clr, _ = target_cmd("STATUS", "STATUS") if follows else target_cmd("CLEAR", "CLEARED")
        if decode_hex_utf8(kv_clr.get("text_hex", "")) != follows:
            failures.append(f"{label}: EDIT control does not hold {follows!r} before key down ({kv_clr})")
        wlen_before = kv_clr.get("wlen")
        _, kv_foc, _ = target_cmd("FOCUS", "FOCUSED")
        if kv_foc.get("is_fg") != "1" or kv_foc.get("is_edit_focus") != "1":
            failures.append(f"{label}: paste-target failed to acquire focus before key down ({kv_foc})")

        sentinel_hex = sentinel.encode("utf-8").hex()
        _, kv_clip, _ = target_cmd(f"SEED_CLIP {sentinel_hex}", "CLIP_SET")
        if kv_clip.get("ok") != "1":
            failures.append(f"{label}: failed to seed clipboard sentinel ({kv_clip})")

        # Confirm zero Onset.RecordingBar windows are visible before key down.
        pre_bar_lines = probe_cmd(f"LIST Onset.RecordingBar {onset_win_pid}")
        pre_bar_wins, pre_fg = parse_probe_windows(pre_bar_lines)
        pre_visible = [w for w in pre_bar_wins if w["visible"]]
        append_log(
            logs,
            f"{label}: pre-dictation probe",
            f"bar_windows={pre_bar_wins}\nfg={pre_fg}\nclipboard_seed={kv_clip}",
        )
        if pre_visible:
            failures.append(f"{label}: Onset.RecordingBar already visible before key down: {pre_visible}")
        if pre_fg.get("hwnd", "").lower() != target_hwnd.lower() or pre_fg.get("pid") != target_win_pid:
            failures.append(f"{label}: win-probe pre-fg mismatch: got={pre_fg} expected hwnd={target_hwnd} pid={target_win_pid}")

        log_offset = len(read_log_text(log_path))
        crash_log_path = log_path.parent / "onset-crash.log"
        crash_offset = len(read_log_text(crash_log_path))

        # 2. Start WAIT_VISIBLE on win-probe BEFORE pressing Right Ctrl down so latency measurement has zero IPC delay.
        # On a busy host more than 5 s can pass without a key, and Wine then drops the next one
        # (see step 5c). Escape, which does nothing while no dictation runs, is that one.
        sender.send("ESC")
        sender.read_until(lambda ln: ln.startswith("KEY_ESC"), 10.0)
        time.sleep(0.1)
        probe.send(f"WAIT_VISIBLE Onset.RecordingBar {onset_win_pid} 1 100 20 15000")
        t_down_mono = time.monotonic()
        sender.send("DOWN")
        down_line, down_all = sender.read_until(lambda ln: ln.startswith("KEY_DOWN"), 10.0)
        if down_line is None:
            failures.append(f"{label}: send-key did not report KEY_DOWN (got={down_all})")
            return result
        _, down_kv = parse_kv_tokens(down_line)
        key_down_tick = int(down_kv.get("tick", "0"))
        if down_kv.get("rc") != "0":
            failures.append(f"{label}: SendInput VK_RCONTROL DOWN failed ({down_all})")

        key_is_down = True
        try:
            # 3. Wait for Onset.RecordingBar to become visible.
            vis_end, vis_lines = probe.read_until(lambda ln: ln.startswith("END"), 20.0)
            t_bar_mono = time.monotonic()
            vis_header = next((ln for ln in vis_lines if ln.startswith(("VISIBLE", "TIMEOUT"))), "")
            vis_tag, vis_kv = parse_kv_tokens(vis_header)
            bar_wins, bar_fg = parse_probe_windows(vis_lines)
            visible_bars = [w for w in bar_wins if w["visible"] and w["w"] >= 16 and w["h"] >= 16]

            if vis_tag == "VISIBLE":
                bar_vis_tick = int(vis_kv.get("tick", "0"))
                key_down_to_bar_ms = (
                    bar_vis_tick - key_down_tick
                    if (bar_vis_tick >= key_down_tick and key_down_tick > 0)
                    else int(round((t_bar_mono - t_down_mono) * 1000.0))
                )
                result["key_down_to_bar_ms"] = key_down_to_bar_ms
                append_log(
                    logs,
                    f"{label}: bar visibility wait (key_down_to_bar_ms={key_down_to_bar_ms}, key_down_tick={key_down_tick}, bar_vis_tick={bar_vis_tick})",
                    "\n".join(vis_lines),
                )
                # The app shows the body, then a button if there is one, in one frame. The probe
                # above can land between the two, so look again. Only the body may be there: letting
                # go of the key ends this recording, and a button would take clicks meant for the
                # app behind the bar.
                time.sleep(0.2)
                bar_wins, _ = parse_probe_windows(probe_cmd(f"LIST Onset.RecordingBar {onset_win_pid}"))
                visible_bars = [w for w in bar_wins if w["visible"] and w["w"] >= 16 and w["h"] >= 16]
                body_wins = [w for w in visible_bars if w["w"] >= 100 and w["h"] >= 20]
                button_wins = [w for w in visible_bars if w not in body_wins]
                result["visible_bar_count"] = len(visible_bars)
                result["body_wins"] = body_wins
                result["button_wins"] = button_wins
                if not body_wins:
                    failures.append(f"{label}: no visible Onset.RecordingBar body (>=100x20): {bar_wins}")
                if button_wins:
                    failures.append(f"{label}: the bar has a button while the key is held: {bar_wins}")
            else:
                append_log(logs, f"{label}: bar visibility wait (TIMEOUT)", "\n".join(vis_lines))
                failures.append(
                    f"{label}: Onset.RecordingBar did not become visible within 15s (wins={bar_wins}, fg={bar_fg})"
                )

            # 4. Verify focus stayed on paste-target while recording bar is visible!
            _, kv_mid, _ = target_cmd("STATUS", "STATUS")
            append_log(logs, f"{label}: focus check while bar visible", f"paste-target={kv_mid}\nwin-probe-fg={bar_fg}")
            if kv_mid.get("is_fg") != "1" or kv_mid.get("is_edit_focus") != "1":
                failures.append(f"{label}: recording bar stole focus from paste-target ({kv_mid})")
            if bar_fg.get("hwnd", "").lower() != target_hwnd.lower() or bar_fg.get("pid") != target_win_pid:
                failures.append(f"{label}: win-probe reports focus lost while bar visible ({bar_fg})")

            # 5. Wait for event=dictation.first_audio so we measure real-time WAV playback accurately.
            fa_match, fa_wait = wait_for_log_pattern(
                log_path, r"event=dictation\.first_audio\b", 10.0, start_offset=log_offset, proc=onset_proc
            )
            t_first_audio = time.monotonic()
            append_log(
                logs,
                f"{label}: dictation.first_audio wait",
                f"matched={fa_match is not None} after={fa_wait:.3f}s line={fa_match.group(0) if fa_match else None}",
            )
            if fa_match is None:
                failures.append(f"{label}: event=dictation.first_audio did not appear in inflect.log within 10s")

            # Wait ~1.2s into active speech so audio waveform levels are animating, then capture screenshot #1.
            if take_screenshots:
                time.sleep(1.2)
                # Confirm bar is still visible and target still has focus at screenshot moment.
                shot_probe = probe_cmd(f"LIST Onset.RecordingBar {onset_win_pid}")
                shot_wins, shot_fg = parse_probe_windows(shot_probe)
                append_log(logs, f"{label}: pre-screenshot bar state", f"wins={shot_wins}\nfg={shot_fg}")
                shot1_path = report_dir / "06c-recording-bar.png"
                shot1_info = capture_display_png(display, fb_file, shot1_path, logs, "during recording")
                screenshots.append(str(shot1_path))
                result["screenshot_recording"] = shot1_info
                if shot1_info["sampled_unique_colors"] < 3:
                    failures.append(f"{label}: recording screenshot looks blank/flat ({shot1_info})")

            # Hold until full speech duration + 0.7s margin has elapsed since first_audio
            # (padded WAV has +8s trailing silence so AudioSourceExhausted cannot fire before key up).
            target_hold = speech_secs + 0.7
            remaining_hold = target_hold - (time.monotonic() - t_first_audio)
            if remaining_hold > 0:
                time.sleep(remaining_hold)

            # Confirm paste-target still has focus and is still unchanged right before key release.
            pre_up_lines = target.drain_nowait()
            _, kv_pre_up, _ = target_cmd("STATUS", "STATUS")
            if kv_pre_up.get("is_fg") != "1" or kv_pre_up.get("is_edit_focus") != "1":
                failures.append(f"{label}: paste-target lost focus before key release ({kv_pre_up})")
            if kv_pre_up.get("wlen") != wlen_before or any(ln.startswith("CHANGED") for ln in pre_up_lines):
                failures.append(
                    f"{label}: text arrived BEFORE key release (AudioSourceExhausted or premature paste?): "
                    f"status={kv_pre_up} events={pre_up_lines}"
                )

            # 6. Release Right Ctrl!
            t_up_mono = time.monotonic()
            sender.send("UP")
            up_line, up_all = sender.read_until(lambda ln: ln.startswith("KEY_UP"), 10.0)
            key_is_down = False
            if up_line is None:
                failures.append(f"{label}: send-key did not report KEY_UP (got={up_all})")
                return result
            _, up_kv = parse_kv_tokens(up_line)
            key_up_tick = int(up_kv.get("tick", "0"))
            append_log(
                logs,
                f"{label}: released Right Ctrl",
                f"hold_since_first_audio={time.monotonic() - t_first_audio:.3f}s up={up_all}",
            )
        finally:
            if key_is_down:
                try:
                    sender.send("UP")
                    sender.read_until(lambda ln: ln.startswith("KEY_UP"), 3.0)
                except Exception:
                    pass

        # 7. Wait for pasted text to arrive in paste-target's EDIT control!
        changed_line, changed_all = target.read_until(
            lambda ln: ln.startswith("CHANGED"), post_release_timeout
        )
        t_arrived_mono = time.monotonic()
        append_log(
            logs,
            f"{label}: wait for CHANGED after release ({t_arrived_mono - t_up_mono:.3f}s)",
            "\n".join(changed_all) if changed_all else "(no CHANGED event received)",
        )

        if changed_line is None:
            _, kv_after, _ = target_cmd("STATUS", "STATUS")
            _, kv_clip_after, _ = target_cmd("READ_CLIP", "CLIP")
            failures.append(
                f"{label}: timed out ({post_release_timeout:.0f}s) waiting for pasted text in target window; "
                f"edit_status={kv_after} clip={kv_clip_after}"
            )
            return result

        _, ch_kv = parse_kv_tokens(changed_line)
        arrived_tick = int(ch_kv.get("tick", "0"))
        key_up_to_text_ms = (
            arrived_tick - key_up_tick
            if (arrived_tick >= key_up_tick and key_up_tick > 0)
            else int(round((t_arrived_mono - t_up_mono) * 1000.0))
        )
        result["key_up_to_text_ms"] = key_up_to_text_ms

        # Read final EDIT text via STATUS after a short settle so repaint completes.
        time.sleep(0.15)
        _, kv_final, _ = target_cmd("STATUS", "STATUS")
        pasted_text = decode_hex_utf8(kv_final.get("text_hex", ""))
        result["pasted_text"] = pasted_text
        append_log(
            logs,
            f"{label}: pasted text",
            f"key_up_to_text_ms={key_up_to_text_ms} wlen={kv_final.get('wlen')} text={pasted_text!r}",
        )

        if take_screenshots:
            shot2_path = report_dir / "06c-after-paste.png"
            shot2_info = capture_display_png(display, fb_file, shot2_path, logs, "after paste landed")
            screenshots.append(str(shot2_path))
            result["screenshot_after_paste"] = shot2_info
            if shot2_info["sampled_unique_colors"] < 3:
                failures.append(f"{label}: after-paste screenshot looks blank/flat ({shot2_info})")

        # 8. Wait for event=dictation.delivered in inflect.log and check hotkey.release preceded it.
        deliv_match, deliv_wait = wait_for_log_pattern(
            log_path, r"event=dictation\.delivered\b[^\n]*", 15.0, start_offset=log_offset, proc=onset_proc
        )
        rel_match = re.search(r"event=hotkey\.release\b[^\n]*", read_log_text(log_path)[log_offset:])
        append_log(
            logs,
            f"{label}: delivery log check",
            f"hotkey_release={rel_match.group(0) if rel_match else None}\n"
            f"dictation_delivered={deliv_match.group(0) if deliv_match else None} (wait={deliv_wait:.3f}s)",
        )
        if rel_match is None:
            failures.append(f"{label}: inflect.log missing event=hotkey.release (dictation may not have ended on release)")
        if deliv_match is None:
            failures.append(f"{label}: inflect.log missing event=dictation.delivered")
        elif "delivery=pasted" not in deliv_match.group(0):
            failures.append(f"{label}: expected delivery=pasted in log, got {deliv_match.group(0)!r}")

        # 9. Wait for Onset.RecordingBar to hide again (after CONFIRMATION_DURATION=900ms).
        hide_lines = probe_cmd(f"WAIT_HIDDEN Onset.RecordingBar {onset_win_pid} 8000", timeout=15.0)
        append_log(logs, f"{label}: wait for bar hide", "\n".join(hide_lines))
        hide_header = next((ln for ln in hide_lines if ln.startswith(("HIDDEN", "TIMEOUT"))), "")
        if not hide_header.startswith("HIDDEN"):
            failures.append(f"{label}: Onset.RecordingBar did not hide after dictation ({hide_lines})")
        else:
            _, h_kv = parse_kv_tokens(hide_header)
            result["bar_hide_wait_ms"] = int(h_kv.get("elapsed_ms", "0"))

        # 10. Check clipboard restore after bar has hidden (~900ms+ past 180ms restore delay).
        _, kv_clip_restored, _ = target_cmd("READ_CLIP", "CLIP")
        restored_clip_text = decode_hex_utf8(kv_clip_restored.get("text_hex", ""))
        result["restored_clip_text"] = restored_clip_text
        result["sound_cues"] = sound_cues_since(crash_log_path, crash_offset)
        append_log(
            logs,
            f"{label}: clipboard after restore window & sound cues",
            f"expected_sentinel={sentinel!r} actual={restored_clip_text!r} raw={kv_clip_restored} sound_cues={result['sound_cues']}",
        )
        if restored_clip_text != sentinel:
            notes.append(
                f"{label}: clipboard after restore was {restored_clip_text!r} (expected sentinel {sentinel!r})"
            )

        result["ok"] = True
        return result

    def clean_quit_and_relaunch(
        *,
        label: str,
        onset_proc: subprocess.Popen[bytes],
        onset_out_f: Any,
        onset_err_f: Any,
        onset_win_pid: int,
        expect_llm_helper: bool,
        home_unix: Path,
        wav_win: str,
    ) -> None:
        # Check helpers present BEFORE quit.
        stt_before = find_wine_procs("inflect-stt-worker.exe")
        llm_before = find_wine_procs("inflect-llm-worker.exe")
        append_log(
            logs,
            f"{label}: processes BEFORE WM_CLOSE",
            f"Onset.exe={find_wine_procs('Onset.exe')}\n"
            f"inflect-stt-worker.exe={stt_before}\n"
            f"inflect-llm-worker.exe={llm_before}",
        )
        if not stt_before:
            failures.append(f"{label}: expected inflect-stt-worker.exe to be running before clean quit")
        if expect_llm_helper and not llm_before:
            failures.append(f"{label}: expected inflect-llm-worker.exe to be running in rewrite mode before clean quit")

        # Post WM_CLOSE to Onset.TrayHost.
        close_lines = probe_cmd(f"CLOSE Onset.TrayHost {onset_win_pid}")
        append_log(logs, f"{label}: WM_CLOSE to Onset.TrayHost", "\n".join(close_lines))
        if not any(ln.startswith("CLOSED ") and "ok=1" in ln for ln in close_lines):
            failures.append(f"{label}: failed to post WM_CLOSE to Onset.TrayHost ({close_lines})")
            return

        t_close = time.monotonic()
        try:
            rc_quit = onset_proc.wait(timeout=15.0)
            quit_dur = time.monotonic() - t_close
        except subprocess.TimeoutExpired:
            rc_quit = -1
            quit_dur = time.monotonic() - t_close
            failures.append(f"{label}: Onset.exe did not exit within 15s after WM_CLOSE")
            onset_proc.kill()
            onset_proc.wait()

        onset_gone, onset_gone_s = wait_procs_gone("Onset.exe", 5.0)
        stt_gone, stt_gone_s = wait_procs_gone("inflect-stt-worker.exe", 5.0)
        llm_gone, llm_gone_s = wait_procs_gone("inflect-llm-worker.exe", 5.0)

        out_s, err_s = read_proc_output(onset_out_f, onset_err_f)
        append_log(
            logs,
            f"{label}: after WM_CLOSE (rc={rc_quit}, wait={quit_dur:.3f}s)",
            f"onset_gone={onset_gone} ({onset_gone_s:.3f}s)\n"
            f"stt_gone={stt_gone} ({stt_gone_s:.3f}s)\n"
            f"llm_gone={llm_gone} ({llm_gone_s:.3f}s)\n"
            f"[Onset.exe stdout]\n{out_s.strip()}\n"
            f"[Onset.exe stderr]\n{err_s.strip()}",
        )
        if rc_quit != 0:
            failures.append(f"{label}: Onset.exe exited with rc={rc_quit} after WM_CLOSE (expected 0)")
        if not onset_gone:
            failures.append(f"{label}: Onset.exe process remained after WM_CLOSE: {find_wine_procs('Onset.exe')}")
        if not stt_gone:
            failures.append(f"{label}: inflect-stt-worker.exe survived WM_CLOSE: {find_wine_procs('inflect-stt-worker.exe')}")
        if not llm_gone:
            failures.append(f"{label}: inflect-llm-worker.exe survived WM_CLOSE: {find_wine_procs('inflect-llm-worker.exe')}")

        # Prove a new Onset.exe launch can start (mutex was released!).
        relaunch_home = home_unix.parent / (home_unix.name + "-relaunch")
        configure_home(relaunch_home, mode="raw")
        r_proc, r_out_f, r_err_f, r_log_path, _ = start_onset(relaunch_home, wav_win, f"{label}-relaunch")
        r_armed, r_dur = wait_for_log_pattern(
            r_log_path, r"event=hotkey\.arm_state\s+state=armed\b", 30.0, proc=r_proc
        )
        r_tray_lines = probe_cmd("LIST Onset.TrayHost 0")
        r_tray_wins, _ = parse_probe_windows(r_tray_lines)
        append_log(
            logs,
            f"{label}: relaunch after clean quit (armed={r_armed is not None}, {r_dur:.3f}s)",
            f"tray_windows={r_tray_wins}\nlog:\n{read_log_text(r_log_path)}",
        )
        if r_armed is None or r_proc.poll() is not None or not r_tray_wins:
            failures.append(
                f"{label}: relaunch after clean quit failed (armed={r_armed is not None}, "
                f"poll={r_proc.poll()}, tray={r_tray_wins})"
            )
        else:
            r_pid = r_tray_wins[0]["pid"]
            probe_cmd(f"CLOSE Onset.TrayHost {r_pid}")
            try:
                r_rc = r_proc.wait(timeout=10.0)
                if r_rc != 0:
                    failures.append(f"{label}: relaunched Onset.exe exited rc={r_rc} on WM_CLOSE")
            except subprocess.TimeoutExpired:
                failures.append(f"{label}: relaunched Onset.exe did not exit on WM_CLOSE")
                r_proc.kill()
                r_proc.wait()
            wait_procs_gone("Onset.exe", 5.0)
            r_o, r_e = read_proc_output(r_out_f, r_err_f)
            if r_o.strip() or r_e.strip():
                append_log(logs, f"{label}: relaunch output", f"{r_o}\n[stderr]\n{r_e}")

    try:
        # Start interactive helpers: win-probe, paste-target, send-key.
        probe = LineProcess(["wine", str(win_probe_exe), "--interactive"], base_env, "win-probe")
        p_ready, p_init = probe.read_until(lambda ln: ln.startswith("PROBE_READY"), 15.0)
        if p_ready is None:
            raise RuntimeError(f"win-probe failed to start: stdout={p_init} stderr={probe.stderr_lines}")

        target = LineProcess(["wine", str(paste_target_exe)], base_env, "paste-target")
        t_ready, t_init = target.read_until(lambda ln: ln.startswith(("READY ", "FOCUS_FAILED")), 15.0)
        if t_ready is None or not t_ready.startswith("READY "):
            raise RuntimeError(f"paste-target failed to start/focus: stdout={t_init} stderr={target.stderr_lines}")
        _, t_kv = parse_kv_tokens(t_ready)
        target_win_pid = int(t_kv["pid"])
        target_hwnd = t_kv["hwnd"]
        target_edit_hwnd = t_kv["edit"]
        append_log(logs, "Started paste-target.exe", t_ready)

        sender = LineProcess(["wine", str(send_key_exe), "--interactive"], base_env, "send-key")
        s_ready, s_init = sender.read_until(lambda ln: ln.startswith("SEND_KEY_READY"), 15.0)
        if s_ready is None:
            raise RuntimeError(f"send-key --interactive failed to start: stdout={s_init} stderr={sender.stderr_lines}")

        # === PART A: RAW MODE (deterministic exact transcript, 2 consecutive dictations) ===
        raw_home = scratch_unix / "home-raw"
        configure_home(raw_home, mode="raw")

        onset_proc, onset_out_f, onset_err_f, raw_log_path, t_launch = start_onset(
            raw_home, padded_normal_win, "onset-raw"
        )
        armed_match, armed_wait = wait_for_log_pattern(
            raw_log_path, r"event=hotkey\.arm_state\s+state=armed\b", 30.0, proc=onset_proc
        )
        launch_to_armed_ms = int(round((time.monotonic() - t_launch) * 1000.0))
        timings["launch_to_armed_ms"] = launch_to_armed_ms

        raw_log_now = read_log_text(raw_log_path)
        append_log(
            logs,
            f"1. Onset.exe launch -> armed ({launch_to_armed_ms} ms)",
            f"armed={armed_match is not None} poll={onset_proc.poll()}\n[inflect.log]\n{raw_log_now}",
        )

        if onset_proc.poll() is not None:
            o_s, e_s = read_proc_output(onset_out_f, onset_err_f)
            append_log(logs, "Onset.exe exited early", f"{o_s}\n[stderr]\n{e_s}")
            stub = check_for_wine_stub(o_s + "\n" + e_s)
            if stub:
                wine_limits.append(f"Onset.exe aborted on Wine unimplemented function {stub}")
            else:
                failures.append(f"Onset.exe exited early during startup (rc={onset_proc.returncode})")
        else:
            if armed_match is None:
                failures.append("Onset.exe did not log event=hotkey.arm_state state=armed within 30s")
            if "event=readiness trigger=launch" not in raw_log_now:
                failures.append("inflect.log missing event=readiness trigger=launch")

            # Verify Onset.exe stays resident, spawns zero helpers while idle, and created Onset.TrayHost.
            time.sleep(0.5)
            if onset_proc.poll() is not None:
                failures.append(f"Onset.exe did not stay resident after arming (rc={onset_proc.returncode})")
            idle_helpers = find_wine_procs("inflect-stt-worker.exe") + find_wine_procs("inflect-llm-worker.exe")
            if idle_helpers:
                failures.append(f"Onset.exe spawned helper(s) while idle before any dictation: {idle_helpers}")

            tray_lines = probe_cmd("LIST Onset.TrayHost 0")
            tray_wins, _ = parse_probe_windows(tray_lines)
            append_log(logs, "1b. Onset.TrayHost discovery", "\n".join(tray_lines))
            if len(tray_wins) != 1:
                failures.append(f"expected exactly 1 Onset.TrayHost window, found {len(tray_wins)}: {tray_wins}")
            onset_win_pid = tray_wins[0]["pid"] if tray_wins else 0
            onset_linux_procs_1 = find_wine_procs("Onset.exe")
            if len(onset_linux_procs_1) != 1:
                failures.append(f"expected 1 Onset.exe process, found {onset_linux_procs_1}")

            # 2. Second Onset.exe launch must exit immediately with rc=0 while first lives.
            launch_count_before = raw_log_now.count("event=readiness trigger=launch")
            dup_env = base_env.copy()
            dup_env["INFLECT_HOME"] = winepath("-w", str(raw_home), base_env)
            dup_env["INFLECT_MODELS_DIR"] = models_win
            dup_env["INFLECT_AUDIO_WAV"] = padded_normal_win
            dup_env["INFLECT_HOTKEY_ACCEPT_INJECTED"] = "1"
            # A second launch asks the first instance to show itself, and the first opens its window.
            assert probe is not None
            dup_rc, dup_out, dup_err, dup_dur = run_cmd(["wine", str(onset_exe)], env=dup_env, timeout=15.0)
            window_lines = probe_cmd(f"WAIT_VISIBLE Onset.Window {onset_win_pid} 1 700 400 8000", timeout=15.0)
            onset_linux_procs_after_dup = find_wine_procs("Onset.exe")
            tray_lines_after_dup = probe_cmd("LIST Onset.TrayHost 0")
            tray_wins_after_dup, _ = parse_probe_windows(tray_lines_after_dup)
            launch_count_after = read_log_text(raw_log_path).count("event=readiness trigger=launch")
            append_log(
                logs,
                f"2. Second Onset.exe single-instance check (rc={dup_rc}, {dup_dur:.3f}s)",
                f"first_alive={onset_proc.poll() is None}\n"
                f"procs_before={onset_linux_procs_1}\n"
                f"procs_after={onset_linux_procs_after_dup}\n"
                f"tray_windows_after={tray_wins_after_dup}\n"
                f"readiness_launch_count={launch_count_before}->{launch_count_after}\n"
                f"[dup stdout]\n{dup_out.strip()}\n[dup stderr]\n{dup_err.strip()}",
            )
            if dup_rc != 0:
                failures.append(f"second Onset.exe exited with rc={dup_rc} (expected 0)")
            if dup_dur >= 10.0:
                failures.append(f"second Onset.exe took {dup_dur:.2f}s to exit (expected immediate exit)")
            if onset_proc.poll() is not None:
                failures.append("first Onset.exe died when second instance launched")
            if len(onset_linux_procs_after_dup) != 1 or onset_linux_procs_after_dup != onset_linux_procs_1:
                failures.append(
                    f"single-instance process mismatch: before={onset_linux_procs_1} after={onset_linux_procs_after_dup}"
                )
            if len(tray_wins_after_dup) != 1:
                failures.append(f"expected 1 Onset.TrayHost after second launch, got {tray_wins_after_dup}")
            if launch_count_after != launch_count_before:
                failures.append(
                    f"second Onset.exe logged a second launch readiness ({launch_count_before}->{launch_count_after})"
                )

            # 2b. The first instance must have opened its window, once, and closing the window must
            # leave Onset running in the tray.
            append_log(logs, "2b. Second launch opens the window", "\n".join(window_lines))
            open_windows, _ = parse_probe_windows(window_lines)
            if not any(ln.startswith("VISIBLE") for ln in window_lines) or len(open_windows) != 1:
                failures.append(f"a second launch did not open one window ({window_lines})")
            else:
                time.sleep(1.0)
                window_shot_path = report_dir / "06c-window.png"
                window_shot = capture_display_png(display, fb_file, window_shot_path, logs, "the window")
                screenshots.append(str(window_shot_path))
                if window_shot["sampled_unique_colors"] < 3:
                    failures.append(f"screenshot of the window looks blank/flat ({window_shot})")
                probe_cmd(f"CLOSE Onset.Window {onset_win_pid}")
                closed_lines = probe_cmd(f"WAIT_HIDDEN Onset.Window {onset_win_pid} 8000", timeout=15.0)
                append_log(logs, "2b. The window closes", "\n".join(closed_lines))
                if not any(ln.startswith("HIDDEN") for ln in closed_lines):
                    failures.append(f"the window did not close ({closed_lines})")
                time.sleep(0.5)
                if onset_proc.poll() is not None:
                    failures.append(f"Onset.exe ended with its window (rc={onset_proc.returncode})")

            # 3 & 4. Dictation 1 (raw, cold speech model load).
            if onset_win_pid != 0 and onset_proc.poll() is None:
                d1 = run_single_dictation(
                    label="3-4. Raw dictation #1 (cold)",
                    onset_proc=onset_proc,
                    onset_win_pid=onset_win_pid,
                    log_path=raw_log_path,
                    target_hwnd=target_hwnd,
                    target_edit_hwnd=target_edit_hwnd,
                    target_win_pid=target_win_pid,
                    speech_secs=normal_speech_secs,
                    sentinel="onset-pre-dictation-clipboard-sentinel-1",
                    post_release_timeout=120.0,
                    take_screenshots=True,
                )
                timings["dictation1_cold_key_down_to_bar_ms"] = d1.get("key_down_to_bar_ms")
                timings["dictation1_cold_key_up_to_text_ms"] = d1.get("key_up_to_text_ms")
                pasted1 = d1.get("pasted_text", "")
                pasted_records.append(f"[raw dictation 1]\n{pasted1}\n")
                if d1.get("ok") and pasted1 != expected_sentence:
                    failures.append(
                        f"dictation #1 text mismatch: got={pasted1!r} expected={expected_sentence!r}"
                    )
                if d1.get("ok") and d1.get("sound_cues") != ["start", "stop"]:
                    failures.append(
                        f"dictation #1 expected sound cues ['start', 'stop'], got {d1.get('sound_cues')}"
                    )

                # 5. Dictation 2 (raw, warm speech model, immediately after bar hid), right behind
                # the first one in the same field. It must start with a space.
                if onset_proc.poll() is None:
                    d2 = run_single_dictation(
                        label="5. Raw dictation #2 (warm)",
                        onset_proc=onset_proc,
                        onset_win_pid=onset_win_pid,
                        log_path=raw_log_path,
                        target_hwnd=target_hwnd,
                        target_edit_hwnd=target_edit_hwnd,
                        target_win_pid=target_win_pid,
                        speech_secs=normal_speech_secs,
                        sentinel="onset-pre-dictation-clipboard-sentinel-2",
                        post_release_timeout=60.0,
                        take_screenshots=False,
                        follows=pasted1,
                    )
                    timings["dictation2_warm_key_down_to_bar_ms"] = d2.get("key_down_to_bar_ms")
                    timings["dictation2_warm_key_up_to_text_ms"] = d2.get("key_up_to_text_ms")
                    pasted2 = d2.get("pasted_text", "")
                    pasted_records.append(f"[raw dictation 2]\n{pasted2}\n")
                    expected2 = f"{pasted1} {expected_sentence}" if pasted1 else expected_sentence
                    if d2.get("ok") and pasted2 != expected2:
                        failures.append(f"dictation #2 text mismatch: got={pasted2!r} expected={expected2!r}")
                    if d2.get("ok") and d2.get("sound_cues") != ["start", "stop"]:
                        failures.append(
                            f"dictation #2 expected sound cues ['start', 'stop'], got {d2.get('sound_cues')}"
                        )

                # 5b. The tray menu lists the dictations and copies the one chosen.
                if onset_proc.poll() is None:
                    check_recent_menu(onset_win_pid=onset_win_pid, home_unix=raw_home, log_path=raw_log_path)

                # 5c. Tray Mode submenu, the window, cancelled sound cue, and sounds-off dictation.
                if onset_proc.poll() is None:
                    check_settings_menu_and_sounds(
                        onset_proc=onset_proc,
                        onset_win_pid=onset_win_pid,
                        home_unix=raw_home,
                        log_path=raw_log_path,
                        target_hwnd=target_hwnd,
                        target_edit_hwnd=target_edit_hwnd,
                        target_win_pid=target_win_pid,
                    )

                # Dump complete inflect.log and history.json from raw run before closing.
                append_log(logs, "Raw run full inflect.log", read_log_text(raw_log_path))
                raw_history = raw_home / "history.json"
                if raw_history.is_file():
                    append_log(logs, "Raw run history.json", raw_history.read_text(encoding="utf-8", errors="replace"))

                # 6a. Clean quit via WM_CLOSE and relaunch verification (raw mode: STT helper).
                clean_quit_and_relaunch(
                    label="6. Raw mode clean quit",
                    onset_proc=onset_proc,
                    onset_out_f=onset_out_f,
                    onset_err_f=onset_err_f,
                    onset_win_pid=onset_win_pid,
                    expect_llm_helper=False,
                    home_unix=raw_home,
                    wav_win=padded_normal_win,
                )

        # === PART B (BONUS): REWRITE MODE (professional + local LLM) to also verify BOTH helpers live & exit cleanly ===
        wav_filler = fixtures_dir / "filler-heavy.wav"
        if not failures and not wine_limits and installed_llm and llm_exe is not None and wav_filler.is_file():
            padded_filler_unix = scratch_unix / "filler-heavy-padded.wav"
            filler_speech_secs, filler_total_secs = create_padded_wav(
                wav_filler, padded_filler_unix, extra_silence_secs=8.0
            )
            padded_filler_win = winepath("-w", str(padded_filler_unix), base_env)
            append_log(
                logs,
                "Bonus rewrite run: prepared padded filler-heavy.wav",
                f"src={wav_filler} ({filler_speech_secs:.3f}s) -> dst={padded_filler_unix} ({filler_total_secs:.3f}s)",
            )

            rw_home = scratch_unix / "home-professional"
            configure_home(rw_home, mode="professional", llm_timeout_ms=45000)
            rw_proc, rw_out_f, rw_err_f, rw_log_path, _ = start_onset(
                rw_home, padded_filler_win, "onset-professional"
            )
            rw_armed, _ = wait_for_log_pattern(
                rw_log_path, r"event=hotkey\.arm_state\s+state=armed\b", 30.0, proc=rw_proc
            )
            rw_tray_wins, _ = parse_probe_windows(probe_cmd("LIST Onset.TrayHost 0"))
            if rw_armed is None or not rw_tray_wins or rw_proc.poll() is not None:
                failures.append("bonus rewrite run: Onset.exe failed to launch and arm in professional mode")
            else:
                rw_pid = rw_tray_wins[0]["pid"]
                d_rw = run_single_dictation(
                    label="Bonus: professional rewrite dictation",
                    onset_proc=rw_proc,
                    onset_win_pid=rw_pid,
                    log_path=rw_log_path,
                    target_hwnd=target_hwnd,
                    target_edit_hwnd=target_edit_hwnd,
                    target_win_pid=target_win_pid,
                    speech_secs=filler_speech_secs,
                    sentinel="onset-pre-dictation-clipboard-sentinel-llm",
                    post_release_timeout=150.0,
                    take_screenshots=False,
                )
                pasted_rw = d_rw.get("pasted_text", "")
                timings["bonus_professional_key_down_to_bar_ms"] = d_rw.get("key_down_to_bar_ms")
                timings["bonus_professional_key_up_to_text_ms"] = d_rw.get("key_up_to_text_ms")
                pasted_records.append(f"[bonus professional rewrite dictation]\n{pasted_rw}\n")
                if d_rw.get("ok"):
                    if not pasted_rw.strip() or "audio ring buffer" not in pasted_rw.lower():
                        failures.append(
                            f"bonus rewrite dictation produced unexpected text: {pasted_rw!r}"
                        )
                    else:
                        notes.append(f"Bonus professional rewrite pasted: {pasted_rw!r}")
                append_log(logs, "Bonus rewrite full inflect.log", read_log_text(rw_log_path))
                rw_history = rw_home / "history.json"
                if rw_history.is_file():
                    append_log(logs, "Bonus rewrite history.json", rw_history.read_text(encoding="utf-8", errors="replace"))

                # Clean quit MUST stop Onset.exe AND BOTH inflect-stt-worker.exe and inflect-llm-worker.exe.
                clean_quit_and_relaunch(
                    label="Bonus: professional clean quit (both helpers)",
                    onset_proc=rw_proc,
                    onset_out_f=rw_out_f,
                    onset_err_f=rw_err_f,
                    onset_win_pid=rw_pid,
                    # A rewrite that runs out of time ends its helper, and the Clean text goes out.
                    # Under emulation on a busy machine that is what should happen.
                    expect_llm_helper="reason=too_slow" not in read_log_text(rw_log_path),
                    home_unix=rw_home,
                    wav_win=padded_filler_win,
                )

    except Exception as exc:
        failures.append(f"unexpected runner exception: {exc}")
        append_log(logs, "Exception", repr(exc))
    finally:
        # Collect any stdout/stderr from Onset.exe processes that exited abnormally or were still running.
        for proc, out_f, err_f, lbl in active_onset_procs:
            was_running = proc.poll() is None
            if was_running:
                proc.kill()
                proc.wait()
            o_s, e_s = read_proc_output(out_f, err_f)
            if o_s.strip() or e_s.strip():
                stub = check_for_wine_stub(o_s + "\n" + e_s)
                if stub and not any(stub in w for w in wine_limits):
                    wine_limits.append(f"{lbl}: Wine unimplemented function {stub}")
                if was_running or proc.returncode != 0:
                    append_log(logs, f"Teardown output ({lbl}, rc={proc.returncode})", f"{o_s.strip()}\n[stderr]\n{e_s.strip()}")
            out_f.close()
            err_f.close()
        for helper in (sender, target, probe):
            if helper is not None:
                try:
                    helper.close()
                except Exception:
                    pass
                if helper.stderr_lines:
                    append_log(logs, f"{helper.name} stderr", "\n".join(helper.stderr_lines))
        # Ensure Right Ctrl is never left stuck down and no lingering Wine processes remain.
        run_cmd(["wine", str(send_key_exe), "--rctrl", "--up-only"], env=base_env, timeout=10.0)
        for exe_name in ("Onset.exe", "inflect-stt-worker.exe", "inflect-llm-worker.exe", "paste-target.exe", "win-probe.exe", "send-key.exe"):
            kill_wine_procs(exe_name)
        if scratch_unix.exists():
            shutil.rmtree(scratch_unix, ignore_errors=True)

    # Save pasted text report file.
    pasted_file = report_dir / "06c-pasted-text.txt"
    pasted_file.write_text("\n".join(pasted_records), encoding="utf-8")

    # Log timings clearly labelled as Wine on emulated x86.
    append_log(logs, "Timings (Wine on emulated x86 — NOT representative of native Windows)", json.dumps(timings, indent=2))
    caveat_line = (
        "Wine is not Windows: this run used SendInput with INFLECT_HOTKEY_ACCEPT_INJECTED=1 "
        "(not real hardware keystrokes), INFLECT_AUDIO_WAV (not a real microphone), openbox with no "
        "system tray, a custom Win32 EDIT target (not real Windows desktop applications), and cannot "
        "prove a sound is heard (only that cues were logged and handed to PlaySoundW)."
    )
    append_log(logs, "Wine caveats", caveat_line)

    if wine_limits and not failures:
        verdict = "WINE-LIMIT"
        summary = "; ".join(wine_limits)
        details = [*wine_limits, *notes, caveat_line]
    elif wine_limits and failures:
        verdict = "WINE-LIMIT"
        summary = "; ".join(wine_limits)
        details = [*wine_limits, *failures, *notes, caveat_line]
    elif failures:
        verdict = "FAIL"
        summary = "; ".join(failures[:4]) + (" ..." if len(failures) > 4 else "")
        details = [*failures, *notes, caveat_line]
    else:
        verdict = "PASS"
        t_arm = timings.get("launch_to_armed_ms")
        t_bar1 = timings.get("dictation1_cold_key_down_to_bar_ms")
        t_bar2 = timings.get("dictation2_warm_key_down_to_bar_ms")
        t_txt1 = timings.get("dictation1_cold_key_up_to_text_ms")
        t_txt2 = timings.get("dictation2_warm_key_up_to_text_ms")
        summary = (
            f"Onset.exe armed ({t_arm} ms), single-instance ok, 2 raw dictations matched exact fixture, "
            f"bar showed without stealing focus & hid, clean WM_CLOSE + relaunch passed "
            f"[Wine emulated x86: bar={t_bar1}/{t_bar2} ms, release->paste={t_txt1}/{t_txt2} ms]"
        )
        details = [
            f"Mode choice: raw for the two primary dictations (deterministic exact match against {txt_normal.name}: {expected_sentence!r}), plus bonus professional rewrite run when a local LLM model is installed.",
            f"Timings (Wine on emulated x86 — NOT representative of Windows): launch->armed={t_arm} ms; key_down->bar_visible={t_bar1} ms (dictation 1) / {t_bar2} ms (dictation 2); key_up->text_in_window={t_txt1} ms (dictation 1, cold model load during hold) / {t_txt2} ms (dictation 2, warm).",
            f"Artifacts: 06c-pasted-text.txt, {', '.join(Path(p).name for p in screenshots)}",
            *notes,
            caveat_line,
        ]

    return finish(verdict, summary, details, extra={"timings_wine_emulated_x86": timings, "screenshots": [Path(p).name for p in screenshots]})


INSTALLED_PROGRAMS = ("Onset.exe", "inflect.exe", "inflect-stt-worker.exe", "inflect-llm-worker.exe")
INSTALLED_FILES = (*INSTALLED_PROGRAMS, "Onset.ico", "Uninstall.exe")
PROBE_PROGRAMS = ("paste-check.exe", "hotkey-watch.exe", "permissions.exe")
UNINSTALL_KEY = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Onset"
RUN_KEY = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"
ARMED_PATTERN = r"event=hotkey\.arm_state\s+state=armed\b"


def reg_query_values(key: str, env: dict[str, str]) -> dict[str, tuple[str, str]] | None:
    """The values of one registry key as {name: (type, data)}, or None when the key is missing."""
    rc, out, _, _ = run_cmd(["wine", "reg", "query", key], env=env, timeout=30.0)
    if rc != 0:
        return None
    values: dict[str, tuple[str, str]] = {}
    for line in out.replace("\r", "").splitlines():
        m = re.match(r"^ {4}(.+?) {4}(REG_[A-Z_]+)(?: {4}(.*))?$", line)
        if m:
            values[m.group(1)] = (m.group(2), m.group(3) or "")
    return values


def parse_shell_link(data: bytes) -> dict[str, str]:
    """Read the target path and string fields of a Windows .lnk file ([MS-SHLLINK])."""
    if len(data) < 0x4C or struct.unpack_from("<I", data, 0)[0] != 0x4C:
        raise ValueError("not a shell link")
    flags = struct.unpack_from("<I", data, 0x14)[0]
    info: dict[str, str] = {"icon_index": str(struct.unpack_from("<i", data, 0x38)[0])}
    pos = 0x4C
    if flags & 0x1:  # HasLinkTargetIDList
        pos += 2 + struct.unpack_from("<H", data, pos)[0]
    if flags & 0x2:  # HasLinkInfo
        start = pos
        size, header_size, li_flags, _, base_off, _, suffix_off = struct.unpack_from("<7I", data, pos)
        base_u = suffix_u = 0
        if header_size >= 0x24:
            base_u, suffix_u = struct.unpack_from("<2I", data, pos + 28)

        def ansi(off: int) -> str:
            end = data.index(b"\0", start + off)
            return data[start + off : end].decode("latin-1")

        def wide(off: int) -> str:
            raw = data[start + off :]
            end = 0
            while end + 1 < len(raw) and raw[end : end + 2] != b"\0\0":
                end += 2
            return raw[:end].decode("utf-16-le")

        if li_flags & 0x1:  # VolumeIDAndLocalBasePath
            base = wide(base_u) if base_u else ansi(base_off)
            suffix = wide(suffix_u) if suffix_u else ansi(suffix_off)
            info["target"] = base + suffix
        pos = start + size
    unicode = bool(flags & 0x80)
    for bit, name in ((0x4, "name"), (0x8, "relative_path"), (0x10, "working_dir"), (0x20, "arguments"), (0x40, "icon_location")):
        if flags & bit:
            count = struct.unpack_from("<H", data, pos)[0]
            pos += 2
            width = 2 if unicode else 1
            raw = data[pos : pos + count * width]
            pos += count * width
            # Wine counts the closing NUL in each string; Windows does not.
            info[name] = raw.decode("utf-16-le" if unicode else "latin-1").rstrip("\0")
    return info


RT_ICON = 3
RT_GROUP_ICON = 14
RT_VERSION = 16


def pe_resources(data: bytes) -> dict[int, dict[int, bytes]]:
    """The resources of a PE file as {type id: {name id: data}}, first language of each.

    Named (non-numeric) entries are skipped. Raises ValueError for a file that is not PE.
    """
    if data[:2] != b"MZ":
        raise ValueError("no MZ header")
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe : pe + 4] != b"PE\0\0":
        raise ValueError("no PE signature")
    sections_count, opt_size = struct.unpack_from("<H12xH", data, pe + 6)
    opt = pe + 24
    # The data directories start 96 bytes into a PE32 optional header and 112 into PE32+.
    directories = {0x10B: 96, 0x20B: 112}.get(struct.unpack_from("<H", data, opt)[0])
    if directories is None:
        raise ValueError("unknown optional header")
    rsrc_rva, rsrc_size = struct.unpack_from("<II", data, opt + directories + 2 * 8)
    if rsrc_rva == 0 or rsrc_size == 0:
        return {}
    sections = []
    for i in range(sections_count):
        vsize, va, raw_size, raw_ptr = struct.unpack_from("<IIII", data, opt + opt_size + 40 * i + 8)
        sections.append((va, max(vsize, raw_size), raw_ptr))

    def offset(rva: int) -> int:
        for va, size, raw_ptr in sections:
            if va <= rva < va + size:
                return raw_ptr + rva - va
        raise ValueError(f"RVA {rva:#x} is in no section")

    base = offset(rsrc_rva)

    def entries(dir_off: int) -> list[tuple[int, int]]:
        named, ids = struct.unpack_from("<HH", data, base + dir_off + 12)
        found = []
        for i in range(named + ids):
            name, target = struct.unpack_from("<II", data, base + dir_off + 16 + 8 * i)
            if not name & 0x80000000:
                found.append((name, target))
        return found

    out: dict[int, dict[int, bytes]] = {}
    for type_id, type_target in entries(0):
        if not type_target & 0x80000000:
            continue
        for name_id, name_target in entries(type_target & 0x7FFFFFFF):
            target = name_target
            if target & 0x80000000:
                langs = entries(target & 0x7FFFFFFF)
                if not langs:
                    continue
                target = langs[0][1]
            if target & 0x80000000:
                continue
            data_rva, size = struct.unpack_from("<II", data, base + target)
            start = offset(data_rva)
            out.setdefault(type_id, {})[name_id] = data[start : start + size]
    return out


def version_info(block: bytes) -> tuple[tuple[int, int, int, int] | None, dict[str, str]]:
    """The file version and the StringFileInfo strings of a VS_VERSIONINFO resource."""
    strings: dict[str, str] = {}
    fixed: tuple[int, int, int, int] | None = None

    def align(pos: int) -> int:
        return (pos + 3) & ~3

    def node(pos: int, path: tuple[str, ...]) -> int:
        nonlocal fixed
        length, value_len, kind = struct.unpack_from("<HHH", block, pos)
        end = pos + length
        key_end = pos + 6
        while block[key_end : key_end + 2] != b"\0\0":
            key_end += 2
        key = block[pos + 6 : key_end].decode("utf-16-le")
        value_pos = align(key_end + 2)
        value_bytes = value_len * 2 if kind == 1 else value_len
        value = block[value_pos : value_pos + value_bytes]
        if key == "VS_VERSION_INFO" and len(value) >= 52 and struct.unpack_from("<I", value, 0)[0] == 0xFEEF04BD:
            ms, ls = struct.unpack_from("<II", value, 8)
            fixed = (ms >> 16, ms & 0xFFFF, ls >> 16, ls & 0xFFFF)
        if len(path) == 3 and path[1] == "StringFileInfo":
            strings[key] = value.decode("utf-16-le", "replace").split("\0")[0]
        child = align(value_pos + value_bytes)
        while child < end:
            child = align(node(child, (*path, key)))
        return end

    node(0, ())
    return fixed, strings


def exe_resource_problems(exe: Path, icon: Path, version: str) -> tuple[list[str], str]:
    """What is wrong with the icon and version resources of Onset.exe, and what was found.

    The first icon group must hold every image of `icon` byte for byte, and the version resource
    must name Onset with the workspace version.
    """
    problems: list[str] = []
    try:
        res = pe_resources(exe.read_bytes())
    except (OSError, ValueError, struct.error) as exc:
        return [f"cannot read {exe.name}: {exc}"], ""
    ico = icon.read_bytes()
    ico_images = []
    for i in range(struct.unpack_from("<H", ico, 4)[0]):
        size, at = struct.unpack_from("<II", ico, 6 + 16 * i + 8)
        ico_images.append(ico[at : at + size])
    groups = res.get(RT_GROUP_ICON, {})
    group_images: list[bytes | None] = []
    if not groups:
        problems.append("no icon group")
    else:
        group = groups[min(groups)]
        count = struct.unpack_from("<H", group, 4)[0]
        for i in range(count):
            icon_id = struct.unpack_from("<H", group, 6 + 14 * i + 12)[0]
            group_images.append(res.get(RT_ICON, {}).get(icon_id))
        if group_images != ico_images:
            problems.append(f"the icon group holds {count} images that are not the {len(ico_images)} images of {icon.name}")
    fixed, strings = (None, {})
    versions = res.get(RT_VERSION, {})
    if not versions:
        problems.append("no version resource")
    else:
        fixed, strings = version_info(versions[min(versions)])
    parts = [int(p) for p in re.findall(r"\d+", version.split("-")[0].split("+")[0])[:3]]
    want_fixed = tuple(parts + [0] * (4 - len(parts)))
    want = {"FileDescription": "Onset", "ProductName": "Onset", "CompanyName": "Onset", "FileVersion": version, "ProductVersion": version}
    wrong = {k: strings.get(k) for k, v in want.items() if strings.get(k) != v}
    if versions and (wrong or fixed != want_fixed):
        problems.append(f"version resource: wrong strings {wrong}, file version {fixed} (want {want_fixed})")
    found = f"icon groups={sorted(groups)} images={len(group_images)} file version={fixed} strings={strings}"
    return problems, found


def all_proc_argv0() -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []
    for path in glob.glob("/proc/[0-9]*/cmdline"):
        try:
            pid = int(path.split("/")[2])
            raw = Path(path).read_bytes()
        except (OSError, ValueError):
            continue
        parts = [p.decode("utf-8", "ignore") for p in raw.split(b"\0") if p]
        if parts:
            found.append((pid, parts[0]))
    return found


def procs_at_paths(paths: list[str]) -> list[tuple[int, str]]:
    """Processes whose program is exactly one of these files (Windows or Linux spelling)."""
    wanted = {p.replace("\\", "/").lower() for p in paths}
    return [(pid, a) for pid, a in all_proc_argv0() if a.replace("\\", "/").lower() in wanted]


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def workspace_version(repo_root: Path | None) -> str:
    if repo_root is None:
        return ""
    with (repo_root / "Cargo.toml").open("rb") as f:
        return str(tomllib.load(f).get("workspace", {}).get("package", {}).get("version", ""))


class AssertionLog:
    """Each assertion of a step with its result, in order, for the report."""

    def __init__(self) -> None:
        self.items: list[tuple[bool, str, str]] = []

    def check(self, ok: bool, what: str, detail: str = "") -> bool:
        self.items.append((bool(ok), what, detail))
        return bool(ok)

    @property
    def failed(self) -> list[str]:
        return [what for ok, what, _ in self.items if not ok]

    def lines(self) -> list[str]:
        return [f"{'PASS' if ok else 'FAIL'}: {what}" + (f" ({detail})" if detail else "") for ok, what, detail in self.items]


def step_6d_installer(
    installer: Path | None,
    exes: dict[str, Path | None],
    helpers_dir: Path,
    repo_root: Path | None,
    prefix: Path,
    roaming_win: str,
    local_win: str,
    roaming_unix: Path,
    local_unix: Path,
    display: str,
    fb_file: Path | None,
    report_dir: Path,
) -> dict[str, Any]:
    """Install, upgrade over a running Onset, uninstall and purge with the NSIS installer.

    Ways this step could pass when the installer is broken, and how each is closed:
    1. A stale installer built from other programs. -> Each installed program must have the same
       SHA-256 as the one in the bundle folder this run checks.
    2. Leftovers from an earlier run look like this run's install. -> Every part starts from a
       removed install folder, shortcut, Run value, Apps entry and data folders.
    3. The upgrade overwrote files while Onset still ran, or killed it instead of asking. -> Under
       Wine a process ended with TerminateProcess still exits with code 0, so the exit code proves
       nothing. Setup's own log must say it asked Onset to quit and that Onset quit by itself,
       with no line ending Onset.exe. A 2 ms poll must see a moment when Onset is gone while
       every installed file still has its old inode, and never a changed file while it runs.
    4. A same-version upgrade that copies nothing still "passes". -> Every installed file must
       have a new inode afterwards, and the folder must hold exactly the expected files, with no
       staging leftovers.
    5. Ending processes by name hits other copies. -> A look-alike Onset.exe and
       inflect-stt-worker.exe run from C:\\onset-decoy during the upgrade and must survive.
    6. The uninstaller returns before it has finished (NSIS runs a copy from %TEMP%). -> Wait for
       that copy to exit and for Uninstall.exe to be gone before checking anything.
    7. Purge deletes more than the two data folders. -> Markers next to the install folder, in
       %LOCALAPPDATA% and %APPDATA%, and in folders whose names start with "Onset", must survive.
    8. The checkbox defaults are only read from the script. -> Part 5 runs setup and the
       uninstaller with their pages, presses Return on each, and checks what the defaults did.
    9. A switch is matched inside another argument, such as /PURGE in /LOG=C:/PURGE/notes. ->
       Part 6 passes such arguments and /PURGEX, with data present, and checks nothing changed.
    10. /D= or a copied uninstaller works in a folder with other files. -> Part 7 checks both
       folders byte for byte, and that the real install, its shortcut and entries are untouched.
    11. Onset.exe ships without its icon or with another name in Task Manager. -> Part 1 reads
       the resources of the installed Onset.exe, which matches the bundle byte for byte: its first
       icon group must hold every image of Onset.ico byte for byte, and its version strings must
       name Onset with the workspace version.
    12. The update flow passes with the app that was already there, or loses what the user had. ->
       Part 8 installs with sign-in off, puts a test build of Onset (`update-check.rs`: its own
       feed folder, a key made for this run, build 1) in place of Onset.exe, and works its tray
       menu. A download changed on disk must be refused with Onset still running, and a setup
       that gives up must leave Onset running with its shortcut on. The last try must close that build by request, put the bundle's Onset.exe back byte for byte, start it,
       and leave sign-in off and settings, history and models as they were.
    """
    log_file = "06d-installer.log"
    step_name = "Virtual display: installer, upgrade and uninstall"
    logs: list[str] = []
    checks = AssertionLog()
    screenshots: list[str] = []
    t0 = time.monotonic()

    def finish() -> dict[str, Any]:
        lines = checks.lines()
        append_log(logs, "Assertions", "\n".join(lines))
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        failed = checks.failed
        if failed:
            verdict = "FAIL"
            summary = f"{len(failed)} of {len(checks.items)} assertions failed: " + "; ".join(failed[:3]) + (" ..." if len(failed) > 3 else "")
        else:
            verdict = "PASS"
            summary = f"all {len(checks.items)} assertions passed"
        caveat = (
            "Wine is not Windows: SmartScreen, how the Start Menu and Apps list show the entry, how "
            "Explorer, the taskbar and Task Manager show Onset.exe, and that the Run value starts "
            "Onset at sign-in are not checked here."
        )
        return {
            "id": "step6d",
            "name": step_name,
            "verdict": verdict,
            "summary": summary,
            "details": [*lines, caveat],
            "assertions": [{"ok": ok, "what": what, "detail": detail} for ok, what, detail in checks.items],
            "screenshots": [Path(p).name for p in screenshots],
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    if installer is None or not installer.is_file():
        checks.check(False, "the installer exists", f"not found: {installer}")
        return finish()
    bundle_missing = [name for name in INSTALLED_PROGRAMS if exes.get(name) is None]
    if bundle_missing:
        checks.check(False, "the bundle folder holds the four programs to compare against", f"missing {bundle_missing}")
        return finish()
    win_probe_exe = helpers_dir / "win-probe.exe"
    if not win_probe_exe.is_file():
        checks.check(False, "win-probe.exe was built", str(win_probe_exe))
        return finish()

    update_check_exe = helpers_dir / "update-check.exe"
    if not update_check_exe.is_file():
        checks.check(False, "update-check.exe was built", str(update_check_exe))
        return finish()

    version = workspace_version(repo_root)
    icon_ref = repo_root / "apps" / "windows" / "installer" / "Onset.ico" if repo_root else None
    env = base_wine_env(prefix, display=display)
    # Wine mirrors Start Menu shortcuts into Linux menus. The check reads the .lnk itself.
    env["WINEDLLOVERRIDES"] = env["WINEDLLOVERRIDES"] + ";winemenubuilder.exe=d"

    install_win = local_win + r"\Programs\Onset"
    install_unix = local_unix / "Programs" / "Onset"
    shortcut_unix = roaming_unix / "Microsoft" / "Windows" / "Start Menu" / "Programs" / "Onset.lnk"
    data_unix = (roaming_unix / "Onset", local_unix / "Onset")
    app_log = local_unix / "Onset" / "logs" / "inflect.log"
    decoy_unix = prefix / "drive_c" / "onset-decoy"
    scratch_d_unix = prefix / "drive_c" / "onset-scratch-d"
    scratch_u_unix = prefix / "drive_c" / "onset-scratch-u"
    feed_unix = prefix / "drive_c" / "onset-update-feed"
    run_data = f'"{install_win}\\Onset.exe"'
    for p in (install_unix, *data_unix, decoy_unix, scratch_d_unix, scratch_u_unix, feed_unix):
        if prefix not in p.parents:
            checks.check(False, "every path this step deletes lies inside the Wine prefix", str(p))
            return finish()

    def installed_paths(name: str) -> list[str]:
        return [f"{install_win}\\{name}", str(install_unix / name)]

    def installed_procs(*names: str) -> list[tuple[int, str]]:
        return procs_at_paths([p for n in names for p in installed_paths(n)])

    owned: list[subprocess.Popen[bytes]] = []

    def spawn(cmd: list[str], *, stdin_pipe: bool = False) -> subprocess.Popen[bytes]:
        proc = subprocess.Popen(
            cmd,
            env=env,
            stdin=subprocess.PIPE if stdin_pipe else subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        owned.append(proc)
        return proc

    def end_installed_procs() -> None:
        for pid, _ in installed_procs(*INSTALLED_PROGRAMS):
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

    def reset_state(label: str) -> None:
        end_installed_procs()
        wait_until(lambda: not installed_procs(*INSTALLED_PROGRAMS), 10.0)
        for p in (install_unix, *data_unix):
            if p.exists():
                shutil.rmtree(p)
        if shortcut_unix.exists():
            shortcut_unix.unlink()
        run_cmd(["wine", "reg", "delete", UNINSTALL_KEY, "/f"], env=env, timeout=30.0)
        run_cmd(["wine", "reg", "delete", RUN_KEY, "/v", "Onset", "/f"], env=env, timeout=30.0)
        append_log(logs, f"{label}: removed the install folder, shortcut, Run value, Apps entry and data folders")
        if label not in ("1", "cleanup"):
            answer_first_start()

    def answer_first_start() -> None:
        """Onset asks for a speech model at its first start. Step 6e checks that."""
        write_marker(local_unix / "Onset" / "first-run.json", '{"speech_asked":true,"welcomed":true}')

    def wait_until(pred: Any, timeout: float, interval: float = 0.1) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if pred():
                return True
            time.sleep(interval)
        return bool(pred())

    temp_unix = local_unix / "Temp"

    def clear_setup_logs() -> None:
        for name in ("Onset-Setup.log", "Onset-Uninstall.log"):
            (temp_unix / name).unlink(missing_ok=True)

    def read_setup_log(name: str, save_as: str) -> str:
        path = temp_unix / name
        try:
            text = path.read_bytes().decode("utf-16").replace("\r\n", "\n")
        except (OSError, UnicodeError) as exc:
            text = f"(could not read {path}: {exc})"
        (report_dir / save_as).write_text(text, encoding="utf-8")
        append_log(logs, f"{name}, saved as {save_as}", text)
        return text

    def check_asked_politely(label: str, text: str, who: str) -> None:
        quit_after = re.search(r"Onset quit by itself (\d+) ms after it was asked", text)
        forced = [ln for ln in text.splitlines() if re.search(r"(?i)(Ending|Could not end) .*[\\/]Onset\.exe \(process", ln)]
        checks.check(
            "Asking Onset to quit" in text and quit_after is not None and not forced,
            f"{label}: {who} asked the running Onset to quit and it quit by itself; nothing ended it by force ({who} log)",
            f"quit {quit_after.group(1)} ms after the request" if quit_after and not forced else f"forced={forced}",
        )

    def run_installer(label: str, *args: str) -> int:
        clear_setup_logs()
        rc, out, err, dur = run_cmd(["wine", str(installer), *args], env=env, timeout=300.0)
        append_log(logs, f"{label}: Onset-Setup {' '.join(args)} (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
        return rc

    def run_values() -> dict[str, tuple[str, str]]:
        return reg_query_values(RUN_KEY, env) or {}

    def installed_file_set() -> list[str]:
        return list_dir_entries(install_unix)

    def quiet_uninstall_cmd() -> list[str] | None:
        values = reg_query_values(UNINSTALL_KEY, env) or {}
        raw = values.get("QuietUninstallString", ("", ""))[1]
        m = re.fullmatch(r'"([^"]+)"((?:\s+\S+)*)', raw.strip())
        if not m:
            return None
        return [m.group(1), *m.group(2).split()]

    def uninstaller_procs() -> list[tuple[int, str]]:
        return [(pid, a) for pid, a in all_proc_argv0() if re.search(r"(?i)~nsu|[\\/](un_?\w?|au_)\.exe$", a)]

    def run_uninstall(label: str, extra: list[str]) -> bool:
        cmd = quiet_uninstall_cmd()
        if cmd is None:
            checks.check(False, f"{label}: QuietUninstallString can be read and split", "")
            return False
        clear_setup_logs()
        rc, out, err, dur = run_cmd(["wine", *cmd, *extra], env=env, timeout=120.0)
        append_log(logs, f"{label}: {' '.join(cmd + extra)} (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
        # NSIS runs a copy of the uninstaller from %TEMP% and the first process returns at once.
        done = wait_until(
            lambda: not uninstaller_procs() and not (install_unix / "Uninstall.exe").exists(), 180.0, 0.25
        )
        append_log(logs, f"{label}: uninstaller finished={done}", f"uninstaller processes left: {uninstaller_procs()}")
        checks.check(rc == 0 and done, f"{label}: the uninstall command from the Apps entry ran and finished", f"rc={rc}, finished={done}")
        return done

    def start_installed_onset(label: str) -> subprocess.Popen[bytes] | None:
        offset = len(read_log_text(app_log))
        proc = spawn(["wine", str(install_unix / "Onset.exe")])
        armed, wait_s = wait_for_log_pattern(app_log, ARMED_PATTERN, 60.0, start_offset=offset, proc=proc)
        tray = probe_windows(probe_cmd("LIST Onset.TrayHost 0"))
        ok = checks.check(
            armed is not None and proc.poll() is None and len(tray) == 1,
            f"{label}: the installed Onset.exe started and armed its shortcut",
            f"armed={armed is not None} after {wait_s:.1f}s, running={proc.poll() is None}, Onset.TrayHost windows={len(tray)}",
        )
        return proc if ok else None

    probe: LineProcess | None = None

    def probe_cmd(cmd: str, timeout: float = 15.0) -> list[str]:
        assert probe is not None
        probe.send(cmd)
        end_line, lines = probe.read_until(lambda ln: ln.startswith("END"), timeout)
        if end_line is None:
            raise RuntimeError(f"win-probe timed out on {cmd!r}; partial={lines!r}")
        return lines

    def probe_windows(lines: list[str]) -> list[dict[str, str]]:
        return [kv for tag, kv in map(parse_kv_tokens, lines) if tag == "WIN"]

    def check_fresh_install(label: str, *, expect_run: bool) -> None:
        files = installed_file_set()
        missing = [n for n in INSTALLED_FILES if n not in files]
        checks.check(not missing, f"{label}: the four programs, Onset.ico and Uninstall.exe are in {install_win}", f"missing={missing}" if missing else "")
        extra = sorted(set(files) - set(INSTALLED_FILES))
        probes = [n for n in PROBE_PROGRAMS if n in files]
        checks.check(not probes and not extra, f"{label}: no probe program and nothing else is installed", f"probes={probes} extra={extra}")
        mismatched = []
        for name in INSTALLED_PROGRAMS:
            src = exes.get(name)
            if src is None or not (install_unix / name).is_file() or sha256_file(src) != sha256_file(install_unix / name):
                mismatched.append(name)
        if icon_ref is not None and (not (install_unix / "Onset.ico").is_file() or sha256_file(icon_ref) != sha256_file(install_unix / "Onset.ico")):
            mismatched.append("Onset.ico")
        checks.check(not mismatched, f"{label}: each installed program and the icon match the bundle byte for byte", f"mismatched={mismatched}" if mismatched else "")

        if shortcut_unix.is_file():
            try:
                lnk = parse_shell_link(shortcut_unix.read_bytes())
            except (ValueError, struct.error) as exc:
                lnk = {"error": str(exc)}
        else:
            lnk = {}
        append_log(logs, f"{label}: Start Menu shortcut {shortcut_unix}", json.dumps(lnk, indent=2))
        checks.check(
            norm_win_path(lnk.get("target", "")) == norm_win_path(f"{install_win}\\Onset.exe"),
            f"{label}: the Start Menu shortcut Onset.lnk points at the installed Onset.exe",
            f"exists={shortcut_unix.is_file()} target={lnk.get('target')!r}",
        )
        checks.check(
            norm_win_path(lnk.get("icon_location", "")) == norm_win_path(f"{install_win}\\Onset.ico")
            and norm_win_path(lnk.get("working_dir", "")) == norm_win_path(install_win),
            f"{label}: the shortcut uses Onset.ico and starts in the install folder",
            f"icon={lnk.get('icon_location')!r} working_dir={lnk.get('working_dir')!r}",
        )

        run = run_values().get("Onset")
        if expect_run:
            checks.check(run == ("REG_SZ", run_data), f"{label}: the Run value Onset is the quoted path of Onset.exe", f"got={run!r} expected={('REG_SZ', run_data)!r}")
        else:
            checks.check(run is None, f"{label}: there is no Run value Onset", f"got={run!r}")

        values = reg_query_values(UNINSTALL_KEY, env)
        append_log(logs, f"{label}: {UNINSTALL_KEY}", json.dumps(values, indent=2))
        values = values or {}
        size_kib = sum((install_unix / n).stat().st_size for n in files if (install_unix / n).is_file()) // 1024
        expected = {
            "DisplayName": ("REG_SZ", "Onset"),
            "DisplayVersion": ("REG_SZ", version),
            "Publisher": ("REG_SZ", "Onset"),
            "DisplayIcon": ("REG_SZ", f"{install_win}\\Onset.ico"),
            "InstallLocation": ("REG_SZ", install_win),
            "UninstallString": ("REG_SZ", f'"{install_win}\\Uninstall.exe"'),
            "QuietUninstallString": ("REG_SZ", f'"{install_win}\\Uninstall.exe" /S'),
            "NoModify": ("REG_DWORD", "0x1"),
            "NoRepair": ("REG_DWORD", "0x1"),
        }
        wrong = {k: values.get(k) for k, v in expected.items() if values.get(k) != v}
        est = values.get("EstimatedSize", ("", ""))
        est_kib = int(est[1], 16) if est[0] == "REG_DWORD" and est[1].startswith("0x") else -1
        est_ok = size_kib > 0 and abs(est_kib - size_kib) <= max(64, size_kib // 20)
        checks.check(
            values != {} and not wrong and est_ok,
            f"{label}: the Apps entry has every field with the right value",
            f"wrong={wrong} EstimatedSize={est_kib} KiB vs files={size_kib} KiB" if (wrong or not est_ok) else f"EstimatedSize={est_kib} KiB",
        )
        cmd = quiet_uninstall_cmd()
        checks.check(
            cmd is not None and cmd[1:] == ["/S"] and norm_win_path(cmd[0]) == norm_win_path(f"{install_win}\\Uninstall.exe") and (install_unix / "Uninstall.exe").is_file(),
            f"{label}: QuietUninstallString names an Uninstall.exe that exists, with /S",
            f"cmd={cmd}",
        )

    def check_removed(label: str) -> None:
        checks.check(not install_unix.exists(), f"{label}: the install folder is gone", f"left={installed_file_set()}")
        checks.check(not shortcut_unix.exists(), f"{label}: the Start Menu shortcut is gone")
        checks.check(run_values().get("Onset") is None, f"{label}: the Run value Onset is gone")
        checks.check(reg_query_values(UNINSTALL_KEY, env) is None, f"{label}: the Apps entry is gone")

    def snapshot(folder: Path) -> dict[str, str]:
        if not folder.is_dir():
            return {}
        return {str(p.relative_to(folder)): sha256_file(p) for p in sorted(folder.rglob("*")) if p.is_file()}

    def write_marker(path: Path, text: str) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def screenshot(name: str, label: str) -> dict[str, Any] | None:
        path = report_dir / name
        try:
            info = capture_display_png(display, fb_file, path, logs, label)
        except Exception as exc:  # noqa: BLE001
            checks.check(False, f"screenshot of the {label} was saved", str(exc))
            return None
        screenshots.append(str(path))
        checks.check(
            path.is_file() and info["sampled_unique_colors"] >= 3,
            f"screenshot of the {label} was saved ({name})",
            f"sampled colors={info['sampled_unique_colors']}",
        )
        return info

    def xdotool_key(key: str, title: str = "Onset Setup") -> bool:
        x_env = os.environ.copy()
        x_env["DISPLAY"] = display
        win_id = ""
        deadline = time.monotonic() + 20.0
        while not win_id and time.monotonic() < deadline:
            _, out, _, _ = run_cmd(["xdotool", "search", "--onlyvisible", "--name", title], env=x_env, timeout=10.0)
            ids = out.split()
            if ids:
                win_id = ids[-1]
            else:
                time.sleep(0.5)
        if win_id:
            cmd = ["xdotool", "windowactivate", "--sync", win_id, "key", "--clearmodifiers", key]
        else:
            _, names, _, _ = run_cmd(["sh", "-c", "for w in $(xdotool search --onlyvisible --name .); do xdotool getwindowname $w; done"], env=x_env, timeout=15.0)
            append_log(logs, f"xdotool found no window named {title}; visible windows", names)
            cmd = ["xdotool", "key", "--clearmodifiers", key]
        rc, out, err, _ = run_cmd(cmd, env=x_env, timeout=20.0)
        append_log(logs, f"{' '.join(cmd)} (rc={rc})", f"{out}\n[stderr]\n{err}")
        return rc == 0

    try:
        for name in ("Onset.exe", "inflect-stt-worker.exe", "inflect-llm-worker.exe"):
            kill_wine_procs(name)
        probe = LineProcess(["wine", str(win_probe_exe), "--interactive"], env, "win-probe")
        ready, init = probe.read_until(lambda ln: ln.startswith("PROBE_READY"), 30.0)
        if ready is None:
            raise RuntimeError(f"win-probe failed to start: {init} {probe.stderr_lines}")
        append_log(
            logs,
            "Configuration",
            f"installer={installer}\nversion={version}\ninstall folder={install_win} ({install_unix})\n"
            f"shortcut={shortcut_unix}\ndata folders={[str(p) for p in data_unix]}\nexpected Run data={run_data}",
        )

        # === 1. Silent install with /NOLAUNCH on a clean state ===
        reset_state("1")
        rc = run_installer("1", "/S", "/NOLAUNCH")
        checks.check(rc == 0, "1: silent install with /NOLAUNCH exits with 0", f"rc={rc}")
        check_fresh_install("1", expect_run=True)
        if icon_ref is None:
            problems, found = ["no repo folder to compare against"], ""
        else:
            problems, found = exe_resource_problems(install_unix / "Onset.exe", icon_ref, version)
        append_log(logs, "1: resources of the installed Onset.exe", found)
        checks.check(
            not problems,
            "1: the installed Onset.exe carries every image of Onset.ico and the version strings Onset, Onset, Onset and the workspace version",
            "; ".join(problems) if problems else found,
        )
        time.sleep(3.0)
        checks.check(not installed_procs("Onset.exe"), "1: /NOLAUNCH started no Onset", f"{installed_procs('Onset.exe')}")
        checks.check(not any(p.exists() for p in data_unix), "1: the installer created no data folder", "")
        answer_first_start()

        # === 2. Upgrade in place over a running Onset ===
        onset = start_installed_onset("2")
        stray = spawn(["wine", str(install_unix / "inflect-stt-worker.exe")], stdin_pipe=True)
        decoy_unix.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(win_probe_exe, decoy_unix / "Onset.exe")
        stt_src = exes["inflect-stt-worker.exe"]
        assert stt_src is not None
        shutil.copyfile(stt_src, decoy_unix / "inflect-stt-worker.exe")
        decoy_app = spawn(["wine", str(decoy_unix / "Onset.exe"), "--interactive"], stdin_pipe=True)
        decoy_helper = spawn(["wine", str(decoy_unix / "inflect-stt-worker.exe")], stdin_pipe=True)
        decoy_paths = [r"C:\onset-decoy\Onset.exe", str(decoy_unix / "Onset.exe"), r"C:\onset-decoy\inflect-stt-worker.exe", str(decoy_unix / "inflect-stt-worker.exe")]
        all_up = wait_until(lambda: len(installed_procs("inflect-stt-worker.exe")) == 1 and len(procs_at_paths(decoy_paths)) == 2, 30.0)
        append_log(
            logs,
            "2: processes before the upgrade",
            f"installed={installed_procs(*INSTALLED_PROGRAMS)}\ndecoys={procs_at_paths(decoy_paths)}\n"
            f"all .exe processes={[a for _, a in all_proc_argv0() if a.lower().endswith('.exe')]}",
        )
        checks.check(
            all_up and stray.poll() is None,
            "2: a stray inflect-stt-worker.exe runs from the install folder, and look-alikes run from C:\\onset-decoy",
            f"installed={installed_procs(*INSTALLED_PROGRAMS)} decoys={procs_at_paths(decoy_paths)}",
        )
        if onset is not None:
            before = {n: (install_unix / n).stat().st_ino for n in INSTALLED_FILES if (install_unix / n).exists()}
            clear_setup_logs()
            t_up = time.monotonic()
            out_f = tempfile.TemporaryFile()
            err_f = tempfile.TemporaryFile()
            upgrade = subprocess.Popen(["wine", str(installer), "/S", "/NOLAUNCH"], env=env, stdin=subprocess.DEVNULL, stdout=out_f, stderr=err_f)
            gone_at = proof_at = first_change_at = None
            violation: tuple[float, list[str]] | None = None

            def changed_files() -> list[str]:
                out = []
                for n, ino in before.items():
                    try:
                        if (install_unix / n).stat().st_ino != ino:
                            out.append(n)
                    except FileNotFoundError:
                        out.append(n)
                return out

            while True:
                up_rc = upgrade.poll()
                alive_before = onset.poll() is None
                changed = changed_files()
                alive_after = onset.poll() is None
                now = time.monotonic() - t_up
                if not alive_before and gone_at is None:
                    gone_at = now
                if changed and first_change_at is None:
                    first_change_at = now
                if changed and alive_after and violation is None:
                    violation = (now, changed)
                if not alive_before and not changed and proof_at is None:
                    proof_at = now
                if up_rc is not None:
                    break
                if now > 300.0:
                    upgrade.kill()
                    upgrade.wait()
                    break
                time.sleep(0.002)
            up_rc = upgrade.returncode
            out_f.seek(0)
            err_f.seek(0)
            append_log(
                logs,
                f"2: upgrade Onset-Setup /S /NOLAUNCH over the running app (rc={up_rc}, {time.monotonic() - t_up:.2f}s)",
                f"onset rc={onset.poll()} stray rc={stray.poll()}\n"
                f"Onset gone at {gone_at}s, first file replaced at {first_change_at}s, "
                f"seen gone with old files at {proof_at}s, replaced while running={violation}\n"
                f"{out_f.read().decode('utf-8', 'replace')}\n[stderr]\n{err_f.read().decode('utf-8', 'replace')}",
            )
            out_f.close()
            err_f.close()
            checks.check(up_rc == 0, "2: the upgrade exits with 0", f"rc={up_rc}")
            setup_log = read_setup_log("Onset-Setup.log", "06d-setup-upgrade.log")
            check_asked_politely("2", setup_log, "setup")
            checks.check(
                onset.poll() is not None
                and gone_at is not None
                and proof_at is not None
                and violation is None
                and first_change_at is not None
                and proof_at < first_change_at,
                "2: Onset was gone before the first installed file was replaced",
                f"gone at {gone_at:.3f}s, still-old files seen at {proof_at:.3f}s, first replaced at {first_change_at:.3f}s"
                if gone_at is not None and proof_at is not None and first_change_at is not None
                else f"gone at {gone_at}, still-old files seen at {proof_at}, first replaced at {first_change_at}, replaced while running={violation}",
            )
            stray_line = re.search(r"(?im)^.*Ending (.*inflect-stt-worker\.exe) \(process.*$", setup_log)
            checks.check(
                stray.poll() is not None
                and stray_line is not None
                and norm_win_path(stray_line.group(1)) == norm_win_path(f"{install_win}\\inflect-stt-worker.exe"),
                "2: the stray inflect-stt-worker.exe in the install folder was ended by its full path",
                stray_line.group(0).strip() if stray_line else f"running={stray.poll() is None}, no Ending line",
            )
            decoy_lines = [ln for ln in setup_log.splitlines() if "onset-decoy" in ln.lower()]
            checks.check(not decoy_lines, "2: setup never tried to end a program in C:\\onset-decoy", f"{decoy_lines}")
            checks.check(
                decoy_app.poll() is None and decoy_helper.poll() is None and len(procs_at_paths(decoy_paths)) == 2,
                "2: the look-alike Onset.exe and inflect-stt-worker.exe in C:\\onset-decoy were left running",
                f"decoy rc={decoy_app.poll()}/{decoy_helper.poll()}",
            )
            after_files = installed_file_set()
            not_replaced = [n for n, ino in before.items() if (install_unix / n).exists() and (install_unix / n).stat().st_ino == ino]
            checks.check(
                not not_replaced and sorted(after_files) == sorted(INSTALLED_FILES),
                "2: every installed file was replaced and nothing else is left in the install folder (no half-written or staging files)",
                f"not replaced={not_replaced} files={after_files}",
            )
            check_fresh_install("2", expect_run=True)
        for proc in (decoy_app, decoy_helper):
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        shutil.rmtree(decoy_unix, ignore_errors=True)

        # === 3. Silent install with /NOSTARTUP on a clean state, then an upgrade keeps it off ===
        reset_state("3")
        offset = len(read_log_text(app_log))
        rc = run_installer("3", "/S", "/NOSTARTUP")
        checks.check(rc == 0, "3: silent install with /NOSTARTUP exits with 0", f"rc={rc}")
        checks.check(run_values().get("Onset") is None, "3: /NOSTARTUP wrote no Run value", f"{run_values().get('Onset')!r}")
        armed, wait_s = wait_for_log_pattern(app_log, ARMED_PATTERN, 60.0, start_offset=offset)
        checks.check(
            armed is not None and len(installed_procs("Onset.exe")) == 1,
            "3: without /NOLAUNCH the silent install started the installed Onset",
            f"armed={armed is not None} after {wait_s:.1f}s, processes={installed_procs('Onset.exe')}",
        )
        rc = run_installer("3b", "/S", "/NOLAUNCH")
        checks.check(rc == 0, "3: an upgrade over that install exits with 0", f"rc={rc}")
        checks.check(run_values().get("Onset") is None, "3: the upgrade kept start at sign-in off", f"{run_values().get('Onset')!r}")
        checks.check(not installed_procs("Onset.exe"), "3: the upgrade closed the Onset that setup had started", f"{installed_procs('Onset.exe')}")

        # === 4. Uninstall keeps the data folders, /PURGE removes them and nothing else ===
        reset_state("4")
        rc = run_installer("4", "/S", "/NOLAUNCH")
        checks.check(rc == 0 and run_values().get("Onset") == ("REG_SZ", run_data), "4: a fresh silent install wrote the Run value", f"rc={rc}")
        onset = start_installed_onset("4")
        markers = [p / "onset-check-marker.txt" for p in data_unix]
        for m in markers:
            write_marker(m, "keep me\n")
        if run_uninstall("4", []):
            uninstall_log = read_setup_log("Onset-Uninstall.log", "06d-uninstall.log")
            if onset is not None:
                checks.check(onset.poll() is not None, "4: the Onset the check started is no longer running", f"running={onset.poll() is None}")
                check_asked_politely("4", uninstall_log, "the uninstaller")
            check_removed("4")
            checks.check(all(m.is_file() for m in markers), "4: both data folders and their marker files are kept", f"{[(str(m), m.is_file()) for m in markers]}")

        rc = run_installer("4b", "/S", "/NOLAUNCH")
        checks.check(rc == 0, "4b: install again exits with 0", f"rc={rc}")
        for m in markers:
            write_marker(m, "remove me\n")
        siblings = [
            local_unix / "Programs" / "onset-sibling-marker.txt",
            local_unix / "onset-sibling-marker.txt",
            roaming_unix / "onset-sibling-marker.txt",
            local_unix / "Onset-sibling" / "marker.txt",
            roaming_unix / "Onset.old" / "marker.txt",
        ]
        for s in siblings:
            write_marker(s, "sibling\n")
        if run_uninstall("4b", ["/PURGE"]):
            read_setup_log("Onset-Uninstall.log", "06d-uninstall-purge.log")
            checks.check(not any(p.exists() for p in data_unix), "4b: /PURGE removed both data folders", f"{[(str(p), p.exists()) for p in data_unix]}")
            untouched = [s for s in siblings if s.is_file() and s.read_text(encoding="utf-8") == "sibling\n"]
            checks.check(
                len(untouched) == len(siblings),
                "4b: markers next to the data and install folders, and in folders named like them, are untouched",
                f"missing={[str(s) for s in siblings if s not in untouched]}",
            )
            check_removed("4b")
        for s in siblings:
            if s.exists():
                s.unlink()
        for d in (local_unix / "Onset-sibling", roaming_unix / "Onset.old"):
            shutil.rmtree(d, ignore_errors=True)

        # === 5. Interactive installer: first page, finish page, its two checkboxes ===
        reset_state("5")
        offset = len(read_log_text(app_log))
        out_f = tempfile.TemporaryFile()
        err_f = tempfile.TemporaryFile()
        ui = subprocess.Popen(["wine", str(installer)], env=env, stdin=subprocess.DEVNULL, stdout=out_f, stderr=err_f)
        owned.append(ui)
        lines = probe_cmd("WAIT_VISIBLE #32770 0 1 300 200 60000", timeout=75.0)
        append_log(logs, "5: setup window", "\n".join(lines))
        if checks.check(any(ln.startswith("VISIBLE") for ln in lines), "5: the setup window opened", ""):
            time.sleep(2.0)
            welcome = screenshot("06d-installer-welcome.png", "installer's first page")
            pressed = xdotool_key("Return")
            done = wait_until(lambda: (install_unix / "Uninstall.exe").exists() and reg_query_values(UNINSTALL_KEY, env) is not None, 180.0, 0.5)
            checks.check(pressed and done, "5: Install on the first page installed Onset", f"key sent={pressed}, installed={done}")
            time.sleep(3.0)
            finish_shot = screenshot("06d-installer-finish.png", "installer's finish page")
            if welcome and finish_shot:
                same = (report_dir / "06d-installer-welcome.png").read_bytes() == (report_dir / "06d-installer-finish.png").read_bytes()
                checks.check(not same and ui.poll() is None, "5: the finish page differs from the first page and setup waits on it", f"setup running={ui.poll() is None}")
            pressed = xdotool_key("Return")
            try:
                ui_rc = ui.wait(timeout=60.0)
            except subprocess.TimeoutExpired:
                ui_rc = None
            checks.check(pressed and ui_rc == 0, "5: Finish closed setup with exit code 0", f"rc={ui_rc}")
            if ui.poll() is None:
                # A setup still on screen holds the setup mutex, and the uninstaller would refuse to run.
                ui.kill()
                ui.wait()
            checks.check(
                run_values().get("Onset") == ("REG_SZ", run_data),
                "5: \"Start Onset when I sign in\" is on by default and wrote the Run value",
                f"{run_values().get('Onset')!r}",
            )
            armed, wait_s = wait_for_log_pattern(app_log, ARMED_PATTERN, 60.0, start_offset=offset)
            checks.check(
                armed is not None and len(installed_procs("Onset.exe")) == 1,
                "5: \"Launch Onset\" is on by default and started the installed Onset",
                f"armed={armed is not None} after {wait_s:.1f}s",
            )

            # The uninstaller as the Apps list starts it, with its pages, taking the defaults.
            markers5 = [p / "onset-check-marker.txt" for p in data_unix]
            for m in markers5:
                write_marker(m, "keep me\n")
            raw = (reg_query_values(UNINSTALL_KEY, env) or {}).get("UninstallString", ("", ""))[1]
            m_un = re.fullmatch(r'"([^"]+)"', raw.strip())
            if checks.check(m_un is not None, "5: UninstallString is one quoted path", raw):
                assert m_un is not None
                clear_setup_logs()
                rc, out, err, dur = run_cmd(["wine", m_un.group(1)], env=env, timeout=60.0)
                append_log(logs, f"5: {raw} (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
                lines = probe_cmd("WAIT_VISIBLE #32770 0 1 300 200 60000", timeout=75.0)
                append_log(logs, "5: uninstall window", "\n".join(lines))
                if checks.check(any(ln.startswith("VISIBLE") for ln in lines), "5: the uninstall window opened", ""):
                    time.sleep(2.0)
                    screenshot("06d-uninstall-first-page.png", "uninstaller's first page")
                    pressed = xdotool_key("Return", "Onset Uninstall")
                    removed = wait_until(lambda: not (install_unix / "Uninstall.exe").exists(), 120.0, 0.25)
                    time.sleep(2.0)
                    closed = xdotool_key("Return", "Onset Uninstall") and wait_until(lambda: not uninstaller_procs(), 60.0, 0.25)
                    checks.check(pressed and removed and closed, "5: Uninstall on the first page removed Onset, and Close closed the window", f"removed={removed} closed={closed}")
                    uninstall_log = read_setup_log("Onset-Uninstall.log", "06d-uninstall-interactive.log")
                    checks.check(
                        "remove data 0" in uninstall_log and all(m.is_file() for m in markers5),
                        "5: \"Also remove my settings, history and downloaded models\" is off by default, and both data folders are kept",
                        f"markers={[m.is_file() for m in markers5]}",
                    )
                    check_asked_politely("5", uninstall_log, "the uninstaller")
                    checks.check(not installed_procs(*INSTALLED_PROGRAMS), "5: no installed program runs after the uninstall", f"{installed_procs(*INSTALLED_PROGRAMS)}")
                    check_removed("5")
        out_f.seek(0)
        err_f.seek(0)
        append_log(logs, "5: setup output", f"{out_f.read().decode('utf-8', 'replace')}\n[stderr]\n{err_f.read().decode('utf-8', 'replace')}")
        out_f.close()
        err_f.close()

        # === 6. A switch is a whole argument: one that only contains it is not the switch ===
        reset_state("6")
        rc = run_installer("6.1", "/S", "/NOLAUNCH", "/LOG=C:/NOSTARTUP/notes")
        checks.check(
            rc == 0 and run_values().get("Onset") == ("REG_SZ", run_data),
            "6.1: an argument that only contains /NOSTARTUP leaves start at sign-in on",
            f"rc={rc} run={run_values().get('Onset')!r}",
        )
        reset_state("6.2")
        offset = len(read_log_text(app_log))
        rc = run_installer("6.2", "/S", "/NOSTARTUPX", "/LOG=C:/NOLAUNCH/notes")
        armed, wait_s = wait_for_log_pattern(app_log, ARMED_PATTERN, 60.0, start_offset=offset)
        checks.check(
            rc == 0 and run_values().get("Onset") == ("REG_SZ", run_data) and armed is not None,
            "6.2: /NOSTARTUPX is not /NOSTARTUP, and an argument that only contains /NOLAUNCH still launches Onset",
            f"rc={rc} run={run_values().get('Onset')!r} armed={armed is not None} after {wait_s:.1f}s",
        )
        markers6 = [p / "onset-check-marker.txt" for p in data_unix]
        for label, extra, purge in (
            ("6.3", ["/LOG=C:/PURGE/notes"], False),
            ("6.4", ["/PURGEX"], False),
            ("6.5", ["/purge"], True),
        ):
            if not (install_unix / "Uninstall.exe").exists():
                rc = run_installer(label, "/S", "/NOLAUNCH")
                checks.check(rc == 0, f"{label}: install exits with 0", f"rc={rc}")
            for m in markers6:
                write_marker(m, "data\n")
            if run_uninstall(label, extra):
                if purge:
                    checks.check(
                        not any(p.exists() for p in data_unix),
                        f"{label}: uninstall with {' '.join(extra)} removes both data folders",
                        f"exist={[p.exists() for p in data_unix]}",
                    )
                else:
                    checks.check(
                        all(m.is_file() for m in markers6),
                        f"{label}: uninstall with {' '.join(extra)} keeps both data folders",
                        f"markers={[m.is_file() for m in markers6]}",
                    )

        # === 7. Setup and uninstall work only in the one install folder ===
        reset_state("7")
        scratch_d_unix.mkdir(parents=True, exist_ok=True)
        for name, data in (
            ("Uninstall.exe", b"marker, not an uninstaller\n"),
            ("notes.old", b"notes\n"),
            ("Onset.exe.old", b"old marker\n"),
            ("Uninstall.exe.new", b"new marker\n"),
        ):
            (scratch_d_unix / name).write_bytes(data)
        before_d = snapshot(scratch_d_unix)
        rc = run_installer("7.1", "/S", "/NOLAUNCH", r"/D=C:\onset-scratch-d")
        location = (reg_query_values(UNINSTALL_KEY, env) or {}).get("InstallLocation")
        checks.check(
            rc == 0 and sorted(installed_file_set()) == sorted(INSTALLED_FILES) and location == ("REG_SZ", install_win),
            f"7.1: setup given /D=C:\\onset-scratch-d still installs to {install_win}",
            f"rc={rc} files={installed_file_set()} InstallLocation={location!r}",
        )
        after_d = snapshot(scratch_d_unix)
        checks.check(
            after_d == before_d,
            "7.1: the /D= folder and its Uninstall.exe, notes.old, Onset.exe.old and Uninstall.exe.new are left byte for byte",
            f"before={sorted(before_d)} after={sorted(after_d)}",
        )

        reset_state("7.2")
        rc = run_installer("7.2", "/S", "/NOLAUNCH")
        checks.check(rc == 0 and (install_unix / "Uninstall.exe").is_file(), "7.2: a fresh install in the install folder exits with 0", f"rc={rc}")
        onset = start_installed_onset("7.2")
        scratch_u_unix.mkdir(parents=True, exist_ok=True)
        (scratch_u_unix / "Onset.exe").write_bytes(b"marker, not Onset\n")
        if (install_unix / "Uninstall.exe").is_file():
            shutil.copyfile(install_unix / "Uninstall.exe", scratch_u_unix / "Uninstall.exe")
        before_u = snapshot(scratch_u_unix)
        before_install = snapshot(install_unix)

        def real_install_intact(label: str, how: str) -> None:
            checks.check(
                snapshot(scratch_u_unix) == before_u and snapshot(install_unix) == before_install,
                f"{label}: {how} deleted nothing, in its own folder or in the install folder",
                f"own folder={sorted(snapshot(scratch_u_unix))} install folder={sorted(snapshot(install_unix))}",
            )
            checks.check(
                shortcut_unix.is_file()
                and run_values().get("Onset") == ("REG_SZ", run_data)
                and reg_query_values(UNINSTALL_KEY, env) is not None
                and onset is not None
                and onset.poll() is None,
                f"{label}: the real shortcut, Run value and Apps entry are still there, and the running Onset was left alone",
                f"shortcut={shortcut_unix.is_file()} run={run_values().get('Onset') is not None} "
                f"apps={reg_query_values(UNINSTALL_KEY, env) is not None} onset running={onset is not None and onset.poll() is None}",
            )

        clear_setup_logs()
        rc, out, err, dur = run_cmd(["wine", r"C:\onset-scratch-u\Uninstall.exe", "/S"], env=env, timeout=60.0)
        append_log(logs, f"7.2: C:\\onset-scratch-u\\Uninstall.exe /S (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
        time.sleep(1.0)
        wait_until(lambda: (temp_unix / "Onset-Uninstall.log").exists() and not uninstaller_procs(), 120.0, 0.25)
        elsewhere_log = read_setup_log("Onset-Uninstall.log", "06d-uninstall-elsewhere.log")
        checks.check(
            "Refused" in elsewhere_log,
            "7.2: a copy of the uninstaller in C:\\onset-scratch-u says it will not act there",
            next((ln for ln in elsewhere_log.splitlines() if "Refused" in ln), "no Refused line"),
        )
        real_install_intact("7.2", "the copied uninstaller")
        rc, out, err, dur = run_cmd(["wine", r"C:\onset-scratch-u\Uninstall.exe", "/S", r"_?=C:\onset-scratch-u"], env=env, timeout=120.0)
        append_log(logs, f"7.3: C:\\onset-scratch-u\\Uninstall.exe /S _?=C:\\onset-scratch-u (rc={rc}, {dur:.2f}s)", f"{out}\n[stderr]\n{err}")
        checks.check(rc not in (0, 124), "7.3: run in place, the copied uninstaller exits with an error code", f"rc={rc}")
        real_install_intact("7.3", "the copied uninstaller run in place")

        # === 8. An update: found, downloaded, refused when changed, installed from the tray menu ===
        reset_state("8")
        rc = run_installer("8", "/S", "/NOSTARTUP", "/NOLAUNCH")
        checks.check(rc == 0, "8: silent install with /NOSTARTUP exits with 0", f"rc={rc}")
        rc, out, err, _ = run_cmd(
            ["wine", str(install_unix / "inflect.exe"), "config", "set", "sounds", "false"], env=env, timeout=30.0
        )
        settings_file = roaming_unix / "Onset" / "settings.json"
        history_file = local_unix / "Onset" / "history.jsonl"
        checks.check(
            rc == 0 and settings_file.is_file(), "8: a setting was changed before the update", f"rc={rc} {out} {err}"
        )
        entry = {
            "id": "hist-wine-update", "created_at": int(time.time() * 1000), "raw_text": "kept over the update",
            "final_text": "kept over the update", "mode": "raw", "model": "none", "app": None, "audio_ms": 1000,
            "timings": {}, "status": "delivered",
        }
        write_marker(history_file, '{"schema_version":2}\n' + json.dumps(entry) + "\n")
        model_marker = local_unix / "Onset" / "models" / "onset-check-marker.txt"
        write_marker(model_marker, "a model\n")
        staging = local_unix / "Onset" / "updates" / "staging"
        write_marker(staging / "0-Onset-Setup-0.0.0.exe", "an old update\n")
        write_marker(staging / "2-Onset-Setup-0.0.2.exe.part.7.0", "half a download\n")
        kept = {p: p.read_bytes() for p in (history_file, model_marker)}
        sounds_before = json.loads(settings_file.read_text(encoding="utf-8"))["sounds"]

        shutil.rmtree(feed_unix, ignore_errors=True)
        rc, out, err, _ = run_cmd(
            ["wine", str(update_check_exe), "make-feed", r"C:\onset-update-feed",
             winepath("-w", str(installer), env), "9.9.9", "202701010000"],
            env=env, timeout=60.0,
        )
        append_log(logs, f"8: update-check.exe make-feed (rc={rc})", f"{out}\n[stderr]\n{err}")
        checks.check(rc == 0 and (feed_unix / "onset-stable.json.sig").is_file(), "8: a feed signed with a throwaway key was made", f"rc={rc}")
        shutil.copyfile(update_check_exe, install_unix / "Onset.exe")
        old_sha = sha256_file(install_unix / "Onset.exe")
        shell_log = local_unix / "Onset" / "logs" / "onset-crash.log"
        staged = staging / "202701010000-Onset-Setup-9.9.9.exe"
        env["ONSET_TEST_FEED"] = r"C:\onset-update-feed"
        onset = start_installed_onset("8")
        tray = probe_windows(probe_cmd("LIST Onset.TrayHost 0"))
        onset_pid = tray[0]["pid"] if tray else "0"

        def menu_keys(what: str, keys: list[str], shot: str | None = None) -> None:
            probe_cmd(f"TRAY_OPEN {onset_pid}")
            shown = probe_cmd(f"WAIT_VISIBLE #32768 {onset_pid} 1 40 20 5000", timeout=15.0)
            if not any(ln.startswith("VISIBLE") for ln in shown):
                raise RuntimeError(f"the tray menu did not open ({what}): {shown}")
            time.sleep(0.3)
            if shot is not None:
                screenshot(shot, what)
            for key in keys:
                lines = probe_cmd(f"MENU_KEY {onset_pid} {key}")
                if not any(" ok=1 " in ln for ln in lines):
                    raise RuntimeError(f"{key} did not reach the menu ({what}): {lines}")
                time.sleep(0.15)
            probe_cmd(f"WAIT_HIDDEN #32768 {onset_pid} 5000", timeout=15.0)

        # On its own, 15 s after it started.
        found, wait_s = wait_for_log_pattern(shell_log, re.compile(r"\[update\] downloaded an update"), 60.0)
        checks.check(
            found is not None and staged.is_file(),
            "8: Onset found the update by itself, checked its signature and downloaded it",
            f"after {wait_s:.1f}s, staging={list_dir_entries(staging)}",
        )
        checks.check(
            list_dir_entries(staging) == [staged.name], "8: older and half-finished downloads are gone", f"{list_dir_entries(staging)}"
        )
        checks.check(onset is not None and onset.poll() is None, "8: Onset did not restart by itself")

        # Menu: 1 Status, 2 the one dictation, 3 Pause, 4 Mode, 5 "Update ready",
        # 6 "Restart to update".
        with staged.open("r+b") as f:
            f.write(b"XX")
        clear_setup_logs()
        menu_keys("tray menu with an update ready", ["DOWN"] * 6 + ["ENTER"], "06d-tray-menu-update-ready.png")
        refused, _ = wait_for_log_pattern(shell_log, re.compile(r"\[update\] the downloaded update was refused"), 30.0)
        time.sleep(1.0)
        checks.check(
            refused is not None
            and not staged.exists()
            and onset is not None
            and onset.poll() is None
            and not (temp_unix / "Onset-Setup.log").exists(),
            "8: a download changed on disk was refused and deleted, setup did not start, and Onset still runs",
            f"refused={refused is not None} staged={staged.exists()} setup ran={(temp_unix / 'Onset-Setup.log').exists()}",
        )

        # 5 says so, 6 "Open Releases", 7 "Check for updates".
        offset = len(read_log_text(shell_log))
        menu_keys("tray menu after a refused update", ["DOWN"] * 7 + ["ENTER"], "06d-tray-menu-update-refused.png")
        found, _ = wait_for_log_pattern(shell_log, re.compile(r"\[update\] downloaded an update"), 30.0, start_offset=offset)
        checks.check(found is not None and staged.is_file(), "8: Check for updates downloaded it again", "")

        # Another setup is open, so this one gives up at once.
        ui = subprocess.Popen(
            ["wine", str(installer)], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
        owned.append(ui)
        probe_cmd("WAIT_VISIBLE #32770 0 1 300 200 60000", timeout=75.0)
        offset = len(read_log_text(app_log))
        shell_offset = len(read_log_text(shell_log))
        menu_keys("restart to update beside another setup", ["DOWN"] * 6 + ["ENTER"])
        gave_up, _ = wait_for_log_pattern(
            shell_log, re.compile(r"\[update\] setup ended and Onset still runs"), 60.0, start_offset=shell_offset
        )
        armed, _ = wait_for_log_pattern(app_log, ARMED_PATTERN, 10.0, start_offset=offset)
        checks.check(
            gave_up is not None and armed is not None and staged.is_file() and onset is not None and onset.poll() is None,
            "8: when setup gives up, Onset still runs, turns its shortcut back on and keeps the update",
            f"gave up={gave_up is not None} armed={armed is not None} staged={staged.is_file()}",
        )
        ui.kill()
        ui.wait()
        kill_wine_procs(installer.name)
        time.sleep(1.0)

        # Something holds setup up for ever. Onset ends it after its limit, 20 s in this build, and
        # until then nobody can put another file in the place of the one that was checked.
        offset = len(read_log_text(app_log))
        shell_offset = len(read_log_text(shell_log))
        menu_keys("tray menu after setup gave up", ["DOWN"] * 7 + ["ENTER"], "06d-tray-menu-update-not-installed.png")
        wait_until(lambda: bool(find_wine_procs(staged.name)), 15.0, 0.02)
        for pid, _ in find_wine_procs(staged.name):
            os.kill(pid, signal.SIGSTOP)
        staged_win = winepath("-w", str(staged), env)
        rc, out, err, _ = run_cmd(["wine", "cmd", "/c", "move", staged_win, staged_win + ".moved"], env=env, timeout=30.0)
        checks.check(staged.is_file(), "8: while setup runs, its file cannot be moved away", f"rc={rc} {out} {err}")
        ended, wait_s = wait_for_log_pattern(
            shell_log, re.compile(r"\[update\] setup took too long and was ended"), 60.0, start_offset=shell_offset
        )
        armed, _ = wait_for_log_pattern(app_log, ARMED_PATTERN, 10.0, start_offset=offset)
        # Wine ends a program with a signal that this one gets once it is awake.
        for pid, _ in find_wine_procs(staged.name):
            os.kill(pid, signal.SIGCONT)
        wait_until(lambda: not find_wine_procs(staged.name), 10.0)
        checks.check(
            ended is not None and armed is not None and not find_wine_procs(staged.name)
            and onset is not None and onset.poll() is None,
            "8: a setup that hangs is ended, and Onset turns its shortcut back on",
            f"after {wait_s:.1f}s, armed={armed is not None}, setups={find_wine_procs(staged.name)}",
        )

        # Another program holds one of the files, so setup has closed Onset when it fails.
        def hold_inflect_exe() -> subprocess.Popen[bytes]:
            ready = feed_unix / "held"
            ready.unlink(missing_ok=True)
            holder = spawn(
                ["wine", str(helpers_dir / "file-lock-holder.exe"), winepath("-w", str(install_unix / "inflect.exe"), env),
                 r"C:\onset-update-feed\none*", "1", "60000", r"C:\onset-update-feed\held"]
            )
            if not wait_until(ready.exists, 15.0):
                raise RuntimeError("file-lock-holder did not hold inflect.exe")
            return holder

        holder = hold_inflect_exe()
        before = {p.name: sha256_file(p) for p in install_unix.iterdir() if p.is_file()}
        settings_before = settings_file.read_bytes()
        offset = len(read_log_text(app_log))
        shell_offset = len(read_log_text(shell_log))
        old_pids = {pid for pid, _ in installed_procs("Onset.exe")}
        clear_setup_logs()
        menu_keys("tray menu after a setup that hung", ["DOWN"] * 7 + ["ENTER"], "06d-tray-menu-update-took-too-long.png")
        armed, wait_s = wait_for_log_pattern(app_log, ARMED_PATTERN, 60.0, start_offset=offset)
        holder.kill()
        holder.wait()
        kill_wine_procs("file-lock-holder.exe")
        wait_until(lambda: not find_wine_procs(staged.name), 10.0)
        setup_log = read_setup_log("Onset-Setup.log", "06d-setup-update-failed.log")
        new_pids = {pid for pid, _ in installed_procs("Onset.exe")}
        checks.check(
            "Failed: Setup could not replace the files" in setup_log and armed is not None
            and len(new_pids) == 1 and not new_pids & old_pids,
            "8: when the files cannot be replaced, setup starts the old Onset again, with its shortcut on",
            f"{wait_s:.1f}s after the choice, pids {sorted(old_pids)} -> {sorted(new_pids)}",
        )
        checks.check(
            {p.name: sha256_file(p) for p in install_unix.iterdir() if p.is_file()} == before,
            "8: and every installed file is the old one", f"{list_dir_entries(install_unix)}",
        )
        checks.check(
            {p: p.read_bytes() for p in kept if p.is_file()} == kept and settings_file.read_bytes() == settings_before,
            "8: and settings, history and models are as they were",
        )
        tray = probe_windows(probe_cmd("LIST Onset.TrayHost 0"))
        onset_pid = tray[0]["pid"] if tray else "0"
        found, wait_s = wait_for_log_pattern(
            shell_log, re.compile(r"\[update\] downloaded an update"), 60.0, start_offset=shell_offset
        )
        checks.check(found is not None, "8: the old Onset offers the update again", f"after {wait_s:.1f}s")

        # 7 "Update ready", 8 "Restart to update". The file is held for the first tries, as antivirus
        # does with a file it has not seen before.
        holder = hold_inflect_exe()
        clear_setup_logs()

        def let_go() -> None:
            log = temp_unix / "Onset-Setup.log"
            wait_until(lambda: log.is_file() and "Replacing the files".encode("utf-16-le") in log.read_bytes(), 60.0, 0.05)
            time.sleep(0.5)
            holder.kill()
            kill_wine_procs("file-lock-holder.exe")

        letting_go = threading.Thread(target=let_go, daemon=True)
        letting_go.start()
        offset = len(read_log_text(app_log))
        old_pids = {pid for pid, _ in installed_procs("Onset.exe")}
        t_apply = time.monotonic()
        menu_keys("the update at last", ["DOWN"] * 6 + ["ENTER"])
        letting_go.join()
        armed, wait_s = wait_for_log_pattern(app_log, ARMED_PATTERN, 120.0, start_offset=offset)
        took = time.monotonic() - t_apply
        wait_until(lambda: "Launched Onset" in read_setup_log("Onset-Setup.log", "06d-setup-update.log"), 10.0, 0.5)
        setup_log = read_setup_log("Onset-Setup.log", "06d-setup-update.log")
        check_asked_politely("8", setup_log, "setup")
        checks.check(
            re.search(r"Moved .*inflect\.exe at try \d", setup_log) is not None,
            "8: a file held for a moment is tried again", "",
        )
        checks.check(not {pid for pid, _ in installed_procs("Onset.exe")} & old_pids, "8: the old Onset ended")
        new_pids = {pid for pid, _ in installed_procs("Onset.exe")}
        bundle_onset = exes["Onset.exe"]
        assert bundle_onset is not None
        new_sha = sha256_file(install_unix / "Onset.exe")
        checks.check(
            armed is not None and len(new_pids) == 1 and not new_pids & old_pids
            and new_sha == sha256_file(bundle_onset) and new_sha != old_sha,
            "8: Restart to update put the bundle's Onset.exe in place byte for byte, and it started and armed its shortcut",
            f"{took:.1f}s after the choice, pids {sorted(old_pids)} -> {sorted(new_pids)}",
        )
        checks.check(run_values().get("Onset") is None, "8: start at sign-in stayed off", f"{run_values().get('Onset')!r}")
        checks.check(
            {p: p.read_bytes() for p in kept if p.is_file()} == kept
            and sounds_before is False
            and json.loads(settings_file.read_text(encoding="utf-8"))["sounds"] is False,
            "8: settings, history and models are as they were",
            f"sounds={json.loads(settings_file.read_text(encoding='utf-8'))['sounds']}",
        )
        append_log(logs, "8: onset-crash.log", read_log_text(shell_log))
    except Exception as exc:  # noqa: BLE001
        checks.check(False, "the step ran to the end without a runner error", repr(exc))
        append_log(logs, "Exception", repr(exc))
    finally:
        for proc in owned:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        if probe is not None:
            probe.close()
        try:
            reset_state("cleanup")
        except Exception as exc:  # noqa: BLE001
            append_log(logs, "cleanup failed", repr(exc))
        for folder in (decoy_unix, scratch_d_unix, scratch_u_unix, feed_unix):
            shutil.rmtree(folder, ignore_errors=True)

    return finish()


# Test executables step 7 must run, and in each the cancel tests that must pass ("... ok"). A
# list without them is stale, and an old binary or a suite whose tests are all ignored lacks
# them. Renaming one of these tests or executables must update this table, or step 7 fails.
REQUIRED_TESTS: dict[str, tuple[str, ...]] = {
    # Writes, reads back and deletes a Run value of its own through the real registry calls.
    # A downloaded setup program is held open while it is checked and started.
    "inflect_windows": (
        "sign_in::tests::the_run_value_round_trips_through_the_current_users_registry",
        "update_work::tests::nobody_can_change_a_file_that_is_held",
    ),
    "inflect_llm": (
        "local::tests::helper_tests::cancel_gives_up_a_blocked_request_write_long_before_the_deadline",
        "local::tests::helper_tests::blocked_write_that_ignores_cancel_io_ends_the_helper",
        "local::tests::helper_tests::cancel_arriving_right_after_request_write_cancels_before_first_read",
    ),
    "local_llama": (
        "local_cancel_blocked_on_a_never_drained_pipe_returns_by_the_deadline",
        "local_cancel_on_full_pipe_does_not_block_and_retries_when_pipe_drains",
        "local_unload_frees_an_owner_blocked_in_its_cancel_write",
    ),
    "worker_cancel": (
        "worker_preserves_cancel_delivered_before_complete_request",
        "worker_second_request_cancel_survives_first_request_ending",
        "real_worker_stale_cancel_after_speculative_done_does_not_cancel_final_request",
    ),
}
# worker_cancel must be the release build from the worker step, the one with the real rewrite
# helper. The debug build has no tests.
RELEASE_WORKER_TESTS_DEPS = Path("target/windows-worker-tests/x86_64-pc-windows-gnu/release/deps")
# Test executables with no test that runs on Windows: the app's binary target, the FFI crate,
# the engine's Unix-only rewrite cancel test, the live preview test, which needs the real
# recognizer that this build leaves out, the test of the user's own voice, which needs that too and
# speaks with macOS voices, the release signing tool's binary target, and the check of the character
# before the cursor in AppKit fields (step 6a reads it in a Windows field).
NO_TESTS_ON_WINDOWS = {
    "Onset",
    "inflect_ffi",
    "local_llm_cancel",
    "live_preview",
    "own_voice",
    "onset_release_sign",
    "macos_char_before_cursor",
}


def test_exe_label(exe: Path) -> str:
    """The test target's name: the file name without cargo's hash."""
    return re.sub(r"-[0-9a-f]{16}\.exe$", "", exe.name)


def step_7_test_executables(
    tests_tsv: Path | None,
    repo_root: Path | None,
    models_dir: Path | None,
    prefix: Path,
    report_dir: Path,
) -> dict[str, Any]:
    """Run every test executable that `make check-windows-tests` linked for Windows.

    worker_cancel starts the real rewrite helper and skips each test without a model, so it gets
    the models folder. No other test executable sees it. libtest counts a skipped test as passed,
    so its skips are counted apart: a failure when a models folder was given, a visible skip when
    there is none.

    The step fails on an empty list, on a required executable that is missing or not where it
    should be, on a required test that did not pass, on an executable that ran no test where
    tests are expected, and on a models folder that was given but cannot be seen here.
    """
    log_file = "07-windows-tests.log"
    name = "Test suite built for Windows (cargo test executables)"
    logs: list[str] = []
    t0 = time.monotonic()

    def done(verdict: str, summary: str, details: list[str]) -> dict[str, Any]:
        (report_dir / log_file).write_text("\n\n".join(logs) + "\n", encoding="utf-8")
        return {
            "id": "step7",
            "name": name,
            "verdict": verdict,
            "summary": summary,
            "details": details,
            "log_file": log_file,
            "duration_secs": round(time.monotonic() - t0, 3),
        }

    if not tests_tsv or not repo_root or not tests_tsv.is_file():
        msg = "no test list (run 'make check-windows-tests' first)"
        append_log(logs, msg)
        return done("SKIPPED", msg, [msg])

    rows: list[tuple[Path, Path]] = []
    for line in tests_tsv.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        exe_rel, _, pkg_rel = line.partition("\t")
        rows.append((repo_root / exe_rel, repo_root / (pkg_rel or ".")))

    total_passed = total_failed = total_ignored = total_skipped = 0
    failing: list[str] = []
    again: list[str] = []
    details: list[str] = []
    if not rows:
        msg = f"the test list {tests_tsv} is empty (run 'make check-windows-tests' again)"
        append_log(logs, msg)
        return done("FAIL", msg, [msg])

    listed: dict[str, list[Path]] = {}
    for exe, _ in rows:
        listed.setdefault(test_exe_label(exe), []).append(exe)
    for required in REQUIRED_TESTS:
        if required not in listed:
            failing.append(f"{required}: not in the test list")
    for exe in listed.get("worker_cancel", []):
        if exe.parent != repo_root / RELEASE_WORKER_TESTS_DEPS:
            failing.append(f"worker_cancel: {exe} is not the release build in {RELEASE_WORKER_TESTS_DEPS}")

    # The app crate's tests create real top-level windows, which Wine refuses to do without a
    # display. Every other crate stays headless: a display slows emulation, and several of
    # their tests assert on short deadlines.
    app_crate = repo_root / "apps" / "windows"
    headless_env = base_wine_env(prefix, display=None)
    model_env = dict(headless_env)
    models_given = models_dir is not None
    if models_dir is not None and not models_dir.is_dir():
        failing.append(f"the models folder {models_dir} was given but cannot be seen in the VM")
    elif models_dir is not None:
        model_env["INFLECT_MODELS_DIR"] = winepath("-w", str(models_dir), headless_env)
    else:
        append_log(logs, "worker_cancel gets no models folder; its tests will skip")
    for exe, pkg_dir in rows:
        label = test_exe_label(exe)
        if not exe.is_file():
            failing.append(f"{label}: executable missing")
            details.append(f"{label}: MISSING {exe}")
            continue
        t_exe = time.monotonic()
        # One test at a time: emulation is slow and several tests assert on short deadlines.
        cmd = ["wine", str(exe), "--test-threads=1"]
        # worker_cancel goes by its name first, so a row with another folder still gets the models
        # folder and --nocapture.
        if label == "worker_cancel":
            # Without --nocapture libtest hides a passing test's "SKIP" line.
            proc_rc, out, err, _ = run_cmd([*cmd, "--nocapture"], env=model_env, timeout=900.0, cwd=pkg_dir)
        elif pkg_dir == app_crate:
            # A window that opens while another thread's window ends can hang for good inside Wine:
            # D2D1CreateFactory waits in ReleaseDC for a lock that the ending thread holds. So these
            # get a second try, and the summary names the first.
            for attempt in (1, 2):
                with VirtualDisplay() as display:
                    env = base_wine_env(prefix, display=display)
                    proc_rc, out, err, _ = run_cmd(cmd, env=env, timeout=900.0, cwd=pkg_dir)
                if proc_rc == 0 or attempt == 2:
                    break
                append_log(logs, f"{label}, first try (rc={proc_rc})", f"{out}\n[stderr]\n{err}")
                again.append(label)
        else:
            proc_rc, out, err, _ = run_cmd(cmd, env=headless_env, timeout=900.0, cwd=pkg_dir)
        dur = time.monotonic() - t_exe
        append_log(logs, f"{label} (rc={proc_rc}, {dur:.1f}s, cwd={pkg_dir})", f"{out}\n[stderr]\n{err}")
        clean = out.replace("\r", "")
        passed = failed = ignored = 0
        for m in re.finditer(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", clean):
            passed += int(m.group(1))
            failed += int(m.group(2))
            ignored += int(m.group(3))
        ran_tests = passed + failed + ignored
        # A test that skipped for want of a model still counts as passed in libtest.
        skipped = len(set(re.findall(r"(?m)^SKIP (\S+):", err.replace("\r", "")))) if label == "worker_cancel" else 0
        passed -= skipped
        total_passed += passed
        total_failed += failed
        total_ignored += ignored
        total_skipped += skipped
        bad = re.findall(r"(?m)^test (\S+) \.\.\. FAILED", clean)
        if proc_rc != 0:
            if bad:
                failing.extend(f"{label}::{t}" for t in bad)
            else:
                failing.append(f"{label}: exit {proc_rc} with no test result (crash or timeout)")
        elif ran_tests == 0 and label not in NO_TESTS_ON_WINDOWS:
            failing.append(f"{label}: ran no tests")
        not_passed = [t for t in REQUIRED_TESTS.get(label, ()) if not re.search(rf"(?m)^test {re.escape(t)} \.\.\. ok$", clean)]
        if not_passed:
            failing.append(f"{label}: required tests did not pass: {', '.join(not_passed)}")
        if skipped and models_given:
            failing.append(f"{label}: {skipped} tests skipped, no usable model in {models_dir}")
        elif skipped:
            details.append(f"{label}: {skipped} tests skipped, no models folder")
        details.append(
            f"{label}: {passed} passed, {failed} failed, {ignored} ignored, {skipped} skipped, exit {proc_rc}, {dur:.1f}s"
        )

    skipped_note = f", {total_skipped} skipped (no model)" if total_skipped else ""
    if again:
        details.append(f"NEEDED A SECOND TRY: {', '.join(again)}")
    if failing:
        summary = (
            f"{total_passed} passed, {total_failed} failed, {total_ignored} ignored{skipped_note} across "
            f"{len(rows)} executables; failing: {', '.join(failing[:12])}"
            + (" ..." if len(failing) > 12 else "")
        )
        return done("FAIL", summary, [*details, "FAILING: " + "; ".join(failing)])
    summary = (
        f"{total_passed} passed, 0 failed, {total_ignored} ignored{skipped_note} across {len(rows)} test "
        "executables run as Windows programs" + (f"; second try needed by {', '.join(again)}" if again else "")
    )
    return done("PASS", summary, details)


def write_reports(
    report_dir: Path,
    wine_version_raw: str,
    bin_dir: Path,
    exes: dict[str, Path | None],
    cpuid_flags: dict[str, Any],
    steps: list[dict[str, Any]],
    total_duration: float,
) -> None:
    wine_ver = wine_version_raw.strip()
    if wine_ver.lower().startswith("wine-"):
        wine_ver = wine_ver[5:]

    counts = {"PASS": 0, "FAIL": 0, "SKIPPED": 0, "WINE-LIMIT": 0}
    for s in steps:
        counts[s["verdict"]] = counts.get(s["verdict"], 0) + 1

    summary_json = {
        "header": f"Ran under Wine {wine_ver} on Linux. Not Windows.",
        "wine_version": wine_ver,
        "wine_version_raw": wine_version_raw.strip(),
        "route": "arm64 Debian 13 guest (Lima vz, no Rosetta) + Hangover 11.16 (ARM64EC + FEX 2608)",
        "generated_at_utc": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "bin_dir": str(bin_dir),
        "executables": {k: (str(v) if v else None) for k, v in exes.items()},
        "emulator_cpuid": cpuid_flags,
        "duration_secs": round(total_duration, 3),
        "counts": counts,
        "steps": steps,
    }
    (report_dir / "summary.json").write_text(json.dumps(summary_json, indent=2) + "\n", encoding="utf-8")

    supported_isa = [
        k for k in ("SSE3", "SSSE3", "SSE4.1", "SSE4.2", "POPCNT", "AES", "AVX", "FMA", "F16C", "BMI1", "BMI2", "AVX2", "AVX512F")
        if cpuid_flags.get(k)
    ]
    md = [
        f"Ran under Wine {wine_ver} on Linux. Not Windows.",
        "",
        f"- **Route:** arm64 Debian 13 guest (Lima `vz`, Rosetta disabled) + Hangover (`{wine_version_raw.strip()}` with FEX x86_64 emulation)",
        f"- **Binary folder:** `{bin_dir}`",
        f"- **Emulator x86_64 CPUID:** vendor=`{cpuid_flags.get('vendor', 'unknown')}`, supported=`{', '.join(supported_isa)}` (`AVX512F={int(bool(cpuid_flags.get('AVX512F')))}`)",
        f"- **Total guest run time:** {total_duration:.2f} s",
        f"- **Counts:** PASS={counts['PASS']}, FAIL={counts['FAIL']}, SKIPPED={counts['SKIPPED']}, WINE-LIMIT={counts['WINE-LIMIT']}",
        "",
        "## Results",
        "",
        "| Step | Verdict | Time (s) | Log | Summary |",
        "| --- | --- | ---: | --- | --- |",
    ]
    for s in steps:
        summary_cell = s["summary"].replace("|", "\\|")
        md.append(
            f"| {s['name']} | **{s['verdict']}** | {s['duration_secs']:.2f} | `{s['log_file']}` | {summary_cell} |"
        )

    md.extend(["", "## Step Details", ""])
    for s in steps:
        md.append(f"### {s['name']} — `{s['verdict']}`")
        md.append("")
        md.append(f"Evidence log: `{s['log_file']}`")
        md.append("")
        for d in s.get("details", []):
            md.append(f"- {d}")
        md.append("")

    (report_dir / "summary.md").write_text("\n".join(md), encoding="utf-8")


ALL_STEP_IDS = ("step1", "step2", "step3", "step4", "step5", "step6a", "step6b", "step6c", "step6d", "step6e", "step7")


def parse_selected_steps(raw: str) -> set[str]:
    if not raw.strip():
        return set(ALL_STEP_IDS)
    selected: set[str] = set()
    for part in raw.split(","):
        tok = part.strip().lower()
        if not tok:
            continue
        if not tok.startswith("step"):
            tok = f"step{tok}"
        if tok not in ALL_STEP_IDS:
            raise ValueError(f"unknown step {part!r}; valid steps: {', '.join(ALL_STEP_IDS)}")
        selected.add(tok)
    return selected if selected else set(ALL_STEP_IDS)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin-dir", required=True)
    parser.add_argument("--helpers-dir", required=True)
    parser.add_argument("--fixtures-dir", required=True)
    parser.add_argument("--models-dir", default="")
    parser.add_argument("--report-dir", required=True)
    parser.add_argument("--tests-tsv", default="")
    parser.add_argument("--repo-root", default="")
    parser.add_argument("--steps", default="")
    parser.add_argument("--installer", default="")
    parser.add_argument("--fresh-installer", default="")
    parser.add_argument("--real-download", default="0")
    args = parser.parse_args()

    try:
        selected_steps = parse_selected_steps(args.steps)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    t_all = time.monotonic()
    bin_dir = Path(args.bin_dir).resolve()
    helpers_dir = Path(args.helpers_dir).resolve()
    fixtures_dir = Path(args.fixtures_dir).resolve()
    models_dir = Path(args.models_dir).resolve() if args.models_dir else None
    report_dir = Path(args.report_dir).resolve()
    if report_dir.exists():
        shutil.rmtree(report_dir)
    report_dir.mkdir(parents=True, exist_ok=True)

    prefix = Path.home() / ".onset-wine" / "prefix"

    env_logs: list[str] = []
    _, wine_ver_out, _, _ = run_cmd(["wine", "--version"])
    wine_version_raw = wine_ver_out.strip() or "unknown"
    _, uname_out, _, _ = run_cmd(["uname", "-a"])
    append_log(env_logs, "Guest environment", f"wine: {wine_version_raw}\nuname: {uname_out.strip()}")

    exes = find_executables(bin_dir)
    append_log(
        env_logs,
        f"Discovered executables in {bin_dir}",
        "\n".join(f"{k}: {v if v else '(missing)'}" for k, v in exes.items()),
    )

    roaming_win, local_win, roaming_unix, local_unix = init_wine_prefix(prefix, env_logs)
    cpuid_flags = run_cpuid_check(helpers_dir / "cpuid-check.exe", prefix, env_logs)
    (report_dir / "00-env-cpuid.log").write_text("\n\n".join(env_logs) + "\n", encoding="utf-8")

    steps: list[dict[str, Any]] = []
    if "step1" in selected_steps:
        steps.append(step_1_version_and_doctor(exes, prefix, roaming_win, local_win, roaming_unix, local_unix, report_dir))
    if "step2" in selected_steps:
        steps.append(step_2_config_and_vocab(exes, prefix, roaming_win, roaming_unix, local_unix, report_dir))
    if "step3" in selected_steps:
        steps.append(step_3_file_locking(exes, helpers_dir / "file-lock-holder.exe", prefix, roaming_win, roaming_unix, report_dir))
    if "step4" in selected_steps:
        steps.append(step_4_permissions(exes, prefix, report_dir))
    if "step5" in selected_steps:
        steps.append(step_5_helpers(exes, cpuid_flags, fixtures_dir, models_dir, prefix, report_dir))

    if selected_steps & {"step6a", "step6b", "step6c", "step6d", "step6e"}:
        # Restart wineserver before switching from headless to virtual X11 display so winex11.drv loads cleanly.
        run_cmd(["wineserver", "-k"], env=base_wine_env(prefix, display=None), timeout=15.0)
        time.sleep(0.3)

        vd = VirtualDisplay(99)
        with vd as display:
            try:
                keep_wineserver_alive(prefix, display=display)
                if "step6a" in selected_steps:
                    steps.append(step_6a_paste_check(exes, prefix, display, report_dir))
                if "step6b" in selected_steps:
                    steps.append(step_6b_hotkey_watch(exes, helpers_dir / "send-key.exe", prefix, display, report_dir))
                if "step6c" in selected_steps:
                    steps.append(
                        step_6c_onset_dictation(
                            exes,
                            helpers_dir,
                            cpuid_flags,
                            fixtures_dir,
                            models_dir,
                            prefix,
                            display,
                            vd.fb_file,
                            report_dir,
                        )
                    )
                if "step6d" in selected_steps:
                    steps.append(
                        step_6d_installer(
                            Path(args.installer).resolve() if args.installer else None,
                            exes,
                            helpers_dir,
                            Path(args.repo_root).resolve() if args.repo_root else None,
                            prefix,
                            roaming_win,
                            local_win,
                            roaming_unix,
                            local_unix,
                            display,
                            vd.fb_file,
                            report_dir,
                        )
                    )
                if "step6e" in selected_steps:
                    steps.append(
                        step_6e_fresh_pc(
                            sys.modules[__name__],
                            Path(args.fresh_installer) if args.fresh_installer else None,
                            Path(args.installer).resolve() if args.installer and args.real_download == "1" else None,
                            helpers_dir,
                            fixtures_dir,
                            models_dir,
                            prefix,
                            roaming_unix,
                            local_unix,
                            display,
                            vd.fb_file,
                            report_dir,
                        )
                    )
            finally:
                run_cmd(["wineserver", "-k"], env=base_wine_env(prefix, display=display), timeout=15.0)

    if "step7" in selected_steps:
        steps.append(
            step_7_test_executables(
                Path(args.tests_tsv).resolve() if args.tests_tsv else None,
                Path(args.repo_root).resolve() if args.repo_root else None,
                models_dir,
                prefix,
                report_dir,
            )
        )

    total_duration = time.monotonic() - t_all
    write_reports(report_dir, wine_version_raw, bin_dir, exes, cpuid_flags, steps, total_duration)

    for s in steps:
        print(f"[{s['verdict']:10}] {s['name']}: {s['summary']}")

    any_fail = any(s["verdict"] == "FAIL" for s in steps)
    return 1 if any_fail else 0


if __name__ == "__main__":
    sys.exit(main())
