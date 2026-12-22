#!/usr/bin/env python3
"""Check enabled readings, never printing a provider reply or a child error."""
import json
import os
import pathlib
import plistlib
import re
import signal
import stat
import subprocess
import sys
import tempfile
import threading
from datetime import datetime, timezone

root = pathlib.Path(__file__).resolve().parents[1]
app = root / "build.noindex/Pulse.app/Contents/MacOS/Pulse"
safe = re.compile(
    r"[A-Za-z0-9]+\[\d+\] (?:[A-Za-z]+ )?"
    r"(?:match windows=\d+ resets=\d+ balance=(?:reported|absent)"
    r"|unverified (?:swift=[a-zA-Z0-9]+ rust=[a-zA-Z0-9]+|separateLogin|unsupportedRoute)"
    r"|different (?:slot|route|count|quota|reset|balance)(?:,(?:slot|route|count|quota|reset|balance))*)"
)


def compare(route, env, scratch=None):
    env = {k: v for k, v in env.items() if k.upper() in {
        "PATH", "HOME", "TMPDIR", "USER", "LOGNAME", "LANG", "LC_ALL", "CODEX_HOME",
        "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"
    }}
    command = [str(app), "--rust-compare", route]
    if scratch:
        # No writes to CLI profiles, editor data, or login files. The child
        # receives a disposable work directory, including its lock files.
        policy = """(version 1)
        (allow default)
        (deny file-write*)
        (deny process-exec (literal "/usr/bin/open"))
        (allow file-write* (subpath (param "SCRATCH")) (literal "/dev/null"))
        """
        command = ["/usr/bin/sandbox-exec", "-D", "SCRATCH=" + str(scratch), "-p", policy] + command
    with subprocess.Popen(command, env=env, cwd=scratch or root, start_new_session=True,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
        try:
            output, _ = child.communicate(timeout=200)
        except (KeyboardInterrupt, subprocess.TimeoutExpired):
            os.killpg(child.pid, signal.SIGKILL)
            output, _ = child.communicate()
            print(route, "unverified timeout or interruption")
    lines = output.decode("utf-8", "replace").splitlines()
    valid = [line for line in lines if safe.fullmatch(line)]
    for line in valid:
        print(line)
    if not valid:
        print(route, "unverified no result")
    return bool(valid) and len(valid) == len(lines) and child.returncode == 0


def send_login(fifo, payload, stop):
    # Never create/truncate an auth file, even if a helper replaces the FIFO.
    while not stop.is_set():
        try:
            fd = os.open(fifo, os.O_WRONLY | os.O_NOFOLLOW)
            try:
                if not stat.S_ISFIFO(os.fstat(fd).st_mode):
                    return
                remaining = memoryview(payload)
                while remaining:
                    remaining = remaining[os.write(fd, remaining):]
            finally:
                os.close(fd)
        except OSError:
            return
        # Give the reader EOF before the next open.
        stop.wait(0.05)


def server():
    # Use a private FIFO instead of writing credentials to a file. The
    # app-server cannot rotate the real login: no refresh token is supplied.
    try:
        data = json.loads((pathlib.Path.home() / ".codex/auth.json").read_bytes())
        tokens = data["tokens"]
        transient = {"access_token": tokens["access_token"], "account_id": tokens["account_id"],
                     "id_token": tokens.get("id_token", ""), "refresh_token": ""}
        payload = json.dumps({"auth_mode": "chatgpt", "tokens": transient,
                              "last_refresh": datetime.now(timezone.utc).isoformat()}).encode()
    except (KeyError, TypeError, ValueError, OSError):
        print("codex-server unverified no file login")
        return False
    with tempfile.TemporaryDirectory(prefix="pulse-codex-", dir=scratch_root()) as tmp:
        folder = pathlib.Path(tmp).resolve()
        fifo = folder / "auth.json"
        os.mkfifo(fifo, 0o600)
        (folder / "config.toml").write_text(
            'cli_auth_credentials_store = "file"\n[analytics]\nenabled = false\n'
        )
        stop = threading.Event()

        threading.Thread(target=send_login, args=(fifo, payload, stop), daemon=True).start()
        env = dict(os.environ, CODEX_HOME=str(folder))
        env["TMPDIR"] = str(folder) + "/"
        try:
            return compare("codex-server", env, folder)
        finally:
            stop.set()


def scratch_root():
    base = pathlib.Path(tempfile.gettempdir()) / "opencode"
    return base if base.is_dir() and base.stat().st_uid == os.getuid() else None


def main():
    os.umask(0o077)
    if not app.is_file() or len(sys.argv) != 2:
        return 2
    if sys.argv[1] in ("enabled", "console"):
        return 0 if compare(sys.argv[1], os.environ) else 1
    prefs = pathlib.Path.home() / "Library/Preferences/io.github.qunqin24.Pulse.plist"
    try:
        enabled = plistlib.loads(prefs.read_bytes()).get("settings.enabledProviders", [])
        if not isinstance(enabled, list):
            return 2
    except (ValueError, OSError, plistlib.InvalidFileException):
        return 2
    if sys.argv[1] == "codex-server" and "codex" in enabled:
        return 0 if server() else 1
    if sys.argv[1] == "agy" and "antigravity" in enabled:
        with tempfile.TemporaryDirectory(prefix="pulse-agy-", dir=scratch_root()) as tmp:
            folder = pathlib.Path(tmp).resolve()
            (folder / "open").symlink_to("/usr/bin/true")
            env = dict(os.environ, TMPDIR=str(folder) + "/", PATH=str(folder) + ":" + os.environ["PATH"])
            return 0 if compare("agy", env, folder) else 1
    return 2


if __name__ == "__main__":
    sys.exit(main())
