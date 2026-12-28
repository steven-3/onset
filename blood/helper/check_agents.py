#!/usr/bin/env python3
"""Runs the built `onset-helper` with made-up sessions of Claude Code and Codex.

  python3 blood/helper/check_agents.py PROGRAM [unittest options]

A hook is started as both programs do it, through `sh`, with what their documentation says on stdin. Nothing of the
person at this Mac is read or written: every test has a folder of its own.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import uuid

import check

CLAUDE = {"CLAUDECODE": "1", "CLAUDE_CODE_ENTRYPOINT": "cli", "__CFBundleIdentifier": "com.apple.Terminal"}
CLEAN = {"PATH": "/usr/bin:/bin"}


class Agents(unittest.TestCase):
    def setUp(self):
        # Short, because the path of a socket has at most 103 bytes.
        self.folder = os.path.realpath(tempfile.mkdtemp(prefix="onset", dir="/tmp"))
        self.addCleanup(shutil.rmtree, self.folder)
        os.symlink(os.path.abspath(check.PROGRAM), self.folder + "/hook")
        self.helper = self.start()

    def start(self, agents=("claude_code", "codex")):
        helper = check.Helper(f"onset.helper.test.{uuid.uuid4().hex}")
        self.addCleanup(lambda: helper.process.poll() is None and helper.end())
        helper.send({"do": "listen", "agents": list(agents), "at": self.folder})
        self.assertEqual(helper.next(), {"event": "sessions", "sessions": []})
        return helper

    def hook(self, agent, event, env=None, turn="1", session="s", **fields):
        """What `onset.engine.agents` puts into the settings. Returns how long it took."""
        quoted = f"'{self.folder}/hook'"
        command = f"[ ! -x {quoted} ] || {quoted} hook {agent} '{self.folder}' >/dev/null 2>&1 || :"
        payload = {"session_id": session, "cwd": "/Users/x/fence", "hook_event_name": event, "prompt_id" if agent == "claude_code" else "turn_id": turn, **fields}
        began = time.monotonic()
        done = subprocess.run(["sh", "-c", command], input=json.dumps(payload).encode(), capture_output=True,
                              env={**CLEAN, **((CLAUDE if agent == "claude_code" else {}) if env is None else env)}, timeout=10)
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, b"", b""))
        return time.monotonic() - began

    def next(self, event):
        """The next frame that is not the list of sessions."""
        while (frame := self.helper.next())["event"] == "sessions":
            pass
        self.assertEqual(frame["event"], event, frame)
        return frame

    def quiet(self, seconds=1.2):
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            try:
                self.assertEqual(self.helper.next(left)["event"], "sessions")
            except check.queue.Empty:
                return

    def test_tells_what_ended_failed_and_waits(self):
        for agent, end in (("claude_code", "Stop"), ("codex", "Stop")):
            self.hook(agent, "UserPromptSubmit", prompt="Mend the\nfence")
            time.sleep(1.1)
            self.hook(agent, end, last_assistant_message="It **stands**.\n\nAnything else?")
            item = self.next("finished")["item"]
            self.assertEqual({k: item[k] for k in ("id", "source", "server", "place", "title", "line", "link")},
                             {"id": f"{agent}:s", "source": agent, "server": agent, "place": "fence", "title": "Mend the fence",
                              "line": "It **stands**. Anything else?", "link": None})
            self.hook(agent, "UserPromptSubmit", turn="2", prompt="And paint it")
            self.hook(agent, "PermissionRequest", turn="2", tool_name="Bash", tool_input={"command": "paint fence"})
            if agent == "claude_code":
                self.hook(agent, "Notification", turn="2", notification_type="permission_prompt", message="Claude needs your permission")
            self.assertEqual(self.next("waiting")["item"]["line"], "paint fence")
            self.hook(agent, "PostToolUse", turn="2", tool_name="Bash", tool_input={"command": "paint fence"}, tool_response="")
            self.assertEqual(self.next("no_longer_waiting")["ids"], [f"{agent}:s"])
            time.sleep(1.1)
            if agent == "claude_code":
                self.hook(agent, "StopFailure", turn="2", error="overloaded", last_assistant_message="API Error: 529")
                self.assertEqual(self.next("failed")["item"]["line"], "API Error: 529")
            else:
                self.hook(agent, "PostModelRequest", turn="2", status="failed", error='{"error":{"message":"No paint"}}')
                self.assertEqual(self.next("failed")["item"]["line"], "No paint")
            self.hook(agent, "SessionEnd", turn="2", reason="other")
        self.quiet(0.5)
        self.assertEqual(self.helper.all[-1], {"event": "sessions", "sessions": []})

    def test_lists_every_session(self):
        self.hook("claude_code", "UserPromptSubmit", session="a", prompt="Mend the fence")
        self.hook("codex", "UserPromptSubmit", session="b", prompt="Mow the lawn")
        self.hook("codex", "PermissionRequest", session="b", tool_name="Bash", tool_input={"command": "mow"})
        self.next("waiting")
        rows = {row["id"]: row for row in self.helper.all[-2]["sessions"]}
        self.assertEqual(rows["claude_code:a"]["state"], "running")
        self.assertEqual(rows["claude_code:a"]["app"], "com.apple.Terminal")
        self.assertEqual((rows["codex:b"]["state"], rows["codex:b"]["folder"]), ("waiting", "/Users/x/fence"))
        # Without Codex its question is gone at once.
        self.helper.send({"do": "listen", "agents": ["claude_code"], "at": self.folder})
        self.assertEqual(self.next("no_longer_waiting")["ids"], ["codex:b"])
        self.assertEqual([row["id"] for row in self.helper.next()["sessions"]], ["claude_code:a"])
        self.hook("codex", "UserPromptSubmit", session="b", prompt="Mow the lawn")
        self.helper.none(0.5)
        self.helper.send({"do": "listen", "agents": [], "at": self.folder})
        self.assertEqual(self.helper.next()["sessions"], [])
        self.assertFalse(os.path.exists(self.folder + "/socket"))
        # Connected again, in the same helper.
        self.helper.send({"do": "listen", "agents": ["codex"], "at": self.folder})
        self.assertEqual(self.helper.next()["sessions"], [])
        self.hook("codex", "UserPromptSubmit", session="b", prompt="Mow the lawn")
        self.assertEqual(self.helper.next()["sessions"][0]["title"], "Mow the lawn")

    def test_says_nothing_of_the_sessions_of_others(self):
        t3 = {"T3CODE_THREAD_ID": "made-up"}
        for agent, env in (("claude_code", {**CLAUDE, **t3, "CLAUDE_CODE_ENTRYPOINT": "t3-code"}), ("claude_code", {**CLAUDE, **t3}),
                           ("claude_code", {**CLAUDE, "CLAUDE_CODE_ENTRYPOINT": "sdk-cli"}), ("claude_code", {"GROK_SESSION_ID": "made-up"}),
                           ("codex", {"CODEX_INTERNAL_ORIGINATOR_OVERRIDE": "T3", "T3CODE_CLI_PATH": "/made/up"}), ("codex", CLAUDE), ("other", CLAUDE)):
            for event in ("UserPromptSubmit", "PermissionRequest", "Stop"):
                self.hook(agent, event, env=env, prompt="Mend the fence", tool_name="Bash", tool_input={"command": "ls"})
        self.helper.none()

    def test_never_holds_a_session_up(self):
        big = "x" * (8 << 20)
        self.hook("claude_code", "UserPromptSubmit", prompt=big)
        self.assertEqual(len(self.helper.next()["sessions"][0]["title"]), 80)
        self.hook("claude_code", "PostToolUse", tool_name="Edit", tool_input={"new_string": big})
        usual = sorted(self.hook("claude_code", "PostToolUse", tool_name="Edit", tool_input={"new_string": "x"}) for _ in range(20))[10]
        # The helper hangs, is gone, and Onset was deleted.
        os.kill(self.helper.process.pid, 17)
        slow = max(self.hook("claude_code", "Stop", turn=str(n)) for n in range(150))
        os.kill(self.helper.process.pid, 19)
        self.helper.process.kill()
        self.helper.process.wait(5)
        gone = max(self.hook("claude_code", "Stop") for _ in range(5))
        os.remove(self.folder + "/hook")
        os.symlink("/made/up/Onset.app/Contents/Helpers/onset-helper", self.folder + "/hook")
        deleted = max(self.hook("claude_code", "Stop") for _ in range(5))
        print(f"      a hook takes {usual * 1000:.0f} ms, at most {slow * 1000:.0f} with a helper that hangs, {gone * 1000:.0f} without one, {deleted * 1000:.0f} without Onset")
        self.assertLess(max(slow, gone, deleted), 1)
        # The socket that the killed one left is no obstacle.
        os.remove(self.folder + "/hook")
        os.symlink(os.path.abspath(check.PROGRAM), self.folder + "/hook")
        self.helper = self.start()
        self.hook("claude_code", "UserPromptSubmit", prompt="Mend the fence")
        self.assertEqual(self.helper.next()["sessions"][0]["title"], "Mend the fence")

    def test_leaves_no_words_behind(self):
        self.hook("claude_code", "UserPromptSubmit", prompt="secret words")
        self.helper.next()
        self.assertEqual(sorted(os.listdir(self.folder)), ["hook", "socket"])
        self.assertEqual(os.stat(self.folder + "/socket").st_mode & 0o777, 0o600)
        self.assertEqual(self.helper.end(), (0, ""))

    def test_lives_on_after_bad_data(self):
        for bad in (b"", b"{", b"\xff", b"x" * (1 << 20)):
            with check.socket.socket(check.socket.AF_UNIX) as line:
                line.connect(self.folder + "/socket")
                try:
                    line.sendall(bad)
                except OSError:
                    pass
        # Somebody who says nothing holds nobody up for long.
        with check.socket.socket(check.socket.AF_UNIX) as line:
            line.connect(self.folder + "/socket")
            self.hook("claude_code", "UserPromptSubmit", prompt="Mend the fence")
            self.assertEqual(self.helper.next()["sessions"][0]["title"], "Mend the fence")

    def test_forgets_a_session_whose_window_is_gone(self):
        program = subprocess.Popen(["sleep", "60"])
        self.addCleanup(program.kill)
        self.hook("claude_code", "UserPromptSubmit", env={**CLAUDE, "CLAUDE_PID": str(program.pid)}, prompt="Mend the fence")
        self.assertEqual(len(self.helper.next()["sessions"]), 1)
        self.helper.none()
        program.kill()
        program.wait()
        self.assertEqual(self.helper.next(4)["sessions"], [])


if __name__ == "__main__":
    sys.exit(check.main(Agents))
