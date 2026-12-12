#!/usr/bin/env python3
"""Which moving Docker tags a release gets.

Reads git tags (v0.1.0-beta.3, v0.1.0, ...) on stdin and prints, one per line,
the moving tags VERSION (argv[1]) should carry:

  beta    newest release of any kind (beta, rc or stable)
  rc      newest rc or stable release
  latest  newest release of any kind, like beta: every merge to main is a release
  minor   newest stable release of its major.minor (the :0.1 tag)

Used by .github/workflows/docker.yml; `--test` runs the self-checks.
"""
import re
import sys

# How stable each kind of release is; a moving tag follows releases at least this stable.
RANK = {"beta": 0, "rc": 1, "stable": 2}
MOVING = {"beta": 0, "rc": 1, "latest": 0}


def parse(v):
    m = re.match(r"^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$", v.strip())
    if not m:
        return None
    pre = m.group(4)
    kind = pre.split(".")[0] if pre else "stable"
    if kind not in RANK:
        return None
    core = tuple(int(x) for x in m.group(1, 2, 3))
    # Semver precedence: a pre-release sorts before its release.
    ids = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in (pre or "").split(".") if p)
    key = core + ((0,) + ids if pre else (1,))
    return kind, core, key


def moving_tags(version, tags):
    me = parse(version)
    if me is None:
        return []
    kind, core, key = me
    known = [p for p in (parse(t) for t in tags) if p] + [me]
    out = []
    for tag, rank in MOVING.items():
        if RANK[kind] >= rank and key == max(p[2] for p in known if RANK[p[0]] >= rank):
            out.append(tag)
    if kind == "stable" and key == max(p[2] for p in known if p[0] == "stable" and p[1][:2] == core[:2]):
        out.append("minor")
    return out


def test():
    tags = ["v0.1.0-beta.1", "v0.1.0-beta.2", "v0.1.0-beta.3"]
    assert moving_tags("0.1.0-beta.4", tags) == ["beta", "latest"]
    assert moving_tags("0.1.0-beta.2", tags) == [], "re-running an old beta moves nothing"
    assert moving_tags("0.1.0-beta.8.4", tags + ["v0.1.0-beta.8"]) == ["beta", "latest"]
    assert moving_tags("0.1.0-rc.1", tags) == ["beta", "rc", "latest"]
    tags += ["v0.1.0-rc.1"]
    assert moving_tags("0.1.0", tags) == ["beta", "rc", "latest", "minor"]
    tags += ["v0.1.0"]
    assert moving_tags("0.2.0-beta.1", tags) == ["beta", "latest"], "a newer beta takes :beta and :latest from 0.1.0"
    tags += ["v0.2.0-beta.1"]
    assert moving_tags("0.1.1", tags) == ["rc", "minor"], "an older-line fix keeps :beta and :latest on 0.2.0-beta.1"
    assert moving_tags("0.1.0", tags + ["v0.1.1"]) == []
    assert moving_tags("10.0.0-beta.1", ["v9.0.0", "v10.0.0-alpha.1", "junk"]) == ["beta", "latest"]
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
    else:
        print("\n".join(moving_tags(sys.argv[1], sys.stdin.read().split())))
