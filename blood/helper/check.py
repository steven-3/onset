#!/usr/bin/env python3
"""Runs the built `onset-helper` against a made-up T3 Code server on this Mac.

  python3 blood/helper/check.py PROGRAM [unittest options]

The server answers as T3 Code 0.1.19 does (see docs/HELPER.md). Each test has a server, a helper and
a Keychain item of its own.
"""

import base64
import hashlib
import json
import queue
import socket
import struct
import subprocess
import sys
import threading
import time
import unittest
import urllib.error
import urllib.parse
import urllib.request
import uuid
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PROGRAM = ""
# Short, but long enough for a busy Mac.
LIMITS = {"shortest_turn_ms": 1000, "ended_for_ms": 300, "waits_for_ms": 300, "gather_ms": 200, "summary_items": 3,
          "heartbeat_ms": 1000, "heartbeat_late_ms": 1500, "answer_ms": 4000, "first_pause_ms": 100,
          "longest_pause_ms": 400, "steady_ms": 1000, "gone_for_ms": 1200, "too_old_pause_ms": 500, "sign_in_ms": 15000,
          "allowed_within_ms": 300, "failed_for_ms": 600, "late_ms": 100, "alive_ms": 800}
STREAMS = ("thread.run_settled", "thread.needs_input", "thread.input_resolved")
NOW = "2026-12-27T12:00:10.000Z"


