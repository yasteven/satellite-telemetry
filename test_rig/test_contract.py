"""One black-box HTTP contract, run unchanged against both implementations."""

import math
import os
from functools import partial
from uuid import UUID, uuid4

import httpx
import pytest

get = partial(httpx.get, trust_env=False)
delete = partial(httpx.delete, trust_env=False)


TARGETS = os.getenv("TEST_TARGETS", "http://127.0.0.1:18080,http://127.0.0.1:18081").split(",")
BASE = dict(
    satelliteId="CONTRACT",
    timestamp="2026-12-04T15:00:00-05:00",
    altitude=420.0,
    velocity=7.66,
    status="healthy",
)


@pytest.fixture(params=TARGETS)
def client(request):
    with httpx.Client(base_url=request.param, timeout=10, trust_env=False) as client:
        yield client


@pytest.fixture
def create(client):
    owned = []

    def add(**values):
        response = client.post("/telemetry", json={**BASE, **values})
        assert response.status_code == 201, response.text
        item = response.json()
        owned.append(item["id"])
        assert response.headers["location"] == f"/telemetry/{item['id']}"
        return item

    yield add
    for id in owned:
        assert client.delete(f"/telemetry/{id}").status_code in (204, 404)


def test_crud_runtime_persistence(client, create):
    item = create(satelliteId=" TEST-001 ", status=" nominal ")
    UUID(item["id"])
    assert item["satelliteId"] == "TEST-001" and item["status"] == "nominal"
    assert item["timestamp"] == "2026-12-04T20:00:00Z"
    assert item["source"] == "manual" and "orbit" not in item
    assert client.get(f"/telemetry/{item['id']}").json() == item
    assert client.delete(f"/telemetry/{item['id']}").status_code == 204
    assert client.get(f"/telemetry/{item['id']}").status_code == 404
    assert client.delete(f"/telemetry/{item['id']}").status_code == 404


def test_filter_sort_pagination(client, create):
    key = "CONTRACT-" + uuid4().hex[:12]
    rows = [
        create(
            satelliteId=key,
            altitude=n,
            velocity=100 - n,
            status="healthy" if n < 40 else "critical",
        )
        for n in (30, 10, 40, 20)
    ]
    for field in ("altitude", "velocity", "timestamp"):
        for order in ("asc", "desc"):
            response = client.get(
                "/telemetry",
                params=dict(satelliteId=key, sortBy=field, order=order, limit=2, offset=1),
            )
            assert response.status_code == 200
            expected = sorted(
                sorted(rows, key=lambda r: r["id"]),
                key=lambda r: r[field],
                reverse=order == "desc",
            )
            assert response.json() == expected[1:3]
            assert response.headers["x-total-count"] == "4"
    response = client.get("/telemetry", params={"satelliteId": key, "status": "healthy"})
    assert len(response.json()) == 3 and response.headers["x-total-count"] == "3"
    assert client.get("/telemetry", params={"satelliteId": key.lower()}).json() == []
    assert client.get("/telemetry", params={"satelliteId": key, "offset": 100}).json() == []


@pytest.mark.parametrize(
    "values",
    [
        {"timestamp": "bad"},
        {"timestamp": "2026-12-04T00:00:00+01:99"},
        {"altitude": 10**400},
        {"timestamp": "2026-02-30T00:00:00Z"},
        {"timestamp": "2026-12-04T00:00:00"},
        {"altitude": 0},
        {"altitude": -1},
        {"velocity": 0},
        {"velocity": -1},
        {"altitude": "420"},
        {"velocity": True},
        {"satelliteId": " "},
        {"satelliteId": "x" * 65},
        {"status": "x" * 33},
        {"status": "bad\x00status"},
        {"unknownField": 1},
        {"source": "manual"},
        {"status": None},
    ],
)
def test_invalid_payload(client, values):
    response = client.post("/telemetry", json={**BASE, **values})
    assert response.status_code == 400, response.text
    assert response.json()["error"]["code"] == "invalid_request"


