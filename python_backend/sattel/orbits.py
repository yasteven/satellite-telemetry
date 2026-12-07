"""Independent SGP4 propagation using the same GP CSV and Earth conventions."""

import asyncio
import csv
import io
import math
import time
from datetime import UTC, datetime, timedelta
from pathlib import Path

import httpx
from sgp4 import omm
from sgp4.api import WGS84, Satrec

from .model import ApiError, iso, timestamp

A, B = 6378.137, 6356.752314245
DEMO_START = timestamp("2026-12-04T20:00:00Z")
MAX_BYTES = 2 * 1024 * 1024


def parse_catalog(data):
    if len(data) > MAX_BYTES:
        raise ValueError("Orbital CSV exceeds 2 MiB")
    result = {}
    for row in csv.DictReader(io.StringIO(data.decode("utf-8"))):
        key = str(int(row["NORAD_CAT_ID"]))
        if key in result:
            continue
        if len(result) == 128:
            raise ValueError("Demo supports at most 128 satellites; choose a smaller group")
        orbit = Satrec()
        # Match the Rust crate's improved SGP4 / WGS84 constants, not WGS72 default.
        omm.initialize(orbit, row, gravconst=WGS84)
        if (
            orbit.error
            or not math.isfinite(float(row["MEAN_MOTION"]))
            or float(row["MEAN_MOTION"]) <= 0
        ):
            raise ValueError("Invalid orbital elements")
        epoch = timestamp(row["EPOCH"] + "Z")
        result[key] = (
            orbit,
            row["OBJECT_NAME"] or key,
            epoch,
            float(row["MEAN_MOTION"]),
        )
    if not result:
        raise ValueError("Orbital catalog is empty")
    return result


def predict(key, sat, at, source):
    orbit, name, epoch, _ = sat
    age = (at - epoch).total_seconds()
    if abs(int(age)) > 7 * 86400:
        raise ValueError(
            "Orbital elements are more than seven days from the requested time; refresh the catalog"
        )
    error, position, speed = orbit.sgp4_tsince(age / 60)
    if error:
        raise ValueError(f"SGP4 propagation failed ({error})")
    x, y, z = position
    p = math.hypot(x, y)
    theta = math.atan2(z * A, p * B)
    lat = math.atan2(
        z + (A * A - B * B) / B * math.sin(theta) ** 3,
        p - (A * A - B * B) / A * math.cos(theta) ** 3,
    )
    normal = A / math.sqrt(1 - (1 - B * B / (A * A)) * math.sin(lat) ** 2)
    altitude = (
        p * math.cos(lat)
        + z * math.sin(lat)
        - normal * (1 - (1 - B * B / (A * A)) * math.sin(lat) ** 2)
        if p >= 1e-10
        else abs(z) - B
    )
    velocity = math.sqrt(sum(v * v for v in speed))
    if (
        not all(math.isfinite(v) for v in (*position, *speed, altitude, velocity))
        or min(altitude, velocity) <= 0
    ):
        raise ValueError("Predicted state is not a valid above-surface satellite state")
    jd = math.floor(at.timestamp() * 1000) / 86400000 + 2440587.5
    t = (jd - 2451545) / 36525
    angle = math.radians(
        (
            280.46061837
            + 360.98564736629 * (jd - 2451545)
            + 0.000387933 * t * t
            - t * t * t / 38710000
        )
        % 360
    )
    fixed = [
        math.cos(angle) * x + math.sin(angle) * y,
        -math.sin(angle) * x + math.cos(angle) * y,
        z,
    ]
    return dict(
        satelliteId=key,
        name=name,
        timestamp=iso(at),
        elementEpoch=iso(epoch),
        positionKm=list(position),
        velocityKmS=list(speed),
        earthFixedPositionKm=fixed,
        latitude=math.degrees(lat),
        longitude=math.degrees(math.atan2(fixed[1], fixed[0])),
        altitude=altitude,
        velocity=velocity,
        referenceFrame="TEME",
        source=source,
        stale=abs(int(age)) > 3 * 86400,
    )


