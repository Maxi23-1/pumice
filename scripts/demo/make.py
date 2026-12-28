"""Make the pictures of the README again: `python scripts/demo/make.py` (see README.md next to this file)."""
import argparse, os, shutil, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import bots, rpc, seed  # noqa: E402
from rpc import call, wait  # noqa: E402

SERVER = "friends-of-the-valley"
FRIENDS = [("Rowan", "morning! who is up for the mill?"), ("Juniper", "me, bringing wheat"), ("Bramble", "the cows got out again"),
           ("Sorrel", "on my way with fences"), ("Linden", "saved you some bread")]


def reachable(url):
    try:
        urllib.request.urlopen(url, timeout=3)
        return True
    except urllib.error.HTTPError:
        return True
    except OSError:
        return False


def until(test, what, seconds=60):
    for _ in range(seconds * 4):
        if test():
            return
        time.sleep(0.25)
    sys.exit(f"{what} did not come up")


def open_server():
    """A real Paper server with a few made-up friends on it. Downloads Java and Paper the first time."""
    if not any(s["id"] == SERVER for s in call("hosting.list")):
        wait(call("hosting.create", name="Friends of the valley", software="paper", mcVersion="1.21.1", memoryMb=1536, acceptEula=True))
    # The friends have no Microsoft account, so this server does not ask for one.
    call("hosting.setProperties", server=SERVER, values={"online-mode": "false", "enforce-secure-profile": "false"})
    wait(call("hosting.start", server=SERVER))
    port = call("hosting.get", server=SERVER)["port"]

    def console(*lines):
        for line in lines:
            call("hosting.command", server=SERVER, line=line)
            time.sleep(1)

    console(*[f"whitelist add {n}" for n, _ in FRIENDS], "op Rowan", "time set day", "gamerule playersSleepingPercentage 50")
    friends = []
    for name, line in FRIENDS:
        friends.append(bots.Friend(name, port, line, delay=2))
        friends[-1].start()
        friends[-1].joined.wait(30)
        time.sleep(3)
    console("say The bridge to the mill is finished!", "save-all", "list")
    return friends


def alone(home):
    """Without the folders of other launchers: Pumice would take item pictures of Mojang from them."""
    empty = str(home / "nothing")
    return dict(os.environ, **({"APPDATA": empty} if os.name == "nt" else {"HOME": empty}))


def main():
    exe = ".exe" if os.name == "nt" else ""
    p = argparse.ArgumentParser()
    p.add_argument("--exe", default=str(ROOT / f"target/release/pumice{exe}"), help="the pumice command line program")
    p.add_argument("--home", default=str(Path(tempfile.gettempdir()) / "pumice-demo"), help="data folder of the demo, wiped before seeding")
    p.add_argument("--ui", default="http://localhost:5183", help="the interface; vite is started when nothing answers there")
    p.add_argument("--playwright", default=os.environ.get("PLAYWRIGHT_HOME", ""), help="folder with node_modules/playwright-core")
    p.add_argument("--only", default="", help="pictures to take, comma separated")
    p.add_argument("--keep", action="store_true", help="use the demo data that is already there")
    p.add_argument("--png", default="", help="also keep the full-size PNG files in this folder")
    a = p.parse_args()
    home, only = Path(a.home), [x for x in a.only.split(",") if x]
    if not a.keep and home.exists():
        if any(home.iterdir()) and not (home / "demo-ids.json").exists():
            sys.exit(f"{home} is not empty and not a demo folder; not touching it")
        shutil.rmtree(home)
    home.mkdir(parents=True, exist_ok=True)
    started, friends = [], []
    try:
        if not reachable(a.ui):
            npx = shutil.which("npx")
            started.append(subprocess.Popen([npx, "vite", "--port", a.ui.rsplit(":", 1)[1], "--strictPort"], cwd=ROOT / "apps/desktop"))
            until(lambda: reachable(a.ui), "vite")
        started.append(subprocess.Popen([str(Path(a.exe).resolve()), "--home", str(home), "serve", "--port", str(rpc.PORT), "--token", rpc.TOKEN, "--origin", a.ui],
                                        stdout=subprocess.DEVNULL, env=alone(home)))
        until(lambda: reachable(f"http://127.0.0.1:{rpc.PORT}/"), "pumice serve")
        if not a.keep:
            seed.seed(home)
        if not only or "hosting" in only:
            print("== server", flush=True)
            friends = open_server()
        with tempfile.TemporaryDirectory(dir=home) as out:
            env = dict(os.environ, PLAYWRIGHT_HOME=a.playwright or str(ROOT / "apps/desktop"))
            subprocess.run(["node", str(HERE / "shots.mjs"), a.ui, str(rpc.PORT), rpc.TOKEN, out, ",".join(only)], check=True, env=env)
            from PIL import Image
            for png in Path(out).glob("*.png"):
                Image.open(png).convert("RGB").save(ROOT / "docs/images" / f"{png.stem}.webp", "WEBP", quality=82, method=6)
                if a.png:
                    Path(a.png).mkdir(parents=True, exist_ok=True)
                    shutil.copy(png, a.png)
    finally:
        for f in friends:
            f.leave()
        try:
            for s in call("hosting.list"):
                wait(call("hosting.stop", server=s["id"]))
        except (OSError, RuntimeError):
            pass
        for proc in reversed(started):
            proc.terminate()


if __name__ == "__main__":
    main()