@pytest.mark.parametrize(
    "query",
    [
        "limit=0",
        "limit=1001",
        "offset=-1",
        "limit=1.0",
        "sortBy=bad",
        "order=bad",
        "unexpected=yes",
        "status=",
        "limit=2&limit=3",
    ],
)
def test_invalid_query(client, query):
    response = client.get("/telemetry?" + query)
    assert response.status_code == 400, response.text
    assert response.json()["error"]["code"] == "invalid_request"


def test_http_errors(client):
    cases = [
        ("POST", "/telemetry", dict(content="{}"), 415),
        ("POST", "/telemetry", dict(content="{"), 415),
        (
            "POST",
            "/telemetry",
            dict(content="{", headers={"content-type": "application/json"}),
            400,
        ),
        (
            "POST",
            "/telemetry",
            dict(
                content='{"satelliteId":"' + "x" * 9000 + '"}',
                headers={"content-type": "application/json"},
            ),
            413,
        ),
        ("GET", "/telemetry/not-uuid", {}, 400),
        ("GET", f"/telemetry/{uuid4()}", {}, 404),
        ("PUT", "/telemetry", {}, 405),
        ("GET", "/no-such-route", {}, 404),
    ]
    for method, path, kwargs, expected in cases:
        response = client.request(method, path, **kwargs)
        assert response.status_code == expected, response.text
        assert isinstance(response.json()["error"]["message"], str)


def test_scene_and_track(client, create):
    frame = client.get("/scene").json()
    assert frame["clockMode"] == "archive"
    assert frame["referenceFrame"] == "TEME" and frame["earthFixedFrame"] == "PEF"
    assert frame["positionUnit"] == "km" and len(frame["satellites"]) == 5
    assert len(client.get("/satellites").json()["satellites"]) == 5
    response = client.get("/satellites/25544/track?timestamp=2026-12-04T20:00:00Z")
    assert response.status_code == 200, response.text
    track = response.json()
    assert len(track["points"]) == 181 and track["referenceFrame"] == "PEF"
    for point in track["points"]:
        assert len(point["positionKm"]) == 3 and all(math.isfinite(v) for v in point["positionKm"])
        assert -90 <= point["latitude"] <= 90 and -180 <= point["longitude"] <= 180
    response = client.post("/satellites/25544/sample")
    assert response.status_code == 201
    item = response.json()
    try:
        assert (
            item["status"] == "unknown"
            and item["source"] == "demo_sgp4"
            and item["orbit"]["satelliteId"] == "25544"
        )
    finally:
        client.delete(f"/telemetry/{item['id']}").raise_for_status()
    assert client.get("/satellites/25544/track?timestamp=2020-01-01T00:00:00Z").status_code == 503
    assert client.post("/satellites/0/sample").status_code == 400
    assert client.get("/satellites/99999999/track").status_code == 404
    assert client.get("/satellites/25544/track?bad=1").status_code == 400


def test_propagation_parity():
    if len(TARGETS) < 2:
        pytest.skip("Two implementations required for numerical comparison")
    tracks = [
        get(url + "/satellites/25544/track?timestamp=2026-12-04T20:00:00Z").json()
        for url in TARGETS
    ]
    for index in (0, 90, 180):
        a, b = tracks[0]["points"][index], tracks[1]["points"][index]
        assert a["timestamp"] == b["timestamp"]
        for field in ("positionKm", "velocityKmS", "earthFixedPositionKm"):
            assert b[field] == pytest.approx(a[field], abs=0.001)
        assert b["altitude"] == pytest.approx(a["altitude"], abs=0.001)