class T3:
    """A T3 Code server with made-up threads."""

    def __init__(self, port=0):
        self.tokens, self.revoked, self.asked, self.events = set(), [], [], []
        self.threads, self.questions, self.streams = {}, {}, []
        self.lock = threading.RLock()
        self.epoch, self.too_old, self.garbage, self.codes = "a", False, False, {}
        self.start(port)

    def start(self, port=0):
        t3 = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def do_GET(self):
                t3.get(self)

            def do_POST(self):
                t3.post(self, self.rfile.read(int(self.headers["content-length"])))

        class Quiet(ThreadingHTTPServer):
            daemon_threads = True

            def handle_error(self, *_):
                pass

        self.http = Quiet(("127.0.0.1", port), Handler)
        self.port = self.http.server_address[1]
        self.url = f"http://127.0.0.1:{self.port}"
        threading.Thread(target=self.http.serve_forever, args=(0.05,), daemon=True).start()

    def stop(self):
        self.http.shutdown()
        self.http.server_close()
        self.drop()

    def answer(self, h, status, body, kind="application/json"):
        body = body if isinstance(body, bytes) else json.dumps(body).encode()
        h.send_response(status)
        h.send_header("content-type", kind)
        h.send_header("content-length", str(len(body)))
        h.end_headers()
        h.wfile.write(body)

    def get(self, h):
        if h.path == "/.well-known/oauth-authorization-server":
            return self.answer(h, 200, {"issuer": self.url, "authorization_endpoint": f"{self.url}/oauth/mcp/authorize",
                                        "token_endpoint": f"{self.url}/oauth/mcp/token",
                                        "registration_endpoint": f"{self.url}/oauth/mcp/register",
                                        "code_challenge_methods_supported": ["S256"]})
        self.answer(h, 404, {})

    def post(self, h, body):
        if h.path == "/oauth/mcp/register":
            return self.answer(h, 200, {"client_id": "client", "redirect_uris": json.loads(body)["redirect_uris"]})
        if h.path in ("/oauth/mcp/token", "/oauth/mcp/revoke"):
            form = dict(urllib.parse.parse_qsl(body.decode()))
            if h.path.endswith("revoke"):
                self.revoked.append(form["token"])
                self.tokens.discard(form["token"])
                return self.answer(h, 200, b"")
            challenge = base64.urlsafe_b64encode(hashlib.sha256(form["code_verifier"].encode()).digest()).rstrip(b"=")
            page = self.codes.pop(form["code"], None)
            if not page or page["code_challenge"] != challenge.decode() or page["redirect_uri"] != form["redirect_uri"]:
                return self.answer(h, 400, {"error": "invalid_grant"})
            token = f"secret-{uuid.uuid4().hex}"
            self.tokens.add(token)
            return self.answer(h, 200, {"access_token": token, "token_type": "Bearer", "expires_in": 2592000})
        if self.too_old:
            return self.answer(h, 400, {"jsonrpc": "2.0", "id": 1, "error": {"code": -32022}})
        if h.headers["authorization"].removeprefix("Bearer ") not in self.tokens:
            return self.answer(h, 401, {"error": "invalid_mcp_credential"})
        message = json.loads(body)
        params = message["params"]
        assert h.headers["mcp-name"] == params["name"] and h.headers["mcp-method"] == message["method"]
        if message["method"] == "events/stream":
            return self.stream(h, params)
        with self.lock:
            self.asked.append((params["name"], params["arguments"]))
            found = self.tool(params["name"], params["arguments"])
        if self.garbage:
            return self.answer(h, 200, b"<html>Not today</html>", "text/html")
        result = {"isError": True, "content": []} if found is None else {"isError": False, "structuredContent": found}
        self.answer(h, 200, {"jsonrpc": "2.0", "id": 1, "result": result})

    def tool(self, name, args):
        if name == "t3_environment_read":
            return {"environmentId": "env", "label": "Test\u202e Mac", "serverVersion": "0"}
        if name == "t3_project_list":
            return {"projects": [{"id": "p", "title": "Garden"}], "nextCursor": None}
        if name == "t3_thread_list":
            busy = [t for t in self.threads.values() if t["status"] in args["statuses"]]
            return {"threads": [{**t, "waitingForInput": t["pendingRequestCount"] > 0} for t in busy], "nextCursor": None}
        thread = self.threads.get(args["threadId"])
        if name == "t3_thread_read" and thread:
            run = {"runId": thread["latestRunId"], "startedAt": thread["startedAt"], "completedAt": NOW}
            return {"thread": thread, "recentRuns": [run], "items": thread["items"]}
        if name == "t3_pending_request" and thread:
            asked = self.questions.get(args["threadId"])
            if args["action"] == "list":
                return {"requestIds": ["q"] if asked else []}
            return {"requestId": "q", "questions": [{"id": "q0", "question": asked}]} if asked else None
        return None

    def stream(self, h, params):
        inbox = queue.Queue()
        with self.lock:
            cursor = params["cursor"]
            here = cursor is not None and cursor.startswith(self.epoch + ".")
            start = len(self.events) if cursor is None else int(cursor.split(".")[1]) if here else 0
            inbox.put(self.message("active", cursor=f"{self.epoch}.{start}", truncated=cursor is not None and not here))
            for i, event in enumerate(self.events[start:], start):
                if event["type"] == params["name"]:
                    inbox.put(self.message("event", cursor=f"{self.epoch}.{i + 1}", data=event))
            self.streams.append((params["name"], inbox))
        h.send_response(200)
        h.send_header("content-type", "text/event-stream")
        h.send_header("transfer-encoding", "chunked")
        h.end_headers()
        while True:
            try:
                item = inbox.get(timeout=params["heartbeatMs"] / 1000)
            except queue.Empty:
                item = self.message("heartbeat", cursor=f"{self.epoch}.{len(self.events)}")
            if item is None:
                h.close_connection = True
                return
            if item == "silence":
                time.sleep(6)
                return
            h.wfile.write(b"%x\r\n%s\r\n" % (len(item), item))
            h.wfile.flush()

    @staticmethod
    def message(kind, **params):
        return f"data: {json.dumps({'jsonrpc': '2.0', 'method': f'notifications/events/{kind}', 'params': params})}\n\n".encode()

    def send(self, item, name=None):
        with self.lock:
            for kind, inbox in self.streams:
                if name in (None, kind):
                    inbox.put(item)

    def drop(self):
        with self.lock:
            self.send(None)
            self.streams = []

    def happen(self, thread, stream, **data):
        with self.lock:
            event = {"id": uuid.uuid4().hex, "type": stream, "occurredAt": NOW, "projectId": "p", "threadId": thread,
                     "isSubagentChild": False, **data}
            self.events.append(event)
            self.send(self.message("event", cursor=f"{self.epoch}.{len(self.events)}", data=event), stream)

    def thread(self, name, status, text="", kind="assistant_message", **more):
        with self.lock:
            self.threads[name] = {
                "threadId": name, "title": f"Title of {name}", "projectId": "p", "status": status, "latestRunId": f"run-{name}",
                "link": f"https://app.t3.codes/threads/env/{name}", "relationshipToParent": None, "pendingRequestCount": 0,
                "pendingBackgroundTasks": [], "startedAt": "2026-12-27T12:00:00.000Z", "updatedAt": NOW,
                "items": [{"type": kind, "status": "waiting" if kind == "approval_request" else "completed", "text": text}], **more}

    def end(self, name, status="completed", text="Done.", event=None, **more):
        self.thread(name, status, text, "error" if status == "failed" else "assistant_message", **more)
        self.happen(name, STREAMS[0], runId=f"run-{name}", outcome=status, **(event or {}))

    def ask(self, name, question=None, approve="", **more):
        with self.lock:
            self.thread(name, "running", approve, "approval_request", pendingRequestCount=1, **more)
            self.questions[name] = question
            self.happen(name, STREAMS[1], requestId="q", kind="user_input" if question else "approval")

    def reply(self, name):
        with self.lock:
            self.thread(name, "running")
            self.questions.pop(name, None)
            self.happen(name, STREAMS[2], requestId="q", kind="user_input", resolution="resolved")


