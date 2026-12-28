#!/usr/bin/env python3
"""Tests of the scripts, with made-up programs in place of builds, models, Wine and GitHub.

  python3 scripts/tests.py
"""

import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[1]
# The one macOS brings is 3.2, and the scripts must run on it.
BASH = "/bin/bash"
os.environ["SCOREBOARD_MODELS"] = "/nowhere"


def module(path):
    path = ROOT / path
    sys.path.insert(0, str(path.parent))
    spec = importlib.util.spec_from_file_location(path.stem.replace("-", "_"), path)
    loaded = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = loaded
    spec.loader.exec_module(loaded)
    return loaded


class Sandbox(unittest.TestCase):
    """A folder that looks like the repository, and a home and programs of its own."""

    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix="onset-script-test-"))
        self.addCleanup(shutil.rmtree, self.dir)
        self.repo, self.bin = self.dir / "repo", self.dir / "bin"
        self.bin.mkdir()
        shutil.copytree(ROOT / "scripts", self.repo / "scripts")
        self.tmp = self.dir / "tmp"
        self.tmp.mkdir()
        self.env = {"HOME": str(self.dir / "home"), "TMPDIR": str(self.tmp),
                    "PATH": f"{self.bin}:{os.environ['PATH']}"}

    def program(self, path, body):
        path = self.bin / path if isinstance(path, str) else path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"#!{BASH}\n{body}\n")
        path.chmod(0o755)
        return path

    def run_script(self, script, *args, **env):
        return subprocess.run([BASH, str(self.repo / "scripts" / script), *map(str, args)], cwd=self.repo,
                              env={**self.env, **env}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    def git(self, *args):
        # After a commit git tidies up in the background, and would still write while the folder is deleted.
        subprocess.run(["git", "-c", "maintenance.auto=false", "-c", "user.name=t", "-c", "user.email=t@example.com",
                        *args], cwd=self.repo, check=True, stdout=subprocess.DEVNULL)


class Gate(Sandbox):
    def setUp(self):
        super().setUp()
        self.git("init", "-q")
        self.git("commit", "-q", "--allow-empty", "-m", "one")
        self.program("limactl", "echo onset-wine")

    def test_missing_speech_assets_do_not_count_as_full_coverage(self):
        # The Rust harness reports success even when a model-dependent check returns early.
        self.program("make", """echo 'skipped: needs a local model and the fixtures (make fixtures)'
echo 'test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'""")
        result = self.run_script("gate.sh", "tag", GATE_ONLY="helpers")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertNotIn("passed=9", result.stdout)
        self.assertIn("skipped: live-preview", result.stdout)
        strict = self.run_script("gate.sh", "strict", GATE_ONLY="helpers", GATE_STRICT="1")
        self.assertNotEqual(strict.returncode, 0, strict.stdout)

    def test_a_wine_run_that_stops_early_shows_no_earlier_result(self):
        old = self.repo / "target/windows-wine/report/summary.md"
        old.parent.mkdir(parents=True)
        old.write_text("- **Counts:** PASS=11, FAIL=0\n")
        self.program("make", "exit 1")
        out = self.run_script("gate.sh", "tag", GATE_ONLY="wine")
        self.assertIn("wine: FAILED", out.stdout)
        self.assertNotIn("PASS=11", out.stdout)

    def test_it_leaves_no_data_folder_behind(self):
        self.program("make", "exit 0")
        # The one of macOS does not look at TMPDIR.
        self.program("mktemp", f'exec /usr/bin/mktemp -d "{self.tmp}/XXXXXX"')
        self.assertIn("gate: passed", self.run_script("gate.sh", "tag", GATE_ONLY="parity").stdout)
        self.assertEqual(list(self.tmp.iterdir()), [])


class Release(Sandbox):
    """Stops at the build, which says what it was asked for."""

    def setUp(self):
        super().setUp()
        self.program(self.repo / "apps/macos/build.sh", "exit 7")
        (self.repo / "Cargo.toml").write_text('[workspace.package]\nversion = "0.9.0"\n')
        self.git("init", "-q")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "one")

    def build(self, *version):
        return self.run_script("release.sh", "stable", *version, "--stage", "build", self.dir / "out",
                               CODESIGN_IDENTITY="nobody").stdout

    def test_the_version_tag_counts_beside_a_nightly_tag(self):
        self.git("tag", "v1.2.0")
        self.git("tag", "-a", "nightly", "-m", "nightly")
        self.assertIn("version=1.2.0 ", self.build())
        self.assertIn("version=1.2.0 ", self.build("1.2.0"))
        self.assertIn("does not match", self.build("1.3.0"))

    def test_two_version_tags_need_a_choice(self):
        self.git("tag", "v1.2.0")
        self.git("tag", "v1.2.1")
        self.assertIn("more than one version tag", self.build())
        self.assertIn("version=1.2.1 ", self.build("v1.2.1"))

    def test_the_manifest_of_a_bridge_release_is_checked_with_the_old_key(self):
        self.program(self.repo / "target/release/onset-release-sign", 'echo "tool: $*"')
        out = self.dir / "out"
        out.mkdir()
        (out / "onset-stable.json").write_text("{}")
        sign = ["release.sh", "stable", "--stage", "sign", out]
        said = self.run_script(*sign, ONSET_RELEASE_SIGNING_KEY="seed").stdout
        self.assertTrue(said.endswith("onset-stable.json\n"), said)
        said = self.run_script(*sign, ONSET_RELEASE_SIGNING_KEY="seed", ONSET_RELEASE_OLD_PUBLIC_KEY="old=").stdout
        self.assertTrue(said.endswith("onset-stable.json --pub-key old=\n"), said)


