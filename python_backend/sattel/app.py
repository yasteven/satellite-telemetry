"""FastAPI HTTP edge. Run one worker: telemetry is intentionally runtime-only."""

import asyncio
import json
import os
import re
from contextlib import asynccontextmanager
from pathlib import Path
from uuid import UUID

from fastapi import FastAPI, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, JSONResponse, Response
from fastapi.staticfiles import StaticFiles
from pydantic import ValidationError
from starlette.exceptions import HTTPException

from .model import ApiError, ListQuery, ManualOrbit, NewTelemetry, text, timestamp
from .orbits import DEMO_START, Orbits, predict
from .store import Store


def create_app():
    maximum = int(os.getenv("MAX_ENTRIES", "100000"))
    if not 1 <= maximum <= 100000:
        raise ValueError("MAX_ENTRIES must be between 1 and 100000")
    feed, csv_path = os.getenv("SATELLITE_FEED", "off"), os.getenv("SATELLITE_CSV")
    if csv_path and feed != "off":
        raise ValueError("Choose SATELLITE_FEED or SATELLITE_CSV, not both")
    if not re.fullmatch("[a-z0-9-]{1,40}", feed):
        raise ValueError("Invalid SATELLITE_FEED")
    store, orbits = Store(maximum), Orbits(feed, csv_path)

    @asynccontextmanager
    async def lifespan(app):
        if feed == "demo":
            await orbits.fetch()
            for key, sat in list(orbits.catalog.items())[:maximum]:
                state = predict(key, sat, DEMO_START, orbits.source)
                reading = NewTelemetry(
                    **{k: state[k] for k in ("satelliteId", "timestamp", "altitude", "velocity")},
                    status="unknown",
                )
                store.handle("insert", reading.model_dump(), state)
        tasks = [asyncio.create_task(store.run()), asyncio.create_task(orbits.ticks())]
        if feed != "demo":
            tasks.append(asyncio.create_task(orbits.refresh()))
        try:
            yield
        finally:
            for task in tasks:
                task.cancel()
            await asyncio.gather(*tasks, return_exceptions=True)

    app = FastAPI(
        title="Sat-Tel",
        lifespan=lifespan,
        docs_url=None,
        redoc_url=None,
        openapi_url=None,
        redirect_slashes=False,
    )
    app.state.store = store

    @app.exception_handler(ApiError)
    async def api_error(_, error):
        return JSONResponse(
            {"error": {"code": error.code, "message": error.message}},
            status_code=error.status,
        )

    @app.exception_handler(HTTPException)
    async def http_error(_, error):
        return await api_error(
            _,
            ApiError(
                error.status_code,
                "method_not_allowed" if error.status_code == 405 else "not_found",
                str(error.detail),
            ),
        )

    def query(request, model=ListQuery):
        if len(request.query_params) != len(request.query_params.multi_items()):
            raise ApiError(message="Duplicate query parameter")
        try:
            return model.model_validate(dict(request.query_params))
        except ValidationError as error:
            raise ApiError(message=str(error)) from None

    def entry_id(value):
        try:
            return str(UUID(value))
        except ValueError:
            raise ApiError(message="Entry id must be a UUID") from None

    def satellite_id(value):
        if not re.fullmatch(r"\+?\d+", value) or not 0 < int(value) <= 2**64 - 1:
            raise ApiError(message="Satellite id must be a positive NORAD catalog number")
        return str(int(value))

    def created(entry):
        return JSONResponse(
            entry, status_code=201, headers={"Location": f"/telemetry/{entry['id']}"}
        )

    @app.get("/health")
    async def health():
        return {
            "status": "ok",
            "telemetryEntries": await store.request("count"),
            "maxEntries": store.maximum,
        }

    @app.get("/telemetry")
    async def listing(request: Request):
        entries, total = await store.request("list", query(request))
        return JSONResponse(entries, headers={"X-Total-Count": str(total)})

    async def body_model(request, model):
        media = request.headers.get("content-type", "").split(";", 1)[0].strip().lower()
        if media != "application/json" and not (
            media.startswith("application/") and media.endswith("+json")
        ):
            raise ApiError(415, message="Expected application/json")
        body = bytearray()
        async for chunk in request.stream():
            body.extend(chunk)
            if len(body) > 8192:
                raise ApiError(413, message="Request body exceeds 8192 bytes")

        def unique(pairs):
            result = {}
            for k, v in pairs:
                if k in result:
                    raise ValueError("Duplicate JSON field")
                result[k] = v
            return result

        try:
            data = json.loads(body, object_pairs_hook=unique)
            entry = model.model_validate(data)
        except (ValueError, UnicodeError) as error:
            raise ApiError(message=str(error)) from None
        return entry

    @app.post("/telemetry")
    async def insert(request: Request):
        entry = await body_model(request, NewTelemetry)
        return created(await store.request("insert", entry.model_dump(), None))

    @app.put("/telemetry/{id}")
    async def update(id: str, request: Request):
        entry = await body_model(request, NewTelemetry)
        return await store.request("update", entry_id(id), entry.model_dump())

    def manual_id(id):
        try:
            return text(id, "satelliteId", 64)
        except ValueError as error:
            raise ApiError(message=str(error)) from None

    @app.get("/manual-orbits/{id}")
    async def manual_orbit(id: str):
        return orbits.get_manual(manual_id(id))

    @app.put("/manual-orbits/{id}")
    async def put_manual(id: str, request: Request):
        return orbits.put_manual(manual_id(id), await body_model(request, ManualOrbit))

    @app.get("/manual-orbits/{id}/track")
    async def manual_track(id: str, request: Request):
        key = manual_id(id)
        orbits.get_manual(key)
        return await track_at(key, request)

    @app.post("/manual-orbits/{id}/sample")
    async def manual_sample(id: str):
        key = manual_id(id)
        orbits.get_manual(key)
        state = orbits.sample(key)
        reading = {k: state[k] for k in ("satelliteId", "timestamp", "altitude", "velocity")}
        return created(await store.request("insert", {**reading, "status": "unknown"}, state))

    @app.get("/telemetry/{id}")
    async def get_one(id: str):
        return await store.request("get", entry_id(id))

    @app.delete("/telemetry/{id}")
    async def delete(id: str):
        await store.request("delete", entry_id(id))
        return Response(status_code=204)

    @app.get("/scene")
    async def scene():
        return orbits.frame

    @app.get("/satellites")
    async def satellites():
        return orbits.list()

    @app.get("/satellites/{id}/track")
    async def track(id: str, request: Request):
        return await track_at(satellite_id(id), request)

    async def track_at(key, request):
        if set(request.query_params) - {"timestamp"} or len(request.query_params.multi_items()) > 1:
            raise ApiError(message="Unknown or duplicate track parameter")
        try:
            at = (
                timestamp(request.query_params["timestamp"])
                if "timestamp" in request.query_params
                else orbits.clock()
            )
        except ValueError as error:
            raise ApiError(message=str(error)) from None
        return await orbits.track(key, at)

    @app.post("/satellites/{id}/sample")
    async def sample(id: str):
        state = orbits.sample(satellite_id(id))
        reading = {k: state[k] for k in ("satelliteId", "timestamp", "altitude", "velocity")}
        return created(await store.request("insert", {**reading, "status": "unknown"}, state))

    frontend = Path(os.getenv("FRONTEND_DIR", "frontend/dist"))

    @app.get("/")
    async def index():
        if not (frontend / "index.html").is_file():
            raise ApiError(404, "not_found", "Build the frontend first")
        return FileResponse(frontend / "index.html")

    if (frontend / "assets").is_dir():
        app.mount("/assets", StaticFiles(directory=frontend / "assets"))
    origin = os.getenv("FRONTEND_ORIGIN")
    if origin:
        from urllib.parse import urlsplit

        parsed = urlsplit(origin)
        if (
            parsed.scheme not in ("http", "https")
            or not parsed.netloc
            or parsed.path
            or parsed.query
            or parsed.fragment
            or parsed.username
        ):
            raise ValueError("FRONTEND_ORIGIN must be one origin without a trailing slash")
        app.add_middleware(
            CORSMiddleware,
            allow_origins=[origin],
            allow_methods=["GET", "POST", "DELETE", "PUT"],
            allow_headers=["Content-Type"],
            expose_headers=["Location", "X-Total-Count"],
        )
    return app
