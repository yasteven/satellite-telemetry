"""A bounded, single-owner actor; callbacks never await or take a mutex."""

import asyncio
from uuid import uuid4

from .model import ApiError, timestamp


class Store:
    def __init__(self, maximum=100000):
        self.maximum = maximum
        self.entries = {}
        self.mailbox = asyncio.Queue(maxsize=128)

    async def request(self, operation, *args):
        reply = asyncio.get_running_loop().create_future()
        try:
            self.mailbox.put_nowait((operation, args, reply))
        except asyncio.QueueFull:
            raise ApiError(503, "unavailable", "Telemetry mailbox is full; retry later") from None
        try:
            return await asyncio.wait_for(reply, 3)
        except TimeoutError:
            raise ApiError(503, "unavailable", "Telemetry response timed out") from None

    async def run(self):
        while True:
            operation, args, reply = await self.mailbox.get()
            if reply.cancelled():
                continue
            try:
                reply.set_result(self.handle(operation, *args))
            except ApiError as error:
                reply.set_exception(error)

    def handle(self, operation, *args):
        if operation == "count":
            return len(self.entries)
        if operation == "insert":
            if len(self.entries) >= self.maximum:
                raise ApiError(
                    409,
                    "store_full",
                    "Runtime store is full; delete entries before adding more",
                )
            reading, orbit = args
            item = {
                "id": str(uuid4()),
                **reading,
                "source": orbit["source"] if orbit else "manual",
            }
            if orbit:
                item["orbit"] = orbit
            self.entries[item["id"]] = item
            return item
        if operation == "update":
            key, reading = args
            item = self.entries.get(key)
            if item is None:
                raise ApiError(404, "not_found", "Telemetry entry not found")
            if item["source"] != "manual" or item["satelliteId"] != reading["satelliteId"]:
                raise ApiError(
                    409,
                    "immutable_reading",
                    "Only manual readings can be edited; satellite ID cannot change",
                )
            self.entries[key] = {**item, **reading}
            return self.entries[key]
        if operation in ("get", "delete"):
            item = self.entries.get(args[0])
            if item is None:
                raise ApiError(404, "not_found", "Telemetry entry not found")
            if operation == "delete":
                del self.entries[args[0]]
            return item
        query = args[0]
        items = [
            item
            for item in self.entries.values()
            if (query.satelliteId is None or item["satelliteId"] == query.satelliteId)
            and (query.status is None or item["status"] == query.status)
        ]
        items.sort(key=lambda item: item["id"])
        items.sort(
            key=lambda item: (
                timestamp(item["timestamp"]) if query.sortBy == "timestamp" else item[query.sortBy]
            ),
            reverse=query.order == "desc",
        )
        total = len(items)
        return items[query.offset : query.offset + (query.limit or total)], total