class Orbits:
    def __init__(self, feed="off", csv_path=None):
        self.feed, self.csv_path = feed, csv_path
        self.started = time.monotonic()
        self.catalog = {}
        self.manual = {}
        self.manual_elements = {}
        self.workers = 0
        mode = "csv_file" if csv_path else (feed if feed in ("off", "demo") else "celestrak")
        self.source = {"demo": "demo_sgp4", "celestrak": "celestrak_sgp4"}.get(mode, "csv_sgp4")
        self.status = dict(
            mode=mode,
            group=feed if mode == "celestrak" else None,
            loading=False,
            lastAttempt=None,
            lastSuccess=None,
            lastError=None,
            catalogCount=0,
            unavailablePredictions=0,
        )
        self.update()

    def clock(self):
        return (
            DEMO_START + timedelta(seconds=time.monotonic() - self.started)
            if self.feed == "demo"
            else datetime.now(UTC)
        )

    def update(self):
        at = self.clock()
        states = []
        for key, sat in {**self.catalog, **self.manual}.items():
            try:
                states.append(
                    predict(key, sat, at, "manual_sgp4" if key in self.manual else self.source)
                )
            except ValueError:
                pass
        self.status["catalogCount"] = len(self.catalog) + len(self.manual)
        self.status["unavailablePredictions"] = self.status["catalogCount"] - len(states)
        self.frame = dict(
            timestamp=iso(at),
            origin="earth_center",
            referenceFrame="TEME",
            earthFixedFrame="PEF",
            clockMode="archive" if self.feed == "demo" else "live",
            positionUnit="km",
            velocityUnit="km/s",
            earthEquatorialRadiusKm=A,
            earthPolarRadiusKm=B,
            satellites=states,
            feed=self.status.copy(),
        )

    async def ticks(self):
        while True:
            self.update()
            await asyncio.sleep(1)

    async def fetch(self):
        self.status.update(loading=True, lastAttempt=iso(datetime.now(UTC)))
        try:
            if self.feed == "demo" or self.csv_path:
                path = (
                    Path(self.csv_path)
                    if self.csv_path
                    else Path(__file__).resolve().parents[2] / "assets/demo-orbits-20261204.csv"
                )

                def read():
                    with path.open("rb") as source:
                        return source.read(MAX_BYTES + 1)

                data = await asyncio.to_thread(read)
            else:
                async with httpx.AsyncClient(
                    timeout=httpx.Timeout(20, connect=5), follow_redirects=True
                ) as client:
                    async with asyncio.timeout(20):
                        async with client.stream(
                            "GET",
                            "https://celestrak.org/NORAD/elements/gp.php",
                            params={"GROUP": self.feed, "FORMAT": "csv"},
                        ) as response:
                            response.raise_for_status()
                            data = bytearray()
                            async for chunk in response.aiter_bytes():
                                data.extend(chunk)
                                if len(data) > MAX_BYTES:
                                    raise ValueError("Orbital CSV exceeds 2 MiB")
            catalog = await asyncio.to_thread(parse_catalog, data)
            self.catalog = {key: sat for key, sat in catalog.items() if key not in self.manual}
            self.status.update(
                lastSuccess=iso(datetime.now(UTC)),
                lastError=None,
                catalogCount=len(self.catalog),
            )
        except (
            ValueError,
            KeyError,
            ArithmeticError,
            OSError,
            httpx.HTTPError,
            TimeoutError,
        ) as error:
            self.status["lastError"] = str(error)
        finally:
            self.status["loading"] = False
            self.update()

    async def refresh(self):
        if self.feed == "off" and not self.csv_path:
            return
        while True:
            await self.fetch()
            if self.feed == "demo" or self.csv_path:
                return
            await asyncio.sleep(7200)

    def put_manual(self, key, data):
        if key in self.catalog:
            raise ApiError(
                409, "catalog_id", "Choose a manual satellite ID that is not in the catalog"
            )
        if key not in self.manual and len(self.manual) >= 128:
            raise ApiError(409, "orbit_full", "At most 128 manual orbits are supported")
        radius = (398600.5 / (data.meanMotion * math.tau / 86400) ** 2) ** (1 / 3)
        if radius * (1 - data.eccentricity) <= A:
            raise ApiError(message="Orbit perigee must be above Earth's surface")
        epoch = timestamp(data.epoch)
        row = dict(
            OBJECT_NAME=data.name,
            OBJECT_ID="",
            NORAD_CAT_ID=0,
            EPOCH=epoch.strftime("%Y-%m-%dT%H:%M:%S.%f"),
            MEAN_MOTION=data.meanMotion,
            ECCENTRICITY=data.eccentricity,
            INCLINATION=data.inclination,
            RA_OF_ASC_NODE=data.ascendingNode,
            ARG_OF_PERICENTER=data.argumentOfPerigee,
            MEAN_ANOMALY=data.meanAnomaly,
            EPHEMERIS_TYPE=0,
            CLASSIFICATION_TYPE="U",
            ELEMENT_SET_NO=1,
            REV_AT_EPOCH=0,
            BSTAR=0.0,
            MEAN_MOTION_DOT=0.0,
            MEAN_MOTION_DDOT=0.0,
        )
        orbit = Satrec()
        try:
            # Same existing SGP4 implementation and WGS84 constants; zero drag.
            omm.initialize(orbit, {k: str(v) for k, v in row.items()}, gravconst=WGS84)
            sat = (orbit, data.name, epoch, data.meanMotion)
            predict(key, sat, self.clock(), "manual_sgp4")
        except (ValueError, ArithmeticError) as error:
            raise ApiError(message=str(error)) from None
        self.manual[key] = sat
        self.manual_elements[key] = data.model_dump()
        self.update()
        return self.manual_elements[key]

    def get_manual(self, key):
        if key not in self.manual_elements:
            raise ApiError(404, "not_found", "Manual orbit not found")
        return self.manual_elements[key]

    def get(self, key):
        if key in self.manual:
            return self.manual[key]
        if not self.catalog:
            raise ApiError(503, "unavailable", "No orbital catalog is loaded")
        if key not in self.catalog:
            raise ApiError(404, "not_found", "Satellite is not present in the loaded catalog")
        return self.catalog[key]

    def sample(self, key):
        sat = self.get(key)
        try:
            return predict(
                key, sat, self.clock(), "manual_sgp4" if key in self.manual else self.source
            )
        except ValueError as error:
            raise ApiError(503, "unavailable", str(error)) from None

    async def track(self, key, at):
        sat = self.get(key)
        if self.workers >= 4:
            raise ApiError(503, "unavailable", "Track workers are busy; retry shortly")
        self.workers += 1

        source = "manual_sgp4" if key in self.manual else self.source

        def compute():
            period = 1440 / sat[3]
            if not 1 <= period <= 2880:
                raise ValueError("Orbital period is outside the demo range")
            points = [
                predict(
                    key,
                    sat,
                    at + timedelta(milliseconds=int(period * 60_000 * i / 180)),
                    source,
                )
                for i in range(181)
            ]
            return dict(
                satelliteId=key,
                startTimestamp=iso(at),
                periodMinutes=period,
                referenceFrame="PEF",
                points=points,
            )

        # The task retains its worker slot until CPU work really finishes, even if the client leaves.
        task = asyncio.create_task(asyncio.to_thread(compute))
        task.add_done_callback(lambda _: setattr(self, "workers", self.workers - 1))
        try:
            return await asyncio.shield(task)
        except ValueError as error:
            raise ApiError(503, "unavailable", str(error)) from None

    def list(self):
        return dict(
            satellites=[
                dict(satelliteId=k, name=s[1], elementEpoch=iso(s[2]))
                for k, s in {**self.catalog, **self.manual}.items()
            ],
            feed=self.status,
        )
