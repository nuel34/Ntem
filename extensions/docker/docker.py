"""Lists Docker containers. Enter starts a stopped one and stops a running one."""

import json
import subprocess
import sys


def docker(*arguments, timeout=None):
    return subprocess.run(
        ["docker", *arguments], capture_output=True, text=True, timeout=timeout
    )


def search(words):
    try:
        listed = docker("ps", "--all", "--format", "{{json .}}", timeout=2.5)
        problem = listed.stderr.strip()
    except subprocess.TimeoutExpired:
        listed, problem = None, "Docker took too long to answer"
    if listed is None or listed.returncode:
        return [{"title": "Docker can't be used now", "subtitle": problem, "action": {"copy": problem}}]
    results = []
    for line in listed.stdout.splitlines():
        container = json.loads(line)
        name = container["Names"]
        if not all(word in f"{name} {container['Image']}".lower() for word in words):
            continue
        do = "stop" if container["State"] in ("running", "restarting") else "start"
        if container["State"] == "paused":
            do = "unpause"
        results.append(
            {
                "title": f"{do.capitalize()} {name}",
                "subtitle": f"{container['Image']}, {container['Status']}",
                "action": {"run": [do, container["ID"]]},
            }
        )
    return results


if sys.argv[1] == "run":
    do, container = sys.argv[2:4]
    sys.exit(docker(do, container).returncode)
print(json.dumps(search(sys.argv[2].lower().split())))