def test_manual_reading_edit_preserves_identity_and_validates(client, create):
    item = create(satelliteId="EDIT-" + uuid4().hex[:8])
    path = f"/telemetry/{item['id']}"
    body = {k: item[k] for k in BASE}
    response = client.put(path, json={**body, "altitude": 666, "velocity": 10, "status": "warning"})
    assert response.status_code == 200, response.text
    assert response.json()["id"] == item["id"]
    assert response.json()["source"] == "manual"
    assert client.get(path).json()["altitude"] == 666
    assert client.put(path, json={**body, "velocity": 0}).status_code == 400
    assert client.put(path, json={**body, "satelliteId": "DIFFERENT"}).status_code == 409
    assert client.get(path).json()["velocity"] == 10


def test_manual_elements_reuse_scene_and_track_without_rewriting_history(client, create):
    key = "ORBIT-" + uuid4().hex[:8]
    item = create(satelliteId=key, altitude=666, velocity=10)
    epoch = client.get("/scene").json()["timestamp"]
    orbit = dict(
        name="Manual test",
        epoch=epoch,
        inclination=51.6,
        ascendingNode=20.0,
        eccentricity=0.001,
        argumentOfPerigee=0.0,
        meanAnomaly=0.0,
        meanMotion=15.5,
    )
    path = f"/manual-orbits/{key}"
    response = client.put(path, json=orbit)
    assert response.status_code == 200, response.text
    assert client.get(path).json()["meanMotion"] == 15.5
    scene = client.get("/scene").json()
    state = next(s for s in scene["satellites"] if s["satelliteId"] == key)
    assert state["source"] == "manual_sgp4" and state["altitude"] > 0
    track = client.get(path + "/track", params={"timestamp": epoch})
    assert track.status_code == 200, track.text
    assert len(track.json()["points"]) == 181
    assert abs(track.json()["periodMinutes"] - 1440 / 15.5) < 0.0001
    assert all(p["satelliteId"] == key for p in track.json()["points"])
    changed = {**orbit, "meanAnomaly": 90.0}
    assert client.put(path, json=changed).status_code == 200
    new = next(s for s in client.get("/scene").json()["satellites"] if s["satelliteId"] == key)
    assert sum((a - b) ** 2 for a, b in zip(state["positionKm"], new["positionKm"])) > 1000000
    assert client.get(f"/telemetry/{item['id']}").json() == item
    for values in (
        {"inclination": 181},
        {"eccentricity": 1},
        {"eccentricity": 0.99},
        {"meanMotion": 0},
        {"epoch": "bad"},
        {"ascendingNode": True},
        {"ascendingNode": 10**400},
    ):
        failed = client.put(path, json={**changed, **values})
        assert failed.status_code == 400, failed.text
        assert client.get(path).json()["meanAnomaly"] == 90
    assert client.put("/manual-orbits/25544", json=orbit).status_code == 409
    sample = client.post(path + "/sample")
    assert sample.status_code == 201, sample.text
    saved = sample.json()
    try:
        assert saved["source"] == "manual_sgp4"
        assert (
            client.put(f"/telemetry/{saved['id']}", json={k: saved[k] for k in BASE}).status_code
            == 409
        )
    finally:
        client.delete(f"/telemetry/{saved['id']}")


def test_manual_propagation_matches_between_backends():
    key = "PARITY-" + uuid4().hex[:8]
    epoch = "2026-12-04T20:00:00Z"
    orbit = dict(
        name="Parity",
        epoch=epoch,
        inclination=51.6,
        ascendingNode=25.0,
        eccentricity=0.001,
        argumentOfPerigee=10.0,
        meanAnomaly=40.0,
        meanMotion=15.5,
    )
    tracks = []
    for url in TARGETS:
        with httpx.Client(base_url=url, timeout=10, trust_env=False) as c:
            r = c.put(f"/manual-orbits/{key}", json=orbit)
            assert r.status_code == 200, r.text
            tracks.append(
                c.get(f"/manual-orbits/{key}/track", params={"timestamp": epoch}).json()["points"]
            )
    for a, b in zip(tracks[0], tracks[-1]):
        assert max(abs(x - y) for x, y in zip(a["positionKm"], b["positionKm"])) < 0.01
