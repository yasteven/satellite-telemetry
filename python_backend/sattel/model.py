"""Wire validation deliberately matches Axum instead of FastAPI's default 422."""

import math
import re
import unicodedata
from datetime import UTC, datetime
from typing import Literal

from pydantic import BaseModel, ConfigDict, field_validator


class ApiError(Exception):
    def __init__(self, status=400, code="invalid_request", message="Invalid request"):
        self.status, self.code, self.message = status, code, message


def text(value, field, maximum):
    value = value.strip()
    if (
        not value
        or len(value.encode()) > maximum
        or any(unicodedata.category(c) == "Cc" for c in value)
    ):
        raise ValueError(f"{field} must contain 1–{maximum} bytes without control characters")
    return value


def timestamp(value):
    # RFC3339's explicit timezone avoids interpreting a client's local clock as UTC.
    if not isinstance(value, str) or not re.fullmatch(
        r"\d{4}-\d\d-\d\d[Tt ]\d\d:\d\d:\d\d(?:\.\d+)?(?:[Zz]|[+-]\d\d:\d\d)", value
    ):
        raise ValueError(
            "timestamp must be an ISO 8601 / RFC 3339 datetime with Z or an explicit UTC offset"
        )
    if value[-1] not in "Zz" and (int(value[-5:-3]) > 23 or int(value[-2:]) > 59):
        raise ValueError("Invalid UTC offset")
    return datetime.fromisoformat(value.replace("z", "+00:00").replace("Z", "+00:00")).astimezone(
        UTC
    )


def iso(value):
    precision = (
        "seconds"
        if value.microsecond == 0
        else ("milliseconds" if value.microsecond % 1000 == 0 else "microseconds")
    )
    return value.isoformat(timespec=precision).replace("+00:00", "Z")


class NewTelemetry(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)
    satelliteId: str
    timestamp: str
    altitude: float
    velocity: float
    status: str

    @field_validator("satelliteId", "status")
    @classmethod
    def check_text(cls, value, info):
        return text(value, info.field_name, 64 if info.field_name == "satelliteId" else 32)

    @field_validator("timestamp")
    @classmethod
    def check_timestamp(cls, value):
        return iso(timestamp(value))

    @field_validator("altitude", "velocity", mode="before")
    @classmethod
    def positive(cls, value):
        if type(value) not in (int, float):
            raise ValueError("altitude and velocity must be numbers")
        try:
            value = float(value)
        except OverflowError:
            raise ValueError("altitude and velocity must be finite") from None
        if not math.isfinite(value) or value <= 0:
            raise ValueError("altitude and velocity must be finite numbers greater than zero")
        return value


class ListQuery(BaseModel):
    model_config = ConfigDict(extra="forbid")
    satelliteId: str | None = None
    status: str | None = None
    limit: int | None = None
    offset: int = 0
    sortBy: Literal["timestamp", "altitude", "velocity"] = "timestamp"
    order: Literal["asc", "desc"] = "desc"

    @field_validator("satelliteId", "status")
    @classmethod
    def check_text(cls, value, info):
        return text(value, info.field_name, 64 if info.field_name == "satelliteId" else 32)

    @field_validator("limit", "offset", mode="before")
    @classmethod
    def unsigned(cls, value):
        if not re.fullmatch(r"\+?\d+", str(value)) or int(value) > 2**64 - 1:
            raise ValueError("Pagination values must be unsigned integers")
        return int(value)

    @field_validator("limit")
    @classmethod
    def bounded(cls, value):
        if not 1 <= value <= 1000:
            raise ValueError("limit must be between 1 and 1000")
        return value


class ManualOrbit(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)
    name: str
    epoch: str
    inclination: float
    ascendingNode: float
    eccentricity: float
    argumentOfPerigee: float
    meanAnomaly: float
    meanMotion: float

    @field_validator("name")
    @classmethod
    def name_text(cls, value):
        return text(value, "name", 64)

    @field_validator("epoch")
    @classmethod
    def epoch_time(cls, value):
        return iso(timestamp(value))

    @field_validator(
        "inclination",
        "ascendingNode",
        "eccentricity",
        "argumentOfPerigee",
        "meanAnomaly",
        "meanMotion",
        mode="before",
    )
    @classmethod
    def finite(cls, value, info):
        ranges = {
            "inclination": (0, 180, False),
            "eccentricity": (0, 1, True),
            "meanMotion": (0.5, 18, False),
        }
        low, high, exclusive = ranges.get(info.field_name, (0, 360, True))
        try:
            finite = type(value) in (int, float) and math.isfinite(value)
        except OverflowError:
            finite = False
        if not finite or not low <= value <= high or (exclusive and value == high):
            raise ValueError(f"{info.field_name} is outside its allowed range")
        return float(value)
