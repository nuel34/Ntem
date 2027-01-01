"""Lists your own GitHub repositories, and searches all others for the typed words."""

import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

FIELDS = "description,url"


def gh(*arguments):
    try:
        done = subprocess.run(["gh", *arguments], capture_output=True, text=True, timeout=2.5)
    except subprocess.TimeoutExpired:
        return [], "GitHub took too long to answer"
    if done.returncode:
        return [], done.stderr.strip() or "GitHub did not answer"
    return json.loads(done.stdout), None


def search(query):
    words = query.lower().split()
    with ThreadPoolExecutor() as both:
        own = both.submit(gh, "repo", "list", "--limit", "200", "--json", f"nameWithOwner,{FIELDS}")
        # A search for one or two letters finds nothing useful.
        others = None
        if len(query) > 2:
            # "--" keeps words that start with a dash from being read as options.
            others = both.submit(
                gh, "search", "repos", "--limit", "20", "--json", f"fullName,{FIELDS}", "--", *words
            )
        mine, problem = own.result()
        found, search_problem = others.result() if others else ([], None)

    results, seen = [], set()
    for repository in mine:
        name = repository["nameWithOwner"]
        if all(word in f"{name} {repository['description']}".lower() for word in words):
            results.append((name, repository))
    results += [(repository["fullName"], repository) for repository in found]
    answer = []
    for name, repository in results:
        if name not in seen:
            seen.add(name)
            answer.append(
                {
                    "title": name,
                    "subtitle": repository["description"] or None,
                    "action": {"open": repository["url"]},
                }
            )
    problem = problem or search_problem
    if problem and not answer:
        return [{"title": "GitHub can't be used now", "subtitle": problem, "action": {"copy": problem}}]
    return answer


print(json.dumps(search(sys.argv[2].strip()) if sys.argv[1] == "search" else []))
