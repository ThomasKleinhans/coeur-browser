"""Check the password module with the tab-smoke build.

Needs the `cryptography` package. Runs a small server that speaks the protocol of
Bitwarden, with a made-up account, and the pages of a made-up site. Nothing goes
to a real server. The browser signs in, fills in forms, saves, shares, locks and
works without the server, then the requests and the profile are searched for
anything that should have stayed secret.
"""
import argparse
import base64
import hashlib
import hmac
import http.server
import json
import os
import shutil
import subprocess
import tempfile
import threading
import time
import uuid
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from cryptography.hazmat.primitives import hashes, padding, serialization
from cryptography.hazmat.primitives.asymmetric import padding as rsa_padding, rsa
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

EMAIL, MASTER, TURNS = "jo@example.com", "made-up master 1", 600_000
STORED, SENT, CHANGED = "stored-secret-1", "sent-secret-2", "changed-secret-3"
SECRETS = [MASTER, STORED, SENT, CHANGED, "typed-secret-4", "remote-secret-5", "typed-secret-6",
           "typed-secret-7", "typed-secret-8", "made-up-key-9", "4111 1111 1111 1111"]

# The page builds its texts backwards, so that no cached copy holds them.
LOGIN = """<!doctype html><title>Login</title><h1>Login</h1>
<form action="/welcome" method="post"><input name="email" type="email" autocomplete="username">
<input name="password" type="password"><button>Go</button></form>
<script>
const mode = location.search.slice(1), [user, secret] = document.querySelectorAll("input");
const back = text => [...text].reverse().join("");
const say = () => fetch("/report", {method: "POST", body: JSON.stringify([mode, user.value, secret.value])});
let last;
addEventListener("input", () => { clearTimeout(last); last = setTimeout(async () => { await say(); document.title = "Filled"; }, 100); });
const sends = SENDS[mode];
if (sends) setTimeout(() => {
  user.value = back(sends[0]); secret.value = back(sends[1]); user.form.requestSubmit();
}, 1800);
</script>"""
FRAME = """<!doctype html><title>Frame</title><h1>Another site</h1>
<iframe src="http://127.0.0.1:%d/login?inside" width="500" height="300"></iframe>"""


# The card has the names of the standard, the address only words around its fields.
PAY = """<!doctype html><title>Pay</title><h1>Pay</h1><form>FIELDS</form>FRAME<script>
const all = [...document.querySelectorAll("input, select")];
let last;
addEventListener("input", () => { clearTimeout(last); last = setTimeout(async () => {
  await fetch("/report", {method: "POST", body: JSON.stringify([location.search.slice(1), ...all.map(e => e.value)])});
  document.title = "Filled";
}, 200); });
</script>"""
CARD = """<input autocomplete="cc-name"><input autocomplete="cc-number"><select autocomplete="cc-exp-month">
<option value="">Month<option value="3">March<option value="4">April</select>
<input name="cardExpiry" placeholder="MM / YY"><input type="password" name="cvv"><input name="search" placeholder="Search">"""
ADDRESS = """<label>Pr\u00e9nom <input id="a"></label><label>Nom de famille <input id="b"></label>
<label>Adresse e-mail <input id="c"></label><label>Adresse <input id="d"></label><label>Code postal <input id="e"></label>
<label>Ville <input id="f"></label><label>Pays <select id="g"><option>Belgique<option>France</select></label>
<input name="phone" value="typed before"><input type="password" name="pass">"""


def b64(data):
    return base64.b64encode(data).decode()


def seal(key, data):
    data = data.encode() if isinstance(data, str) else data
    pad = padding.PKCS7(128).padder()
    iv = os.urandom(16)
    box = Cipher(algorithms.AES(key[:32]), modes.CBC(iv)).encryptor()
    text = box.update(pad.update(data) + pad.finalize()) + box.finalize()
    return f"2.{b64(iv)}|{b64(text)}|{b64(hmac.digest(key[32:], iv + text, 'sha256'))}"