class Parity(unittest.TestCase):
    def test_a_platform_that_never_ran_has_no_row_that_is_done(self):
        parity = module("scripts/parity.py")
        data = tomllib.loads(parity.PARITY_TOML.read_text())
        self.assertEqual(parity.validate(data, parity.PARITY_MD, False)[0], [])
        data["features"][0]["ios"]["status"] = "done"
        self.assertIn("cannot be `done`", parity.validate(data, parity.PARITY_MD, False)[0][0])


class Models(Sandbox):
    def test_the_folder_of_the_installed_app_comes_first(self):
        support = Path(self.env["HOME"]) / "Library/Application Support"
        folder = lambda **env: self.run_script("models-dir.sh", **env).stdout.strip()
        self.assertEqual(folder(), str(support / "Onset/models"))
        (support / "Inflect/models").mkdir(parents=True)
        self.assertEqual(folder(), str(support / "Inflect/models"))
        (support / "Onset/models").mkdir(parents=True)
        self.assertEqual(folder(), str(support / "Onset/models"))
        self.assertEqual(folder(INFLECT_MODELS_DIR="/mine"), "/mine")


# Writes what `inflect bench` does for one clip, in the state $STATUS.
FAKE_BENCH = """
echo "$*" >> "$CALLS"
while [[ $# -gt 0 ]]; do [[ "$1" == --report ]] && out="$2"; shift; done
[[ -n "${out:-}" ]] || exit 0
mkdir -p "$out"
echo '{"fixtures":[{"name":"a","runs":[{"clip_name":"a","status":"'$STATUS'","raw_text":null,"actual_text":null}]}]}' > "$out/report.json"
"""


class Styles(Sandbox):
    def setUp(self):
        super().setUp()
        self.calls = self.dir / "calls"
        self.inflect = self.program("inflect", FAKE_BENCH)
        self.env["CALLS"] = str(self.calls)

    def compare(self, status):
        return self.run_script("styles/off_equals_main.sh", self.dir, self.dir / "out", self.inflect, self.inflect,
                               STATUS=status)

    def test_two_sides_that_failed_are_not_identical(self):
        done = self.compare("error")
        self.assertNotEqual(done.returncode, 0)
        self.assertNotIn("IDENTICAL", done.stdout)

    def test_app_styles_are_off_and_every_mode_is_compared(self):
        self.assertIn("IDENTICAL", self.compare("ok").stdout)
        calls = self.calls.read_text()
        self.assertEqual(calls.count("config set app_styles.enabled false"), 6)
        for mode in ("raw", "clean", "professional"):
            self.assertEqual(calls.count(f"--mode {mode} "), 2)

    def test_speed_measures_a_side_without_an_app(self):
        done = self.run_script("styles/speed.sh", self.dir, self.dir / "out", 1, f"main={self.inflect}:clean",
                               f"mail={self.inflect}:clean:com.example.mail", STATUS="ok")
        self.assertEqual(done.returncode, 0, done.stdout)
        self.assertNotIn("failed", done.stdout)
        self.assertEqual(self.calls.read_text().count("bench --session"), 2)


class ProveIdle(Sandbox):
    def test_it_measures_after_the_dictation(self):
        self.program("cargo", "exit 0")
        self.program("pgrep", "exit 1")
        self.program("ps", f'[[ -e "{self.dir}/idle" ]] && echo idle || echo dictating')
        self.program(self.repo / "target/release/examples/idle_probe",
                     f'sleep 1.5; echo post_dictation; touch "{self.dir}/idle"; echo "pid=1 idle_window_secs=1"; sleep 2')
        self.env["PATH"] = f"{self.bin}:/usr/bin:/bin"
        out = self.run_script("prove-idle.sh", 1)
        self.assertEqual(out.returncode, 0, out.stdout)
        self.assertIn("idle\n", out.stdout)
        self.assertNotIn("dictating", out.stdout)
        self.assertIn("post_dictation", out.stdout)


