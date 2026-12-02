"""Arc lifecycle guidance and a narrow direct-push guard for Codex tools."""

import json
import shlex
import subprocess
import sys


def context(event, message):
    return {"hookSpecificOutput": {"hookEventName": event, "additionalContext": message}}


def direct_protected_push(command):
    try:
        lexer = shlex.shlex(command, posix=True, punctuation_chars=";&|")
        lexer.whitespace_split = True
        segment = []
        for word in [*lexer, ";"]:
            if set(word) <= set(";&|"):
                if is_protected_push(segment):
                    return True
                segment = []
            else:
                segment.append(word)
        return False
    except ValueError:
        return False


def is_protected_push(words):
    if len(words) < 3 or words[:2] != ["git", "push"]:
        return False
    for argument in words[2:]:
        destination = argument.lstrip("+").rsplit(":", 1)[-1]
        if destination in {"develop", "master", "refs/heads/develop", "refs/heads/master"}:
            return True
    return False


def main():
    payload = json.load(sys.stdin)
    event = payload.get("hook_event_name")
    if event == "SessionStart":
        return context(event, "Read AGENTS.md and docs/agent-automation.md. Linux is the product acceptance platform.")
    if event == "SubagentStart":
        return context(event, "Follow the assigned scope. Return findings and verification evidence to the parent.")
    if event == "PreToolUse":
        command = payload.get("tool_input", {}).get("command")
        if isinstance(command, str) and direct_protected_push(command):
            return {"hookSpecificOutput": {
                "hookEventName": event,
                "permissionDecision": "deny",
                "permissionDecisionReason": "Arc integrates changes through pull requests to protected branches.",
            }}
    if event == "PostToolUse":
        return context(event, "Exercise the changed behavior and check whether an independent specialist review applies.")
    if event == "Stop":
        try:
            result = subprocess.run(
                ["git", "diff", "--check", "HEAD"], cwd=payload.get("cwd"),
                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                timeout=2, check=False,
            )
        except (OSError, subprocess.TimeoutExpired):
            return {}
        if result.returncode == 2:
            return {"systemMessage": "Arc git diff --check reported whitespace errors. Check the diff before integrating."}
    return {}


if __name__ == "__main__":
    print(json.dumps(main()))
