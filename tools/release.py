#!/usr/bin/env python3
# Created by Angel Leon (@gubatron)
"""Release both rlibtorrent crates on every channel, verifying each one.

    make release VERSION=0.3.0          # the plan: which steps are done, which are left
    make release VERSION=0.3.0 GO=1     # do the steps that are left

Steps, in order: check, gates, ci, crates, tag, github, docs, website, blog, tweet. Each step checks
the live channel first and does nothing when it is already done, so a failed release is finished by
running the same command again. The first step that changes anything outside this checkout asks the
maintainer to type the tag. `tweet` only writes a draft.

Before running: date the changelog section (`## X.Y.Z (YYYY-MM-DD), headline`), bump the version in
Cargo.toml, rlibtorrent/Cargo.toml and both lock files, write releases/X.Y.Z.md (first line
`# frostwire-rlibtorrent X.Y.Z: headline`, then the blog post, which is also the GitHub release's
notes) and push that commit to master. WordPress comes from jlibtorrent's tools/release.py.
"""

import argparse
import datetime
import importlib.util
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATE = "frostwire-rlibtorrent"
CRATES = (CRATE + "-sys", CRATE)  # the order cargo needs
REPO = "frostwire/frostwire-rlibtorrent"
DOCS = "https://docs.frostwire.com/rlibtorrent"
DOWNLOADS = "https://www.frostwire.com/downloads"
CONFIG = "com/frostwire/www/includes/config.php"
WEBSITE_HOST = os.getenv("WEBSITE_HOST", "ubuntu@virginia1")
WEBSITE_DIR = "/mnt/ebs/frostwire-files/frostwire-cloud"
USER_AGENT = "frostwire-rlibtorrent-release (https://github.com/frostwire/frostwire-rlibtorrent)"
GATES = ("gates", "doc-coverage", "deny", "package-check", "run-examples", "fuzz-build")


class Stop(Exception):
    """A step cannot go on; the message says what to fix."""


def require(condition, message):
    if not condition:
        raise Stop(message)


def run(*args, cwd=ROOT, check=True, env=None):
    result = subprocess.run(args, cwd=cwd, text=True, capture_output=True, env=env and {**os.environ, **env})
    if check and result.returncode:
        raise Stop(f"{' '.join(args)} failed:\n{result.stdout}{result.stderr}".strip())
    return result.stdout.strip()


def patient(*args, tries=10, wait=30):
    """run() for commands that only read from the network: a lost connection must not end the release."""
    for left in range(tries - 1, -1, -1):
        try:
            return run(*args)
        except Stop:
            if not left:
                raise
            time.sleep(wait)


def http(url):
    """Status and body of url; 404 is an answer, other failures stop the release."""
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": USER_AGENT}),
                                    timeout=60) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return 404, b""
        raise Stop(f"{url} answered HTTP {error.code}") from error


