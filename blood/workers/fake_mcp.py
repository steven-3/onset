#!/usr/bin/env python3
"""A made-up program with tools (MCP over stdin and stdout), for the tests of blood/mcp.

  fake_mcp.py HOW [LOG]    new:    speaks 2026-07-28
                           old:    wants a greeting, and refuses what comes before it
                           silent: wants a greeting, and says nothing to what comes before it
                           ends:   ends at once
"""

import json
import os
import sys
import time

how = sys.argv[1]
log = sys.argv[2] if len(sys.argv) > 2 else ""


def note(line):
    if log:
        with open(log, "a") as file:
            file.write(line + "\n")


def say(message):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", **message}, ensure_ascii=False) + "\n")
    sys.stdout.flush()


TOOLS = [
    {"name": "search_flights", "description": "Finds flights.", "annotations": {"readOnlyHint": True},
     "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}}, "required": ["to"]}},
    {"name": "book", "description": "Books a flight.", "inputSchema": {"type": "object"}},
    {"name": "env", "description": "Says what it was told.", "annotations": {"readOnlyHint": True},
     "inputSchema": {"type": "object"}},
    {"name": "slow", "description": "Takes long.", "annotations": {"readOnlyHint": True}, "inputSchema": {"type": "object"}},
]


def call(at, params):
    name, given = params["name"], params["arguments"]
    if name == "slow":
        time.sleep(1.5)
    if name == "env":
        text = " ".join(sorted(os.environ)) + " key=" + os.environ.get("MADE_UP_KEY", "")
    else:
        text = name + " " + json.dumps(given, ensure_ascii=False)
    say({"id": at, "result": {"resultType": "complete", "content": [{"type": "text", "text": text}]}})


if how == "ends":
    sys.exit(1)
greeted = how == "new"
# Some print a word of their own first.
print("Server started", flush=True)
note("pid %d" % os.getpid())
for line in sys.stdin:
    message = json.loads(line)
    method, at = message.get("method", ""), message.get("id")
    note(method or "answer " + json.dumps(message))
    if method == "notifications/initialized":
        greeted = True
        # A server may ask whether anybody is there.
        say({"id": "are-you-there", "method": "ping"})
    elif at is None or not method:
        continue
    elif method == "initialize":
        if how == "new":
            say({"id": at, "error": {"code": -32601, "message": "No such method"}})
        else:
            say({"id": at, "result": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}})
    elif not greeted:
        if how == "old":
            say({"id": at, "error": {"code": -32602, "message": "Not initialized"}})
    elif how == "new" and "io.modelcontextprotocol/protocolVersion" not in message["params"].get("_meta", {}):
        say({"id": at, "error": {"code": -32602, "message": "No version"}})
    elif method == "server/discover":
        say({"id": at, "result": {"resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": {"tools": {}}}})
    elif method == "tools/list":
        say({"id": at, "result": {"resultType": "complete", "tools": TOOLS}})
    elif method == "tools/call":
        call(at, message["params"])
note("end")
