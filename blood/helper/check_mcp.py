#!/usr/bin/env python3
"""Runs the built `onset-helper mcp` as another app does, against the built helper and the desk of the app.

  python3 blood/helper/check_mcp.py PROGRAM --desk DESK [names]

The app that calls is made up. Every test has a folder of its own, and nothing of the person at this Mac is read,
written or shown.
"""

import datetime
import json
import os
import queue
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import uuid

import check

MINUTE = 60_000
META = {"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": {"name": "new-client", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {}}


class Client:
    """An app with one connection to Buddy."""

    def __init__(self, test, name="claude-code"):
        self.lines, self.others, self.last = queue.Queue(), [], 0
        self.process = subprocess.Popen([test.folder + "/onset-helper", "mcp", test.folder], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.PIPE, env={"PATH": "/usr/bin:/bin", "HOME": test.folder, "INFLECT_HOME": test.folder})
        test.addCleanup(self.end)
        threading.Thread(target=self.read, daemon=True).start()
        if name:
            self.hello = self.ask("initialize", protocolVersion="2025-11-25", capabilities={}, clientInfo={"name": name, "version": "1"})["result"]
            self.tell({"method": "notifications/initialized"})

    def read(self):
        for line in self.process.stdout:
            self.lines.put(json.loads(line))

    def tell(self, message):
        self.process.stdin.write(message if isinstance(message, bytes) else json.dumps({"jsonrpc": "2.0", **message}).encode() + b"\n")
        self.process.stdin.flush()

    def send(self, method, **params):
        self.last += 1
        self.tell({"id": self.last, "method": method, "params": params})
        return self.last

    def answer(self, number, timeout=12):
        """The answer to this request. What comes before it is kept in `others`."""
        while True:
            line = self.lines.get(timeout=timeout)
            if line.get("id") == number:
                return line
            self.others.append(line)

    def ask(self, method, **params):
        return self.answer(self.send(method, **params))

    def call(self, tool, **input):
        return self.send("tools/call", name=tool, arguments=input)

    def result(self, number):
        result = self.answer(number)["result"]
        return result["content"][0]["text"], result

    def end(self):
        if self.process.poll() is None:
            self.process.stdin.close()
            self.code = self.process.wait(3)
            self.log = self.process.stderr.read()
            self.process.stdout.close()
            self.process.stderr.close()


class Guests(unittest.TestCase):
    def setUp(self):
        # Short, because the path of a socket has at most 103 bytes.
        self.folder = os.path.realpath(tempfile.mkdtemp(prefix="onset", dir="/tmp"))
        self.addCleanup(shutil.rmtree, self.folder)
        os.symlink(os.path.abspath(check.PROGRAM), self.folder + "/onset-helper")
        self.helper = check.Helper(f"onset.helper.test.{uuid.uuid4().hex}")
        self.addCleanup(lambda: self.helper.process.poll() is None and self.helper.end())
        self.desk = check.Desk(self, serves=True)
        self.desk.do("serve", self.folder)
        self.wait(lambda: os.path.exists(self.folder + "/socket"))
        self.client = Client(self)

    def wait(self, is_so):
        end = time.monotonic() + 8
        while not is_so():
            self.assertLess(time.monotonic(), end)
            time.sleep(0.01)

    def arrives(self):
        """The call reaches the desk, and the desk does what it says."""
        self.assertTrue(self.desk.hear("called")["calls"])
        return self.desk.do("calls")

    def asks(self, client=None, **input):
        number = (client or self.client).call("ask_user", **{"question": "Deploy now?", **input})
        self.arrives()
        self.desk.now += 1000
        self.desk.do("view")
        return number

    def test_desk_says_what_it_can(self):
        self.assertEqual((self.client.hello["protocolVersion"], self.client.hello["serverInfo"]["name"]), ("2025-11-25", "onset-buddy"))
        tools = {t["name"]: t for t in self.client.ask("tools/list")["result"]["tools"]}
        self.assertEqual(list(tools), ["tell_user", "ask_user", "get_day", "add_reminder"])
        for tool in tools.values():
            self.assertEqual((tool["inputSchema"]["type"], tool["inputSchema"]["additionalProperties"]), ("object", False))
        self.assertFalse(tools["add_reminder"]["annotations"]["readOnlyHint"])
        self.assertEqual(self.client.ask("ping")["result"], {})
        self.assertEqual(self.client.ask("resources/list")["error"]["code"], -32601)
        # Nonsense, a line that never ends and one that is far too long take nothing with them.
        for line in (b"{\n", b"\xff\xfe\n", b"\n", b'{"id":1}\n', b"x" * 300_000 + b"\n"):
            self.client.tell(line)
        self.assertEqual(self.client.ask("ping")["result"], {})
        began = time.monotonic()
        self.client.end()
        self.assertEqual((self.client.code, self.client.log), (0, b""))
        self.assertLess(time.monotonic() - began, 1)

    def test_desk_speaks_the_version_without_a_greeting(self):
        client = Client(self, name=None)
        found = client.ask("server/discover", _meta=META)["result"]
        self.assertEqual((found["resultType"], found["supportedVersions"]), ("complete", ["2026-07-28"]))
        self.assertEqual(client.ask("tools/list", _meta=META)["result"]["cacheScope"], "public")
        wrong = client.ask("tools/list", _meta={**META, "io.modelcontextprotocol/protocolVersion": "1900-01-01"})["error"]
        self.assertEqual((wrong["code"], wrong["data"]["supported"]), (-32022, ["2026-07-28"]))
        number = client.send("tools/call", name="ask_user", arguments={"question": "Go?"}, _meta={**META, "progressToken": "p"})
        self.arrives()
        self.assertEqual(self.desk.alert["what"], "From new-client")
        # It hears that somebody still works on it.
        time.sleep(10.5)
        self.desk.now += 1000
        self.desk.do("send", "Go", self.desk.card["draft"]["number"])
        text, result = client.result(number)
        self.assertEqual((text, result["resultType"]), ("The user answered: Go", "complete"))
        self.assertEqual([(o["method"], o["params"]["progressToken"], o["params"]["progress"]) for o in client.others], [("notifications/progress", "p", 1)])

    def test_desk_shows_a_card(self):
        number = self.client.call("tell_user", title="The build is done", text="All tests passed.", link="https://example.com/run/7")
        self.arrives()
        text, result = self.client.result(number)
        self.assertEqual((result["isError"], "card" in text), (False, True))
        self.assertEqual({k: self.desk.alert[k] for k in ("mark", "title", "what", "line", "button", "step")}, {
            "mark": "App", "title": "The build is done", "what": "From claude-code", "line": "All tests passed.", "button": "Open example.com",
            "step": {"OpenPage": {"address": "https://example.com/run/7"}}})
        number = self.client.call("tell_user", title="x", link="file:///etc/passwd")
        self.arrives()
        text, result = self.client.result(number)
        self.assertTrue(result["isError"] and "https" in text)

    def test_desk_gives_back_a_click_and_what_is_typed(self):
        for options, answer in ((["Yes", "Not today"], "Not today"), ([], "Only „staging“\nplease")):
            number = self.asks(options=options)
            draft = self.desk.card["draft"]
            self.assertEqual((draft["question"], draft["options"], draft["at_once"]), ("Deploy now?", options, True))
            # Another call goes through while this one waits.
            self.assertEqual(self.client.ask("ping")["result"], {})
            self.desk.do("send", answer, draft["number"])
            text, result = self.client.result(number)
            self.assertEqual((text, result["structuredContent"]), (f"The user answered: {answer}", {"answered": True, "answer": answer}))
            self.assertIsNone(self.desk.alert)

    def test_desk_gives_back_what_is_said_and_asks_nobody_else(self):
        number = self.asks(options=["Yes", "No"])
        self.desk.do("talk")
        self.desk.do("say", "Ask me again after lunch")
        self.assertEqual(self.client.result(number)[1]["structuredContent"]["answer"], "Ask me again after lunch")
        self.assertEqual((self.desk.alert["title"], self.desk.view["ask"]), ("Told claude-code", None))

    def test_desk_says_when_there_is_no_answer(self):
        number = self.asks()
        self.desk.now += 5 * MINUTE
        self.desk.do("view")
        text, result = self.client.result(number)
        self.assertEqual((result["structuredContent"], result["isError"]), ({"answered": False}, False))
        self.assertIn("neither a yes nor a no", text)

    def test_desk_forgets_who_no_longer_waits(self):
        number = self.asks()
        self.client.tell({"method": "notifications/cancelled", "params": {"requestId": number}})
        self.desk.hear("hung_up")
        self.assertIsNone(self.desk.alert)
        self.assertEqual(self.client.ask("ping")["result"], {})
        self.assertEqual(self.client.others, [])
        # The same when the app is gone.
        self.asks()
        self.client.process.kill()
        self.desk.hear("hung_up")
        self.assertIsNone(self.desk.alert)
        self.client.process.wait()
        for pipe in (self.client.process.stdin, self.client.process.stdout, self.client.process.stderr):
            pipe.close()

    def test_desk_keeps_to_its_limits(self):
        first = self.asks()
        second = self.client.call("ask_user", question="And this?")
        self.arrives()
        self.assertIn("still open", self.client.result(second)[0])
        # Another terminal with the same app may ask too.
        other = Client(self)
        third = self.asks(other, question="Which one?")
        for i in range(8):
            number = self.client.call("tell_user", title=f"Card {i}")
            self.arrives()
            self.assertFalse(self.client.result(number)[1]["isError"])
        number = self.client.call("tell_user", title="One more")
        self.arrives()
        self.assertIn("10 cards in a minute", self.client.result(number)[0])
        self.desk.do("send", "Yes", self.desk.card["draft"]["number"])
        self.assertEqual(self.client.result(first)[1]["structuredContent"]["answer"], "Yes")
        self.assertTrue(other.lines.empty() and third)

    def test_desk_keeps_the_day_until_it_is_allowed(self):
        self.desk.choice["calendar"] = True
        start = self.desk.now + 60 * MINUTE
        self.desk.do("event", "Lunch with a made-up friend", start)
        number = self.client.call("get_day", days=1)
        self.arrives()
        text, result = self.client.result(number)
        self.assertTrue(result["isError"] and "Let them see your day" in text and "Lunch" not in text)
        self.desk.choice["serves_day"] = True
        self.desk.do("view")
        number = self.client.call("get_day")
        self.arrives()
        day = json.loads(self.client.result(number)[0])
        at = datetime.datetime.fromtimestamp(start / 1000, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M")
        self.assertEqual([(i["kind"], i["title"], i["start"]) for i in day["items"]], [("event", "Lunch with a made-up friend", at)])
        self.assertEqual(day["not_shared"], ["reminders"])

    def test_desk_adds_a_reminder(self):
        when = datetime.datetime.fromtimestamp(self.desk.now / 1000 + 3600, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M")
        number = self.client.call("add_reminder", title="Call Anna", when=when)
        add = self.arrives()["add"]
        self.assertEqual([a["title"] for a in add], ["Call Anna"])
        self.desk.do("added", "r1", add[0]["number"])
        self.assertIn("Added “Call Anna”", self.client.result(number)[0])
        self.assertEqual((self.desk.alert["mark"], self.desk.alert["step"]), ("Reminder", {"Unmake": {"id": "r1"}}))
        number = self.client.call("add_reminder", title="Call Anna", when="yesterday")
        self.assertEqual(self.arrives()["add"], [])
        self.assertTrue(self.client.result(number)[1]["isError"])

    def test_desk_ends_everything_with_the_switch(self):
        number = self.asks()
        self.desk.do("serve", "")
        text, result = self.client.result(number)
        self.assertTrue(result["isError"] and "turned off" in text)
        self.wait(lambda: not os.path.exists(self.folder + "/socket"))
        text, result = self.client.result(self.client.call("tell_user", title="x"))
        self.assertTrue(result["isError"] and "Onset is not running" in text)
        # And on again, for the same client.
        self.desk.do("serve", self.folder)
        self.wait(lambda: os.path.exists(self.folder + "/socket"))
        number = self.client.call("tell_user", title="Back")
        self.arrives()
        self.assertFalse(self.client.result(number)[1]["isError"])

    def test_desk_is_gone(self):
        number = self.asks()
        self.helper.process.kill()
        self.helper.end()
        text, result = self.client.result(number)
        self.assertTrue(result["isError"] and "did not answer" in text)
        # The socket is still there, and nobody at it.
        self.assertTrue(os.path.exists(self.folder + "/socket"))
        for _ in range(2):
            text, result = self.client.result(self.client.call("tell_user", title="x"))
            self.assertTrue(result["isError"] and "Onset is not running" in text)
            shutil.move(self.folder + "/socket", self.folder + "/before") if os.path.exists(self.folder + "/socket") else None

    def test_desk_has_a_door_for_this_user_alone(self):
        self.assertEqual(stat.S_IMODE(os.stat(self.folder + "/socket").st_mode), 0o600)
        lines = []
        # Those who say nothing, or too much, are sent away, and nobody else waits for them.
        for text in [b""] * 40 + [b"x" * 200_000, b"{}\n", b"\xff\n"]:
            line = socket.socket(socket.AF_UNIX)
            line.connect(self.folder + "/socket")
            line.settimeout(8)
            try:
                line.sendall(text)
            except OSError:
                pass
            lines.append(line)
        for line in lines:
            try:
                while line.recv(4096):
                    pass
            except ConnectionResetError:
                pass
            line.close()
        number = self.client.call("tell_user", title="Still there")
        self.arrives()
        self.assertFalse(self.client.result(number)[1]["isError"])


if __name__ == "__main__":
    sys.exit(check.main(Guests))