def unseal(key, sealed):
    iv, text, mac = (base64.b64decode(part) for part in sealed.removeprefix("2.").split("|"))
    assert hmac.compare_digest(mac, hmac.digest(key[32:], iv + text, "sha256")), "wrong key"
    box = Cipher(algorithms.AES(key[:32]), modes.CBC(iv)).decryptor()
    pad = padding.PKCS7(128).unpadder()
    return (pad.update(box.update(text) + box.finalize()) + pad.finalize()).decode()


def now():
    return time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime()) + f".{time.time_ns() // 1000 % 1000000:06}Z"


class Account:
    def __init__(self, port):
        master = hashlib.pbkdf2_hmac("sha256", MASTER.encode(), EMAIL.encode(), TURNS)
        self.hash = b64(hashlib.pbkdf2_hmac("sha256", master, MASTER.encode(), 1))
        stretched = b"".join(hmac.digest(master, part + b"\1", "sha256") for part in (b"enc", b"mac"))
        self.key, self.org = os.urandom(64), os.urandom(64)
        self.sealed = seal(stretched, self.key)
        private = rsa.generate_private_key(65537, 2048)
        self.private = seal(self.key, private.private_bytes(
            serialization.Encoding.DER, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        sha1 = rsa_padding.OAEP(rsa_padding.MGF1(hashes.SHA1()), hashes.SHA1(), None)
        self.wrapped = "4." + b64(private.public_key().encrypt(self.org, sha1))
        self.revision, self.tokens, self.refresh = now(), set(), None
        self.ciphers, self.folders = {}, []
        self.add("Made-up site", f"http://127.0.0.1:{port}/login", STORED)
        for index in range(300):
            self.add(f"Other {index}", f"https://other-{index}.example/", f"unused-{index}")

    def add(self, name, site, password):
        item = {"type": 1, "name": seal(self.key, name), "notes": None, "favorite": False, "reprompt": 0,
                "login": {"username": seal(self.key, EMAIL), "password": seal(self.key, password),
                          "totp": seal(self.key, "kept"), "uris": [{"uri": seal(self.key, site), "match": None}]}}
        return self.store(str(uuid.uuid4()), item)

    def store(self, known, item, collections=()):
        item.pop("lastKnownRevisionDate", None)
        self.revision = now()
        item = {"organizationId": None, "folderId": None, "key": None, **item, "id": known, "object": "cipherDetails",
                "edit": True, "viewPassword": True, "revisionDate": self.revision, "deletedDate": None,
                "collectionIds": list(collections), "attachments": None, "data": {"name": "an old copy"}}
        self.ciphers[known] = item
        return item

    def sync(self):
        return {"object": "sync", "profile": {
            "id": "user-1", "email": EMAIL, "key": self.sealed, "privateKey": self.private,
            "organizations": [{"id": "org-1", "name": "Home", "key": self.wrapped}]},
            "folders": self.folders, "ciphers": list(self.ciphers.values()),
            "collections": [{"id": "col-1", "organizationId": "org-1", "name": seal(self.org, "Us two"),
                             "readOnly": False, "hidePasswords": False}]}

    def find(self, password):
        """The items that hold this password."""
        found = []
        for item in self.ciphers.values():
            key = self.org if item["organizationId"] else self.key
            sealed = (item.get("login") or {}).get("password")
            if sealed and unseal(key, sealed) == password:
                found.append(item)
        return found


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def reply(self, body, status=200, kind="application/json"):
        data = body.encode() if isinstance(body, str) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def refuse(self, text, status=400, **more):
        self.reply({"error": "invalid_grant", "ErrorModel": {"Message": text}, **more}, status)

    def serve(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        server, path = self.server, urlsplit(self.path).path
        if path.startswith("/vault/"):
            server.asked.append((self.command, path, body, dict(self.headers)))
            if server.down:
                self.reply("", 503)
            else:
                self.vault(path.removeprefix("/vault"), body)
        elif path == "/report":
            server.reports.append(json.loads(body))
            self.reply("")
        elif path == "/control":
            getattr(server, self.path.partition("?")[2])()
            self.reply("<title>Done</title>Done", kind="text/html")
        elif path == "/login":
            sends = {"new": ["ana@example.com"[::-1], SENT[::-1]], "changed": [EMAIL[::-1], CHANGED[::-1]]}
            self.reply(LOGIN.replace("SENDS", json.dumps(sends)), kind="text/html")
        elif path == "/pay":
            card, frame = self.path.endswith("?card"), ""
            if card:
                frame = f'<iframe src="http://localhost:{server.server_port}/pay?inside" width="500"></iframe>'
            fields = ADDRESS if self.path.endswith("?address") else CARD
            self.reply(PAY.replace("FIELDS", fields).replace("FRAME", frame), kind="text/html; charset=utf-8")
        elif path == "/aliases/api/alias/random/new":
            server.aliases.append((self.headers.get("Authentication"), json.loads(body)))
            self.reply({"alias": "made.up@alias.example"}, 201)
        elif path == "/frame":
            self.reply(FRAME % server.server_port, kind="text/html")
        else:
            self.reply("<!doctype html><title>Welcome</title>Welcome", kind="text/html")

    do_GET = do_POST = do_PUT = do_DELETE = serve

    def vault(self, path, body):
        account = self.server.account
        if path == "/identity/accounts/prelogin":
            return self.reply({"kdf": 0, "kdfIterations": TURNS})
        if path == "/identity/connect/token":
            form = {name: value[0] for name, value in parse_qs(body.decode()).items()}
            if form["grant_type"] == "refresh_token":
                if form["refresh_token"] != account.refresh:
                    return self.refuse("invalid refresh token")
            elif form["username"] != EMAIL or form["password"] != account.hash:
                return self.refuse("Username or password is incorrect. Try again.")
            elif "twoFactorToken" not in form:
                return self.refuse("Two factor required.", error_description="Two factor required.",
                                   TwoFactorProviders=["0", "7"], TwoFactorProviders2={"0": None, "7": {}})
            elif (form["twoFactorProvider"], form["twoFactorToken"]) != ("0", "123456"):
                return self.refuse("Two-step token is invalid. Try again.")
            token, account.refresh = uuid.uuid4().hex, uuid.uuid4().hex
            account.tokens.add(token)
            return self.reply({"access_token": token, "expires_in": 3600, "token_type": "Bearer",
                               "refresh_token": account.refresh})
        if self.headers.get("Authorization", "").removeprefix("Bearer ") not in account.tokens:
            return self.reply("", 401)
        if path == "/api/accounts/revision-date":
            return self.reply(str(account.revision))
        if path == "/api/sync":
            return self.reply(account.sync())
        if path.startswith("/api/folders"):
            known = path.removeprefix("/api/folders").strip("/")
            account.folders = [folder for folder in account.folders if folder["id"] != known]
            account.revision = now()
            if self.command == "DELETE":
                for item in account.ciphers.values():
                    if item["folderId"] == known:
                        item["folderId"] = None
                return self.reply("")
            folder = {"id": known or str(uuid.uuid4()), "name": json.loads(body)["name"], "object": "folder"}
            self.server.folders.append(folder)
            account.folders.append(folder)
            return self.reply(folder)
        parts = path.removeprefix("/api/ciphers").strip("/").split("/")
        data = json.loads(body) if body else {}
        if parts == [""] and self.command == "POST":
            return self.reply(account.store(str(uuid.uuid4()), data))
        known, act = parts[0], parts[1] if len(parts) > 1 else ""
        old = account.ciphers.get(known)
        if self.command != "PUT" or old is None:
            return self.reply({"message": "Resource not found."}, 404)
        if act == "delete":
            old["deletedDate"] = account.revision = now()
            return self.reply("")
        if act == "restore":
            old["deletedDate"], account.revision = None, now()
            return self.reply(old)
        if act == "partial":
            assert set(data) == {"folderId", "favorite"}, data
            old.update(data)
            old["revisionDate"] = account.revision = now()
            return self.reply(old)
        if act == "share":
            return self.reply(account.store(known, data["cipher"], data["collectionIds"]))
        if data.get("lastKnownRevisionDate") != old["revisionDate"]:
            return self.refuse("The cipher you are updating is out of date. Please sync.")
        return self.reply(account.store(known, data))

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.account = Account(self.server_port)
        self.asked, self.reports, self.down, self.marks = [], [], False, {}
        self.aliases, self.folders = [], []

    def handle_error(self, *_):
        pass

    # Asked by the browser through /control, at a step where they matter.
    def stop(self):
        self.down = True

    def back(self):
        self.down = False

    def remote(self):
        self.account.add("Added on the phone", "https://phone.example/", "remote-secret-5")

    def before(self):
        self.marks["before"] = len(self.asked)

    def off(self):
        self.marks["off"] = len(self.asked)


def run(exe, mode, profile, server, timeout):
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_TAB_SMOKE=mode,
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start",
               COEUR_BROWSER_ALIASES=f"http://127.0.0.1:{server.server_port}/aliases")
    app = subprocess.Popen([exe], env=env)
    try:
        code = app.wait(timeout)
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        app.wait(10)
        step = (profile / "passwords-step.txt")
        last = step.read_text(encoding="utf-8") if step.exists() else "none"
        asked = [(method, path) for method, path, *_ in server.asked][-8:]
        raise SystemExit(f"FAIL {mode}: stopped at step {last}. Reports: {server.reports}. Asked: {asked}")
    assert code == 0, f"{mode}: exit code {code:#x}"


def rest(exe, mode, profile, server, seconds):
    """Private memory of all the processes in MB, and processor time used, at rest."""
    import psutil
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_TAB_SMOKE=mode,
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start")
    app = subprocess.Popen([exe], env=env)
    try:
        time.sleep(12)
        tree = [psutil.Process(app.pid), *psutil.Process(app.pid).children(recursive=True)]
        used = lambda: sum(sum(p.cpu_times()[:2]) for p in tree)
        before = used()
        time.sleep(seconds)
        return [tree[0].memory_info().private / 2**20, sum(p.memory_info().private for p in tree) / 2**20,
                (used() - before) / seconds * 100, tree[0].num_threads()]
    finally:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        app.wait(10)


def compare(exe, profile, server, rounds=3):
    """Prints what the module costs when it is absent, locked and unlocked."""
    print("state      browser MB  all MB  % of a core  threads", flush=True)
    absent, results = Path(tempfile.mkdtemp(prefix="coeur-passwords-")), {}
    try:
        rest(exe, "", absent, server, 1)
        for _ in range(rounds):
            for state, mode, folder in (("absent", "", absent), ("locked", "", profile),
                                        ("unlocked", "passwords-rest", profile)):
                results.setdefault(state, []).append(rest(exe, mode, folder, server, 5))
        for state, runs in results.items():
            middle = [sorted(values)[len(values) // 2] for values in zip(*runs)]
            print(f"{state:9}  {middle[0]:10.1f}  {middle[1]:6.1f}  {middle[2]:11.2f}  {middle[3]:7.0f}")
    finally:
        shutil.rmtree(absent, ignore_errors=True)


def more(server):
    """What the third run left on the server and gave to the pages."""
    account, key = server.account, server.account.key
    [folder] = server.folders
    assert unseal(key, folder["name"]) == "Bills" and not account.folders
    items = {unseal(key, i["name"]): i for i in account.ciphers.values() if not i["organizationId"]}
    assert items["Made-up site"]["favorite"] and items["Made-up site"]["folderId"] is None
    card = items["Renamed card"]
    assert card["type"] == 3 and unseal(key, card["card"]["number"]) == "4111 1111 1111 1111"
    assert unseal(key, card["notes"]) == "First line\nSecond line"
    [field] = card["fields"]
    assert (field["type"], unseal(key, field["value"])) == (1, "typed-secret-7")
    assert items["Home"]["type"] == 4 and unseal(key, items["Home"]["identity"]["ssn"]) == "typed-secret-8"
    paid = {report[0]: report[1:] for report in server.reports}
    assert paid["card"] == ["Jo Martin", "4111111111111111", "4", "04/30", "987", ""], paid["card"]
    assert paid["address"] == ["Jo", "Martin", EMAIL, "1 Garden Street", "75000", "Paris", "France",
                               "typed before", ""], paid["address"]
    assert "inside" not in paid, "a frame of another site got the card"
    assert server.aliases == [("made-up-key-9", {"note": "https://alias.example"})], server.aliases
    [login] = account.find("typed-secret-6")
    assert unseal(key, login["login"]["username"]) == "made.up@alias.example"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--memory", action="store_true", help="also measure at rest, needs psutil")
    args = parser.parse_args()
    server = Server()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    account = server.account
    profile = Path(tempfile.mkdtemp(prefix="coeur-passwords-"))
    try:
        run(args.exe, "passwords", profile, server, args.timeout)
        reports = server.reports
        assert ["stored", EMAIL, STORED] in reports, reports
        assert [r for r in reports if r[0] == "hand"][-1:] == [["hand", EMAIL, CHANGED]], reports
        assert ["again", EMAIL, CHANGED] in reports, "not filled after unlocking"
        assert not [r for r in reports if r[0] in ("off", "inside", "taken", "refused")], reports
        assert server.marks["off"] == len(server.asked), "the module asked the server while off"
        assert server.marks["before"] == 0, "the module asked the server before it was added"

        [new] = account.find(SENT)
        assert unseal(account.key, new["login"]["username"]) == "ana@example.com"
        assert new["deletedDate"], "not in the bin"
        [changed] = account.find(CHANGED)
        assert unseal(account.key, changed["passwordHistory"][0]["password"]) == STORED
        assert unseal(account.key, changed["login"]["totp"]) == "kept"
        [typed] = account.find("typed-secret-4")
        assert typed["organizationId"] == "org-1" and typed["collectionIds"] == ["col-1"]
        assert unseal(account.org, typed["name"]) == "Typed by hand"
        assert typed["deletedDate"] is None

        server.asked.clear()
        run(args.exe, "passwords-restart", profile, server, args.timeout)
        assert server.reports[-1] == ["restart", EMAIL, CHANGED], server.reports[-1]
        assert ("POST", "/vault/identity/connect/token") in [entry[:2] for entry in server.asked]

        run(args.exe, "passwords-more", profile, server, args.timeout)
        more(server)

        for method, path, body, headers in server.asked:
            text = body.decode() + json.dumps(headers)
            assert not [s for s in SECRETS if s in text or s.replace(" ", "+") in text], (method, path)
        found = {}
        for path in profile.rglob("*"):
            if path.is_file():
                data = path.read_bytes()
                for secret in [*SECRETS, account.refresh, account.sealed]:
                    if secret.encode() in data or secret.encode("utf-16-le") in data:
                        found.setdefault(secret, []).append(path.name)
        assert not found, f"left in the profile: {found}"
        if args.memory:
            compare(args.exe, profile, server)
    finally:
        server.shutdown()
        shutil.rmtree(profile, ignore_errors=True)
    print("PASS passwords: sign-in, forms, saving, sharing, bin, lock, no server, module off, restart,"
          " folders, other items, cards and addresses in pages, aliases, PIN")


if __name__ == "__main__":
    main()