def jlibtorrent():
    """jlibtorrent's release script, for its WordPress functions."""
    path = Path(os.getenv("JLIBTORRENT", ROOT.parent / "frostwire-jlibtorrent")) / "tools/release.py"
    require(path.is_file(), f"Missing {path}: set JLIBTORRENT to a frostwire-jlibtorrent checkout")
    spec = importlib.util.spec_from_file_location("jlibtorrent_release", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# Pure helpers, covered by tools/tests/test_release.py.

def changelog_date(changelog, version):
    """The date of the changelog's first section, which must be version's."""
    first = next((line for line in changelog.splitlines() if line.startswith("## ")), "")
    match = re.match(r"## (\d+\.\d+\.\d+) \((\d{4}-\d{2}-\d{2})\)", first)
    require(match and match.group(1) == version,
            f"The changelog's first section must start `## {version} (YYYY-MM-DD)`, not {first!r}")
    datetime.date.fromisoformat(match.group(2))
    return match.group(2)


def release_post(text, version):
    """(title, body) of releases/X.Y.Z.md."""
    first, _, body = text.partition("\n")
    prefix = f"# {CRATE} {version}: "
    require(first.startswith(prefix) and first[len(prefix):].strip(), f"The post must start with `{prefix}headline`")
    require(len([p for p in body.split("\n\n") if p.strip()]) >= 3, "The post is too short")
    require("TODO" not in body and "TBD" not in body, "The post still has a TODO or TBD")
    return first[2:].strip(), body.strip() + "\n"


def update_config(source, version):
    """config.php with the rlibtorrent entry of $RUST_LIBRARIES offering version."""
    block = re.search(r"(?ms)^  'rlibtorrent' => \[\n.*?^  \],$", source)
    require(block, "Expected one 'rlibtorrent' entry in $RUST_LIBRARIES")
    current = re.findall(r"'version' => '(\d+\.\d+\.\d+)'", block.group(0))
    require(len(current) == 1, "Expected one version in the rlibtorrent entry")
    number = lambda text: tuple(int(part) for part in text.split("."))
    require(number(current[0]) <= number(version), f"Refusing to downgrade the website from {current[0]}")
    entry = block.group(0).replace(f"'version' => '{current[0]}'", f"'version' => '{version}'")
    return source[:block.start()] + entry + source[block.end():]


def vcs_commit(crate_bytes):
    """The git commit cargo recorded in a published .crate, or None."""
    with tarfile.open(fileobj=io.BytesIO(crate_bytes), mode="r:gz") as archive:
        for member in archive.getmembers():
            if member.name.endswith("/.cargo_vcs_info.json"):
                return json.load(archive.extractfile(member)).get("git", {}).get("sha1")
    return None


def downloads_page_lacks(page, version):
    """The links for this version that the downloads page does not show."""
    wanted = (f"crates.io/crates/{CRATE}/{version}\"", f"/{REPO}/releases/tag/v{version}\"")
    return [link for link in wanted if link not in page]


def slug(version):
    return f"{CRATE}-{version.replace('.', '-')}"


# The release.

class Release:
    def __init__(self, version, go):
        self.version, self.go, self.tag = version, go, "v" + version
        self.sha = run("git", "rev-parse", "HEAD")
        self.confirmed = False
        self.cloud = Path(os.getenv("FROSTWIRE_CLOUD_DIR", ROOT.parent / "frostwire-cloud"))
        self.work = ROOT / "target" / "release-notes" / version

    def confirm(self, action):
        if not self.confirmed:
            answer = input(f"{action}, then publish the rest. Type {self.tag} to confirm: ").strip()
            require(answer == self.tag, "Stopped by the maintainer")
            self.confirmed = True

    # Each step returns None when done, or a line saying what it would do.

    def check(self):
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        sys_version = tomllib.loads((ROOT / "rlibtorrent/Cargo.toml").read_text())["dependencies"]["rlibtorrent-sys"]
        require(workspace == sys_version["version"] == self.version,
                f"Cargo.toml says {workspace} and rlibtorrent/Cargo.toml {sys_version['version']}, not {self.version}")
        date = changelog_date((ROOT / "CHANGELOG.md").read_text(), self.version)
        post = ROOT / "releases" / f"{self.version}.md"
        require(post.exists(), f"Write {post.relative_to(ROOT)}")
        self.title, self.body = release_post(post.read_text(), self.version)
        require(run("git", "branch", "--show-current") == "master", "Release from master")
        require(not run("git", "status", "--porcelain", "--untracked-files=no"), "Commit or stash tracked changes")
        run("git", "fetch", "-q", "origin", "master")
        built_from = self.crate_commit(CRATES[0])
        if built_from:
            # The rest of the release belongs to the commit the crates are built from, even if master went on.
            self.sha = built_from
            require(run("git", "merge-base", "origin/master", self.sha) == self.sha,
                    f"crates.io's {self.version} was built from {self.sha[:9]}, which is not on origin/master")
        else:
            require(self.sha == run("git", "rev-parse", "origin/master"), "HEAD must equal origin/master")
            if date != datetime.date.today().isoformat():
                print(f"note: the changelog is dated {date}, not today", file=sys.stderr)

    def ci(self):
        for workflow in ("ci.yml", "audit.yml"):
            runs = json.loads(run("gh", "run", "list", "-R", REPO, "--workflow", workflow, "--commit", self.sha,
                                  "--json", "databaseId,status,conclusion", "-L", "1"))
            if not runs and workflow == "audit.yml":
                continue  # runs only when dependencies change, and daily
            require(runs, f"No {workflow} run for {self.sha[:9]}: push it first")
            number = str(runs[0]["databaseId"])
            if runs[0]["status"] != "completed":
                if not self.go:
                    return f"wait for {workflow} run {number}"
                run("gh", "run", "watch", number, "-R", REPO, "--interval", "30", check=False)
            view = ("gh", "run", "view", number, "-R", REPO, "--json", "status,conclusion")
            while (state := json.loads(patient(*view)))["status"] != "completed":  # the watch lost its connection
                time.sleep(30)
            conclusion = state["conclusion"]
            require(conclusion == "success", f"{workflow} run {number} ended {conclusion}: fix it first")

    def crate_commit(self, crate):
        """The commit the published crate was built from, or None when this version is not published."""
        if http(f"https://crates.io/api/v1/crates/{crate}/{self.version}")[0] != 200:
            return None
        status, data = http(f"https://static.crates.io/crates/{crate}/{crate}-{self.version}.crate")
        require(status == 200, f"crates.io lists {crate} but does not serve it yet: retry in a minute")
        commit = vcs_commit(data)
        require(commit, f"crates.io's {crate} {self.version} does not say which commit it was built from")
        return commit

    def gates(self):
        if self.crate_commit(CRATES[0]):
            return None
        if not self.go:
            return "make " + " ".join(GATES)
        for target in GATES:
            run("make", target)

    def crates(self):
        for crate in CRATES:
            commit = self.crate_commit(crate)
            if commit:
                require(commit == self.sha, f"crates.io's {crate} was built from {commit[:9]}, not {self.sha[:9]}")
                continue
            if not self.go:
                return f"cargo publish {' and '.join(CRATES)} {self.version}"
            require(run("git", "rev-parse", "HEAD") == self.sha, f"Check out {self.sha[:9]} to publish {crate}")
            self.confirm(f"Publish {crate} {self.version} to crates.io (permanent)")
            # CMake refuses the build folder of `make package-check`, which built the same crate from another path.
            with tempfile.TemporaryDirectory() as target:
                run("cargo", "publish", "--locked", "-p", crate, env={"CARGO_TARGET_DIR": target})
            for _ in range(60):
                if self.crate_commit(crate):
                    break
                time.sleep(10)
            else:
                raise Stop(f"crates.io does not list {crate} {self.version} after ten minutes")

    def tag_step(self):
        ref = f"refs/tags/{self.tag}"
        remote = run("git", "ls-remote", "origin", ref)
        if remote:
            pointed = run("git", "ls-remote", "origin", ref + "^{}").split("\t")[0] or remote.split("\t")[0]
            require(pointed == self.sha, f"origin's {self.tag} points to {pointed[:9]}, not {self.sha[:9]}")
            return None
        if not self.go:
            return f"tag {self.tag} at {self.sha[:9]} and push it"
        self.confirm(f"Tag {self.tag}")
        if not run("git", "tag", "--list", self.tag):
            run("git", "tag", "-a", self.tag, "-m", f"{CRATE} {self.version}", self.sha)
        require(run("git", "rev-parse", self.tag + "^{commit}") == self.sha, f"The local {self.tag} is elsewhere")
        run("git", "push", "origin", ref)

    def github(self):
        found = run("gh", "release", "view", self.tag, "-R", REPO, "--json", "isDraft", check=False)
        if found:
            require(not json.loads(found)["isDraft"], f"{self.tag} is a draft on GitHub: publish or delete it")
            return None
        if not self.go:
            return f"create the GitHub release {self.title!r}"
        self.confirm(f"Create the GitHub release {self.tag}")
        run("gh", "release", "create", self.tag, "-R", REPO, "--verify-tag", "--latest",
            "--title", self.title, "--notes-file", self.write("github-notes.md", self.body))

    def write(self, name, text):
        self.work.mkdir(parents=True, exist_ok=True)
        (self.work / name).write_text(text)
        return str(self.work / name)

    def docs(self):
        live = lambda: http(f"{DOCS}/{self.version}/rlibtorrent/")[0] == 200
        if live():
            return None
        if not self.go:
            return f"build {DOCS}/{self.version}/ (docs.yml project=rlibtorrent)"
        cloud = ("-R", "frostwire/frostwire-cloud")
        run("gh", "workflow", "run", "docs.yml", *cloud, "-f", "project=rlibtorrent")
        for _ in range(120):
            time.sleep(15)
            if live():
                return None
        raise Stop(f"{DOCS}/{self.version}/ is not live: check the docs.yml run in frostwire-cloud")

    def website(self):
        lacks = lambda: downloads_page_lacks(http(DOWNLOADS)[1].decode("utf-8", "replace"), self.version)
        if not lacks():
            return None
        if not self.go:
            return f"offer {self.version} on {DOWNLOADS} (config.php, deploy to virginia1)"
        self.confirm("Update the downloads page")
        cloud = lambda *args: run("git", *args, cwd=self.cloud)
        require(cloud("branch", "--show-current") == "master", "Put frostwire-cloud on master")
        require(not cloud("status", "--porcelain", "--untracked-files=no"), "Clean frostwire-cloud's tracked changes")
        cloud("pull", "-q", "--ff-only", "origin", "master")
        config = self.cloud / CONFIG
        old = config.read_text()
        new = update_config(old, self.version)
        if new != old:
            config.write_text(new)
            try:
                run("php", "-l", CONFIG, cwd=self.cloud)
                run("bash", "tests/www/run_tests.sh", "unit", cwd=self.cloud)
            except Stop:
                config.write_text(old)
                raise
            cloud("commit", "-q", "-m", f"[www] Downloads: {CRATE} {self.version}", "--", CONFIG)
            cloud("push", "-q", "origin", "master")
        run("ssh", "-o", "BatchMode=yes", WEBSITE_HOST, f"cd {WEBSITE_DIR} && git pull -q --ff-only")
        for _ in range(12):
            if not lacks():
                return None
            time.sleep(5)
        raise Stop(f"The downloads page still lacks {lacks()}")

    def blog(self):
        """Publish the post with this release's card and the Post to X buttons, and link it from GitHub."""
        notes = run("gh", "release", "view", self.tag, "-R", REPO, "--json", "body", "--jq", ".body", check=False)
        linked = re.match(r"\*\*Blog post:\*\* \[[^\n]*\]\((https://blog\.frostwire\.com/\S+)\)", notes)
        if linked:
            self.url = linked.group(1)
            return None
        if not self.go:
            return f"publish {self.title!r} on blog.frostwire.com and link it from the GitHub release"
        wp = jlibtorrent()
        try:
            post = wp.wordpress("posts/slug:" + slug(self.version))
        except urllib.error.HTTPError as error:
            require(error.code == 404, f"WordPress answered {error.code}; check the post by hand")
            self.confirm(f"Publish the blog post {self.title!r}")
            post = wp.wordpress("posts/new", dict(title=self.title, content=wp.markdown_html(self.body),
                                                  slug=slug(self.version), status="publish", categories="releases"))
        self.url = wp.https(post["URL"])
        require(post["status"] == "publish" and self.url.startswith("https://blog.frostwire.com/"),
                f"Check the post by hand: {post.get('URL')}")
        name = slug(self.version) + "-featured"
        if name not in (post.get("featured_image") or ""):
            png = Path(self.card(wp, name))
            wp.wordpress(f"posts/{post['ID']}", {"featured_image": wp.upload_media(png)["ID"]})
        run(str(wp.x_share_tool()), "post", str(post["ID"]), "--apply")
        wp.page_loads(self.url)
        run("gh", "release", "edit", self.tag, "-R", REPO, "--notes-file",
            self.write("github-notes.md", wp.release_notes(self.title, self.body, self.url)))

    def card(self, wp, name):
        """Draw the post's featured image; the path of its PNG."""
        svg = wp.card_svg(self.version, self.title).replace(">jlibtorrent<", ">rlibtorrent<")
        path = self.write(name + ".svg", svg)
        run("rsvg-convert", "-w", str(wp.CARD_WIDTH), "-h", str(wp.CARD_HEIGHT), "-o", path[:-3] + "png", path)
        return path[:-3] + "png"

    def tweet(self):
        draft = self.work / "tweet.txt"
        if draft.exists():
            return None
        if not self.go:
            return f"write a tweet draft to {draft.relative_to(ROOT)}"
        headline = self.title.split(": ", 1)[1]
        self.write("tweet.txt", f"{CRATE} {self.version} is on crates.io: {headline}.\n\n"
                                f"cargo add {CRATE}\n\n{self.url}\n")

    def steps(self):
        return {"check": self.check, "gates": self.gates, "ci": self.ci, "crates": self.crates, "tag": self.tag_step,
                "github": self.github, "docs": self.docs, "website": self.website, "blog": self.blog,
                "tweet": self.tweet}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", required=True)
    parser.add_argument("--go", action="store_true", help="do the steps that are left")
    parser.add_argument("--card", action="store_true", help="only draw the blog post's featured image")
    args = parser.parse_args(argv)
    require(re.fullmatch(r"\d+\.\d+\.\d+", args.version), "VERSION must look like 0.3.0")
    # The python.org build of Python ships without CA certificates; use the system's.
    if "SSL_CERT_FILE" not in os.environ and Path("/etc/ssl/cert.pem").exists():
        os.environ["SSL_CERT_FILE"] = "/etc/ssl/cert.pem"
    release = Release(args.version, args.go)
    if args.card:
        release.title, _ = release_post((ROOT / "releases" / f"{args.version}.md").read_text(), args.version)
        print(release.card(jlibtorrent(), slug(args.version) + "-featured"))
        return 0
    left = 0
    for name, step in release.steps().items():
        todo = step()
        print(f"{'todo' if todo else 'done'}  {name:8} {todo or ''}".rstrip(), flush=True)
        left += bool(todo)
    if left:
        print(f"\n{left} step(s) left. Run again with GO=1 to do them.")
    else:
        print(f"\n{CRATE} {release.version} is released: {release.url}\n"
              f"Post {release.work.relative_to(ROOT)}/tweet.txt only when the maintainer says so.")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Stop as stop:
        print(f"release stopped: {stop}", file=sys.stderr)
        sys.exit(1)
