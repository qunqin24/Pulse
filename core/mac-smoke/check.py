"""Exercise the binary boundary with a test-only Swift host and fake CLIs."""
import json
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

core = Path(sys.argv[1]).resolve() / "pulse-core"
scratch = tempfile.TemporaryDirectory()
home = Path(scratch.name).resolve()


def fixture(path, text):
    file = home / path
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(text)
    return file


def tool(name, script):
    fixture(name, """#!/bin/sh
set -eu
test -z "${HTTP_PROXY:-}${https_proxy:-}"
echo private-example >&2
""" + script).chmod(0o700)


fixture(".claude/.credentials.json", '{"claudeAiOauth":{"accessToken":"private-example"}}')
fixture(".config/manicode/credentials.json", '{"authToken":"private-example"}')
tool("codex", """
test "$*" = "-c features.plugins=false app-server"
read -r line
echo '{"id":1,"result":{}}'
read -r line
read -r line
echo '{"id":2,"result":{"rateLimits":{"credits":{"balance":"12.30"},"primary":{"usedPercent":14,"windowDurationMins":300}}}}'
""")
tool("kiro-cli", """
test "$*" = "acp --agent-engine v3 --auth-method cli"
read -r line
echo '{"id":1,"result":{}}'
read -r line
echo '{"id":2,"result":'$(cat Tests/PulseTests/Fixtures/kiro-pro-plus-usage.json)'}'
""")
tool("agy", """
test "$(command -v open)" = "$PWD/open"
if [ "$1" = "--version" ]; then echo 1.3.5; exit 0; fi
test "$*" = "--log-file /dev/null -p /usage --output-format json"
cat "$HOME/usage.json"
""")
fixture("usage.json", Path("Tests/PulseTests/Fixtures/antigravity-cli-usage.json").read_text())


def check(provider, enabled=True, mode="", route=""):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin", "TMPDIR": str(home),
           "HTTP_PROXY": "invalid", "https_proxy": "invalid", "TEST_PROVIDER": provider if enabled else "",
           "TEST_MODE": mode}
    run = subprocess.run([core, "smoke", provider + route], env=env, capture_output=True, timeout=30)
    assert b"private-example" not in run.stdout + run.stderr, provider
    if not enabled:
        assert run.returncode == 2 and run.stderr == b"smoke: disabled\n" and not run.stdout, (run.returncode, run.stderr)
        return
    if mode in ("proxy", "unsupportedRoute"):
        assert run.returncode == 2 and run.stderr == f"smoke: {mode}\n".encode() and not run.stdout
        return
    if mode == "refused":
        assert run.returncode == 1 and json.loads(run.stdout)["state"]["reason"] == "apiKeyRefused"
        return
    if run.returncode:
        raise SystemExit(f"Probe failed for {provider} (exit {run.returncode})")
    report = json.loads(run.stdout)
    assert report["state"] == {"case": "live"} and report["provider"] == provider
    assert report["liveRead"] and report["route"]
    if provider == "deepSeek":
        assert report["balance"] == 42.3
    if provider == "codebuff":
        assert len(report["windows"]) == 2
    if provider == "codex":
        assert report["balance"] == 12.3
        assert report["windows"][0]["usedFraction"] == 0.14
        assert report["route"] == ("endpoint" if mode == "endpoint" else "appServer")


check("claudeCode", False)
check("claudeCode", mode="unsupportedRoute")
check("deepSeek", mode="proxy")
check("kimiCode", mode="refused")
fixture(".codex/auth.json", '{"tokens":{"access_token":"private-example","account_id":"synthetic"}}')
check("codex", mode="endpoint", route=":endpoint")
desktop = core.parent / "pulse-desktop"
desktop.write_text("""#!/bin/sh
case "$2" in
  antigravity) cat Tests/PulseTests/Fixtures/antigravity-quota.json ;;
  claudeCode) cat Tests/PulseTests/Fixtures/claude-usage-product-share.json ;;
esac
""")
desktop.chmod(0o700)
for name in ("claudeCode", "antigravity"):
    check(name, route=":desktopApp")
for name in ("claudeCode", "codex", "kiro", "antigravity", "openCodeGo", "codebuff", "deepSeek", "kimiCode",
             "elevenLabs", "synthetic", "venice", "zed", "ollamaCloud"):
    check(name)

# Once the stub gets initialize the worker has both the signal handler and
# child in place. Its cancellation must also close the child's pipes.
tool("kiro-cli", """
read -r line
kill -INT "$PPID"
exec /bin/sleep 5
""")
run = subprocess.run([core, "smoke", "kiro"], env={"HOME": str(home), "PATH": "/usr/bin:/bin",
                     "TEST_PROVIDER": "kiro"}, capture_output=True, timeout=10)
assert run.returncode == 128 + signal.SIGINT and not run.stdout
print("13 providers passed, including desktop and both Codex routes. Disabled, unsupported, invalid proxy, 401 and interrupt checks passed.")
