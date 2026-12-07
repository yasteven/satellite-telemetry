"""Real WebM chunks over WebSocket; checks audio, byte ranges and persistence."""

import json
import os
import socket
import subprocess
import time
from functools import partial
from pathlib import Path

import httpx
import pytest
from websockets.exceptions import InvalidStatus
from websockets.sync.client import connect

get = partial(httpx.get, trust_env=False)
delete = partial(httpx.delete, trust_env=False)


URL = os.getenv("RECORDING_TEST_URL", "http://127.0.0.1:18090")
ORIGIN = "http://localhost:8080"


@pytest.fixture(scope="module")
def media(tmp_path_factory):
    path = tmp_path_factory.mktemp("media") / "stream.webm"
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x90:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000",
            "-t",
            "1.2",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libvpx",
            "-threads",
            "1",
            "-c:a",
            "libopus",
            "-live",
            "1",
            str(path),
        ],
        check=True,
    )
    return path.read_bytes()


def stream(url, media):
    ws = connect(
        url.replace("http", "ws", 1) + "/recordings/stream",
        origin=ORIGIN,
        open_timeout=5,
        proxy=None,
    )
    ws.send(
        json.dumps(
            {
                "name": "Screen + microphone contract",
                "mimeType": "video/webm;codecs=vp8,opus",
            }
        )
    )
    started = json.loads(ws.recv(timeout=5))
    assert started["type"] == "started", started
    first = media[:1024]
    ws.send(first)
    ack = json.loads(ws.recv(timeout=5))
    assert ack["type"] == "ack" and ack["bytes"] == len(first)
    rows = get(url + "/recordings").json()
    assert any(
        row["id"] == started["id"] and row["status"] == "recording" and row["bytes"] >= len(first)
        for row in rows
    )
    for index in range(1024, len(media), 4096):
        ws.send(media[index : index + 4096])
        assert json.loads(ws.recv(timeout=5))["type"] == "ack"
    return ws, started["id"]


def finish(ws):
    ws.send("stop")
    while True:
        message = json.loads(ws.recv(timeout=70))
        if message["type"] == "saved":
            ws.close()
            return message["recording"]
        assert message["type"] == "processing", message


def wait_status(url, id, expected):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        item = next((r for r in get(url + "/recordings").json() if r["id"] == id), None)
        if item and item["status"] == expected:
            return item
        time.sleep(0.05)
    raise AssertionError(f"Recording did not become {expected}: {item}")


def check_playback(url, id):
    response = get(f"{url}/recordings/{id}/media", headers={"Range": "bytes=0-63"})
    assert response.status_code == 206 and len(response.content) == 64
    assert response.headers["content-type"].startswith("video/webm")
    assert response.content.startswith(bytes.fromhex("1a45dfa3"))
    assert response.headers["content-range"].startswith("bytes 0-63/")
    response = get(f"{url}/recordings/{id}/media")
    probe = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-show_entries",
            "format=duration",
            "-of",
            "json",
            "pipe:0",
        ],
        input=response.content,
        capture_output=True,
        check=True,
    )
    report = json.loads(probe.stdout)
    assert {s["codec_type"] for s in report["streams"]} == {"video", "audio"}
    assert float(report["format"]["duration"]) > 1


def test_stream_audio_video_and_seek(media):
    ws, id = stream(URL, media)
    assert delete(f"{URL}/recordings/{id}").status_code == 409
    item = finish(ws)
    assert item["status"] == "ready" and item["bytes"] > 0
    wait_status(URL, id, "ready")
    try:
        check_playback(URL, id)
    finally:
        assert delete(f"{URL}/recordings/{id}").status_code == 204
    assert get(f"{URL}/recordings/{id}/media").status_code == 404


def test_interrupted_stream_is_visible_but_not_playable(media):
    ws, id = stream(URL, media)
    ws.close()
    wait_status(URL, id, "interrupted")
    assert get(f"{URL}/recordings/{id}/media").status_code == 409
    assert delete(f"{URL}/recordings/{id}").status_code == 204


def test_origin_and_invalid_media():
    with pytest.raises(InvalidStatus) as error:
        connect(
            URL.replace("http", "ws", 1) + "/recordings/stream",
            origin="https://invalid.example",
            proxy=None,
        )
    assert error.value.response.status_code == 403
    with connect(
        URL.replace("http", "ws", 1) + "/recordings/stream", origin=ORIGIN, proxy=None
    ) as ws:
        ws.send(json.dumps({"name": "bad", "mimeType": "video/mp4"}))
        assert json.loads(ws.recv(timeout=5))["type"] == "error"


def test_survives_service_restart(tmp_path, media):
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    root = Path(__file__).resolve().parents[1]
    env = {
        **os.environ,
        "RECORDING_DIR": str(tmp_path),
        "RECORDING_BIND_ADDR": f"127.0.0.1:{port}",
        "RECORDING_ORIGIN": ORIGIN,
    }
    url = f"http://127.0.0.1:{port}"

    def start():
        proc = subprocess.Popen([str(root / "target/debug/sat-tel-recorder")], env=env)
        for _ in range(100):
            try:
                get(url + "/health", timeout=0.2).raise_for_status()
                return proc
            except httpx.HTTPError:
                time.sleep(0.05)
        proc.kill()
        raise AssertionError("Recorder did not start")

    proc = start()
    try:
        ws, id = stream(url, media)
        finish(ws)
        wait_status(url, id, "ready")
        proc.terminate()
        proc.wait(timeout=12)
        proc = start()
        assert wait_status(url, id, "ready")["name"] == "Screen + microphone contract"
        check_playback(url, id)
    finally:
        proc.terminate()
        proc.wait(timeout=12)
