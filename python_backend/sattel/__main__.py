import os

import uvicorn

if __name__ == "__main__":
    host, port = os.getenv("BIND_ADDR", "127.0.0.1:8081").rsplit(":", 1)
    uvicorn.run(
        "sattel.app:create_app",
        factory=True,
        host=host.strip("[]"),
        port=int(port),
        workers=1,
        access_log=False,
    )