class Timeline(unittest.TestCase):
    def test_a_clip_without_speech_does_not_lose_the_others(self):
        timeline = module("scripts/preview/timeline.py")
        said = {"wav": "/w/talk.gap300.wav", "partials": [[100, "hello"]], "finished_ms": 900, "final_text": "Hello",
                "release_to_insert_ms": 100, "deliver_ms": 1, "main_cpu_s": 0.1, "helper_cpu_s": 0.1,
                "helper_peak_footprint": 0, "load": 1.0}
        silent = {"wav": "/w/hush.gap300.wav", "partials": [], "final_text": ""}
        with redirect_stderr(io.StringIO()) as told:
            rows = timeline.measure([silent, said], {"talk": [["hello", 0, 50]], "hush": []})
        self.assertEqual([row["clip"] for row in rows], ["talk"])
        self.assertIn("hush", told.getvalue())


class Scoreboard(unittest.TestCase):
    def test_show_prints_what_was_said_in_a_clip_from_a_tsv(self):
        score = module("scripts/scoreboard/score.py")
        row = {"id": "clip-000", "place": "notes", "half": "open", "said": "good morning", "heard": "good mourning",
               "final": "Good mourning", "want": "good morning", "points": 50.0, "losses": []}
        with tempfile.TemporaryDirectory() as folder, redirect_stdout(io.StringIO()) as page:
            run = Path(folder) / "run.json"
            run.write_text(json.dumps({"rows": [row]}))
            score.show(SimpleNamespace(label=str(run), ids=["clip-000"]))
        self.assertIn("--- said\ngood morning\n", page.getvalue())


class Wine(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.wine = module("scripts/wine/run-checks-in-vm.py")

    def test_what_wine_cannot_do_hides_no_failure(self):
        verdict = self.wine.verdict_of
        self.assertEqual(verdict([], []), "PASS")
        self.assertEqual(verdict([], ["stub"]), "WINE-LIMIT")
        self.assertEqual(verdict(["text mismatch"], ["stub"]), "FAIL")

    def test_a_step_that_raises_fails_and_the_report_keeps_the_others(self):
        def broken():
            raise RuntimeError("no lock")

        fine = {"id": "step1", "name": "one", "verdict": "PASS", "summary": "fine", "log_file": "1", "duration_secs": 1}
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            steps = [self.wine.attempt("step1", folder, lambda: fine), self.wine.attempt("step3", folder, broken)]
            self.wine.write_reports(folder, "wine-1", folder, {}, {}, steps, 1.0)
            page = (folder / "summary.md").read_text()
            self.assertIn("PASS=1, FAIL=1", page)
            self.assertIn("no lock", page)
            self.assertIn("in broken", (folder / steps[1]["log_file"]).read_text())

    def step_5(self, transcript):
        """Step 5 with a recognizer that writes `transcript`."""
        def run_cmd(cmd, **_):
            if "list" in cmd:
                return 0, "* tiny speech installed Tiny\n", "", 0.0
            return 0, transcript, "", 0.0

        fakes = {"run_cmd": run_cmd, "winepath": lambda _flag, path, _env: path,
                 "kill_parent_and_wait_worker": lambda *_a, **_k: (True, "helper gone")}
        kept = {name: getattr(self.wine, name) for name in fakes}
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            for name in ("normal-pace", "filler-heavy"):
                (folder / f"{name}.wav").touch()
                (folder / f"{name}.txt").write_text("Update the page, please.\n")
            exes = {name: folder / name for name in self.wine.EXE_NAMES}
            flags = dict.fromkeys(("AVX2", "FMA", "F16C"), True)
            try:
                for name, fake in fakes.items():
                    setattr(self.wine, name, fake)
                return self.wine.step_5_helpers(exes, flags, folder, folder, folder, folder)
            finally:
                for name, real in kept.items():
                    setattr(self.wine, name, real)

    def test_step_5_fails_on_wrong_words(self):
        self.assertEqual(self.step_5("update the page please\r\n")["verdict"], "PASS")
        wrong = self.step_5("Update the stage, please.")
        self.assertEqual(wrong["verdict"], "FAIL")
        self.assertIn("stage", wrong["summary"])


if __name__ == "__main__":
    unittest.main()
