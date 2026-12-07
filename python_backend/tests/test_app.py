import asyncio

import pytest
from fastapi.testclient import TestClient
from sattel.app import create_app
from sattel.model import ApiError
from sattel.store import Store

BODY = dict(
    satelliteId="PY",
    timestamp="2026-12-04T20:00:00Z",
    altitude=420,
    velocity=7.6,
    status="healthy",
)


def test_empty_store_capacity_and_restart(monkeypatch):
    monkeypatch.setenv("SATELLITE_FEED", "off")
    monkeypatch.setenv("MAX_ENTRIES", "1")
    monkeypatch.delenv("SATELLITE_CSV", raising=False)
    for _ in range(2):
        with TestClient(create_app()) as client:
            assert client.get("/telemetry").json() == []
            item = client.post("/telemetry", json=BODY).json()
            assert client.post("/telemetry", json=BODY).status_code == 409
            assert client.get("/health").json()["telemetryEntries"] == 1
            assert client.post("/satellites/25544/sample").status_code == 503
            client.delete(f"/telemetry/{item['id']}").raise_for_status()
            assert client.post("/telemetry", json=BODY).status_code == 201


def test_mailbox_overload_is_immediate():
    async def run():
        store = Store()
        for _ in range(128):
            store.mailbox.put_nowait(("count", (), None))
        with pytest.raises(ApiError) as error:
            await asyncio.wait_for(store.request("count"), 0.1)
        assert error.value.status == 503

    asyncio.run(run())


def test_bad_csv_refresh_preserves_catalog(tmp_path):
    from sattel.orbits import Orbits

    async def run():
        orbits = Orbits("demo")
        await orbits.fetch()
        assert len(orbits.catalog) == 5
        broken = tmp_path / "bad.csv"
        broken.write_text("wrong,header\n1,2\n")
        orbits.csv_path = str(broken)
        await orbits.fetch()
        assert len(orbits.catalog) == 5
        assert orbits.status["lastError"] and not orbits.status["loading"]

    asyncio.run(run())