class Helper:
    def __init__(self, keychain):
        self.process = subprocess.Popen([PROGRAM, "--keychain", keychain, "--limits", json.dumps(LIMITS)],
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.frames, self.all = queue.Queue(), []
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        while head := self.process.stdout.read(4):
            frame = json.loads(self.process.stdout.read(struct.unpack("<I", head)[0]))
            self.all.append(frame)
            self.frames.put(frame)

    def send(self, frame):
        body = frame if isinstance(frame, bytes) else json.dumps(frame).encode()
        self.process.stdin.write(struct.pack("<I", len(body)) + body)
        self.process.stdin.flush()

    def next(self, timeout=12):
        return self.frames.get(timeout=timeout)

    def none(self, seconds=1.2):
        try:
            raise AssertionError(f"unexpected {self.frames.get(timeout=seconds)}")
        except queue.Empty:
            pass

    def end(self):
        """Closes the pipe, as the end of the app does. Returns the exit code and what went to the log."""
        if not self.process.stdin.closed:
            self.process.stdin.close()
        code = self.process.wait(5)
        log = self.process.stderr.read().decode()
        self.process.stdout.close()
        self.process.stderr.close()
        return code, log


def visit(url):
    try:
        with urllib.request.urlopen(url, timeout=5) as answer:
            return answer.status, answer.read().decode()
    except urllib.error.HTTPError as error:
        with error:
            return error.code, ""


class Check(unittest.TestCase):
    def setUp(self):
        self.keychain = f"onset.helper.test.{uuid.uuid4().hex}"
        self.addCleanup(subprocess.run, ["security", "delete-generic-password", "-s", self.keychain], capture_output=True)
        self.t3 = self.server()
        self.helper = self.start()

    def server(self):
        t3 = T3()
        self.addCleanup(lambda: t3.stop())
        return t3

    def start(self):
        helper = Helper(self.keychain)

        def end():
            if helper.process.poll() is None:
                helper.end()
        self.addCleanup(end)
        return helper

    def expect(self, event, helper=None, **fields):
        frame = (helper or self.helper).next()
        self.assertEqual(frame["event"], event, frame)
        for name, value in fields.items():
            self.assertEqual(frame[name], value, frame)
        return frame

    def page(self, t3):
        self.helper.send({"do": "connect", "server": t3.url + "/mcp"})
        url = self.expect("sign_in", server=t3.url)["url"]
        page = dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(url).query))
        self.assertTrue(url.startswith(f"{t3.url}/oauth/mcp/authorize?"))
        self.assertEqual((page["scope"], page["code_challenge_method"], page["resource"]), ("orchestration:read", "S256", t3.url + "/mcp"))
        return page

    def back(self, t3, page, **change):
        code = uuid.uuid4().hex
        t3.codes[code] = page
        return visit(page["redirect_uri"] + "?" + urllib.parse.urlencode({"code": code, "state": page["state"], "iss": t3.url, **change}))

    def connect(self, t3=None):
        t3 = t3 or self.t3
        self.assertEqual(self.back(t3, self.page(t3))[0], 200)
        self.expect("connected", server=t3.url, name="Test Mac")

    def test_signs_in_keeps_it_and_forgets_it(self):
        page = self.page(self.t3)
        port = urllib.parse.urlsplit(page["redirect_uri"]).port
        # Others may knock at the open port.
        self.assertEqual(visit(f"http://127.0.0.1:{port}/favicon.ico")[0], 404)
        self.assertEqual(self.back(self.t3, page, state="guessed")[0], 404)
        self.assertEqual(self.back(self.t3, page, iss="https://example.com")[0], 404)
        status, text = self.back(self.t3, page)
        self.assertEqual(status, 200)
        self.assertIn("You can close this page", text)
        self.expect("connected")
        first = self.t3.tokens.copy()

        # Signing in again replaces the sign-in and leaves none behind.
        self.connect()
        self.assertEqual(set(self.t3.revoked), first)
        self.assertEqual(len(self.t3.tokens), 1)

        # Saying no to a new one keeps the old one.
        page = self.page(self.t3)
        visit(f"{page['redirect_uri']}?error=access_denied&state={page['state']}")
        self.expect("refused", why="denied")
        self.expect("connected")
        self.assertEqual(len(self.t3.tokens), 1)

        # The next start needs nobody.
        code, log = self.helper.end()
        self.assertEqual((code, log), (0, ""))
        old, self.helper = self.helper, self.start()
        self.expect("connected", name="Test Mac")
        self.helper.send({"do": "state"})
        self.expect("state", servers=[{"server": self.t3.url, "name": "Test Mac", "state": "connected"}], waiting=[])

        self.helper.send({"do": "disconnect", "server": self.t3.url})
        self.expect("disconnected", server=self.t3.url, revoked=True)
        self.assertEqual(self.t3.tokens, set())
        self.t3.end("a")
        self.helper.none()
        self.assertNotEqual(subprocess.run(["security", "find-generic-password", "-s", self.keychain], capture_output=True).returncode, 0)
        self.assertNotIn("secret-", json.dumps(old.all + self.helper.all) + self.helper.end()[1])

    def test_refuses_what_is_not_safe_or_not_there(self):
        for address, why in (("http://192.0.2.1:3773", "bad_address"), ("words", "bad_address"), ("http://127.0.0.1:1", "not_found")):
            self.helper.send({"do": "connect", "server": address})
            self.expect("refused", why=why)
        for frame in (b"{", b"[]", b'{"do":"launch"}', b"\xff"):
            self.helper.send(frame)
            self.expect("refused", why="bad_command")
        page = self.page(self.t3)
        self.assertEqual(visit(f"{page['redirect_uri']}?error=access_denied&state={page['state']}")[0], 200)
        self.expect("refused", server=self.t3.url, why="denied")
        self.helper.send({"do": "state"})
        self.expect("state", servers=[])

    def test_tells_what_ended_and_what_waits(self):
        self.connect()
        self.t3.end("gate", text="Painted **red**.\n\nAnything else?\u202e")
        item = self.expect("finished")["item"]
        self.assertEqual({k: item[k] for k in ("source", "server", "place", "title", "line", "state", "time", "link")}, {
            "source": "t3_code", "server": self.t3.url, "place": "Garden", "title": "Title of gate",
            "line": "Painted **red**. Anything else?", "state": "finished", "time": 1798372810000,
            "link": "https://app.t3.codes/threads/env/gate"})
        self.t3.end("fence", "failed", "x" * 5000, link="https://example.com/threads/env/fence")
        item = self.expect("failed")["item"]
        self.assertEqual((len(item["line"]), item["link"]), (200, None))
        self.t3.ask("shed", question="Red or blue?")
        item = self.expect("waiting")["item"]
        self.assertEqual((item["line"], item["state"]), ("Red or blue?", "waiting"))
        self.t3.reply("shed")
        self.expect("no_longer_waiting", ids=[item["id"]])
        self.t3.ask("pond", approve="rm -rf build")
        pond = self.expect("waiting")["item"]
        self.assertEqual(pond["line"], "rm -rf build")
        # The user stopped the turn that asked.
        self.t3.end("pond", "interrupted")
        self.expect("no_longer_waiting", ids=[pond["id"]])
        self.helper.none()

    def test_says_nothing_that_the_user_knows(self):
        self.connect()
        self.t3.end("short", startedAt="2026-12-27T12:00:09.500Z")
        self.t3.end("goes on", latestRunId="the next one")
        self.t3.end("waits for agents", pendingBackgroundTasks=[{"taskId": "1", "kind": "subagent"}])
        self.t3.end("put away", settled=True)
        self.t3.end("child", event={"isSubagentChild": True})
        self.t3.end("step", event={"workflowRunId": "w"})
        self.t3.ask("answered at once", question="Now?")
        self.t3.reply("answered at once")
        self.helper.none(2)
        # Reading the thread of an agent would mark its result as delivered.
        self.assertNotIn("child", [a.get("threadId") for _, a in self.t3.asked])

    def test_makes_one_summary_from_two_servers(self):
        other = self.server()
        self.connect()
        self.connect(other)
        for i in range(3):
            self.t3.end(f"a{i}")
        other.end("b", "failed")
        other.ask("c", question="Why?")
        frame = self.expect("summary", more=2)
        self.assertEqual(len(frame["items"]), 3)
        self.helper.none()

    def test_comes_back_and_misses_nothing(self):
        self.connect()
        self.t3.ask("shed", question="Red or blue?")
        shed = self.expect("waiting")["item"]
        # Cut for a moment: nobody hears of it, and what happened meanwhile is told.
        self.t3.drop()
        self.t3.end("gate")
        self.expect("finished")
        # Silent without an end, as after sleep.
        self.t3.send("silence")
        time.sleep(0.2)
        self.t3.end("fence")
        self.assertEqual(self.helper.next()["item"]["title"], "Title of fence")
        # Gone for longer. The server that comes back is a new one, where nothing waits any more.
        port = self.t3.port
        self.t3.stop()
        self.expect("unreachable", server=self.t3.url)
        self.t3.epoch, self.t3.events, self.t3.threads = "b", [], {}
        self.t3.start(port)
        self.helper.send({"do": "retry"})
        self.expect("connected")
        self.expect("no_longer_waiting", ids=[shed["id"]])
        self.t3.end("pond")
        self.expect("finished")

    def test_a_start_tells_what_waits_already(self):
        self.connect()
        self.helper.end()
        self.t3.ask("shed", question="Red or blue?")
        self.t3.ask("child", question="Of an agent?", relationshipToParent="subagent")
        self.t3.end("gate")
        self.helper = self.start()
        self.expect("connected")
        self.assertEqual(self.expect("waiting")["item"]["title"], "Title of shed")
        self.helper.none()

    def test_asks_for_a_new_sign_in_when_the_old_one_ended(self):
        self.connect()
        self.t3.ask("shed", question="Red or blue?")
        shed = self.expect("waiting")["item"]
        self.t3.tokens.clear()
        self.t3.send(self.t3.message("terminated", error={"code": -32024, "message": "Access revoked"}))
        self.expect("no_longer_waiting", ids=[shed["id"]])
        self.expect("sign_in_needed", server=self.t3.url)
        # Also after a new start, without asking the server.
        self.helper.end()
        self.helper = self.start()
        self.helper.send({"do": "state"})
        self.assertEqual(self.expect("state")["servers"][0]["state"], "sign_in_needed")
        self.connect()
        self.assertEqual(self.expect("waiting")["item"]["id"], shed["id"])
        # The same without a word from the stream: the next request is refused.
        self.t3.tokens.clear()
        self.t3.drop()
        self.expect("no_longer_waiting")
        self.expect("sign_in_needed")

    def test_lives_on_after_bad_data(self):
        self.connect()
        for bad in (b"data: {\n\n", b"data: \xff\xfe\n\n", b'data: {"method":"notifications/events/event","params":{"data":{"type":7}}}\n\n',
                    b"data: " + b"x" * (5 << 20) + b"\n\n"):
            self.t3.send(bad)
            time.sleep(0.5)
        self.t3.garbage = True
        self.t3.end("unreadable")
        self.helper.none()
        self.t3.garbage = False
        self.t3.end("gate")
        frames = [self.helper.next()]
        while frames[-1]["event"] == "connected":
            frames.append(self.helper.next())
        self.assertEqual(frames[-1]["item"]["title"], "Title of gate")
        self.assertIsNone(self.helper.process.poll())

    def test_says_when_t3_code_is_too_old(self):
        self.t3.too_old = True
        self.back(self.t3, self.page(self.t3))
        self.expect("too_old", server=self.t3.url)
        self.helper.none()
        self.t3.too_old = False
        self.expect("connected")


def main(tests=Check):
    global PROGRAM
    PROGRAM = sys.argv[1]
    names = [n for n in unittest.TestLoader().getTestCaseNames(tests) if not sys.argv[2:] or any(a in n for a in sys.argv[2:])]

    def one(name):
        result = unittest.TestResult()
        tests(name).run(result)
        return name, result.failures + result.errors

    failed = 0
    # Most of the time is waiting, so all of them run at once.
    with ThreadPoolExecutor(len(names) or 1) as pool:
        for name, problems in pool.map(one, names):
            print("FAIL " if problems else "ok   ", name)
            for _, text in problems:
                failed = 1
                print(text)
    return failed


if __name__ == "__main__":
    sys.exit(main())
