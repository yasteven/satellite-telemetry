"""Read-only check for the deployed cockpit and Python-switch asset regression.

Run after ./run.sh minikube-open: python3 test_rig/check_gateway.py
No third-party packages, data mutations, service restarts or browser required.
"""

import argparse
from html.parser import HTMLParser
from urllib.error import URLError
from urllib.parse import urljoin, urlsplit
from urllib.request import ProxyHandler, build_opener


class Assets(HTMLParser):
    def __init__(self):
        super().__init__()
        self.paths = set()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "script" and attrs.get("src"):
            self.paths.add(attrs["src"])
        if tag == "link" and attrs.get("rel") in ("stylesheet", "modulepreload"):
            self.paths.add(attrs["href"])


def check(base):
    # The local gateway check should not be routed through a shell HTTP proxy.
    opener = build_opener(ProxyHandler({}))

    def fetch(path):
        url = urljoin(base, path)
        if urlsplit(url).netloc != urlsplit(base).netloc:
            raise ValueError(f"Unexpected external frontend asset: {url}")
        with opener.open(url, timeout=10) as response:
            body = response.read(2_000_001)
            if len(body) > 2_000_000:
                raise ValueError(f"Response too large: {path}")
            return response.headers.get_content_type(), body

    root_type, root = fetch("/")
    python_type, python = fetch("/python/")
    if root_type != "text/html" or python_type != "text/html":
        raise ValueError("Both cockpit routes must return HTML.")
    if python != root:
        raise ValueError("Rust and Python cockpit pages use different frontend builds.")
    assets = Assets()
    assets.feed(root.decode("utf-8"))
    if not any(path.endswith(".js") for path in assets.paths):
        raise ValueError("Cockpit HTML has no JavaScript entry point.")
    for path in sorted(assets.paths):
        content_type, body = fetch(path)
        if not body or content_type == "text/html":
            raise ValueError(f"Asset returned an empty response or HTML: {path}")
        print(f"OK asset: {path}")
    for path in ("/health", "/python/health"):
        content_type, _ = fetch(path)
        if content_type != "application/json":
            raise ValueError(f"Expected an API health response: {path}")
        print(f"OK API route: {path}")
    print(
        "PASS: both cockpit pages share one frontend; all entry assets and API health routes load."
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="http://localhost:8080")
    args = parser.parse_args()
    try:
        check(args.base)
    except (OSError, URLError, ValueError) as error:
        parser.exit(1, f"FAIL: {error}\n")
