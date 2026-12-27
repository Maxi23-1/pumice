"""Talk to `pumice serve` over its HTTP bridge."""
import json, urllib.request, urllib.error

PORT, TOKEN = 4795, "dev"


def call(method, **params):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/rpc/{method}", json.dumps(params).encode(),
                                 {"authorization": f"Bearer {TOKEN}", "content-type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=900) as r:
            return json.loads(r.read() or "null")
    except urllib.error.HTTPError as e:
        raise RuntimeError(f"{method}: {e.read().decode()[:600]}") from None


def wait(started):
    """Follow a long method until its task ends, and give its result."""
    t = started.get("task") or started if isinstance(started, dict) else started
    if not (isinstance(t, dict) and "state" in t and "unit" in t):
        return t
    while t["state"] not in ("done", "succeeded", "failed", "cancelled"):
        t = call("tasks.wait", id=t["id"])
    if t["state"] in ("failed", "cancelled"):
        raise RuntimeError(f"task {t['state']}: {json.dumps(t)[:800]}")
    return t.get("result")
