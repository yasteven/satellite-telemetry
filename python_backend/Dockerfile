FROM node:24-alpine3.23 AS frontend
WORKDIR /src/frontend
ENV VITE_FULL_STACK=1
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend ./
COPY README.md VALIDATION.md ../
COPY docs ../docs
RUN npm run build

FROM python:3.12-alpine3.23 AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY python_backend/requirements.txt ./requirements.txt
RUN python -m venv /venv && /venv/bin/pip install --no-cache-dir -r requirements.txt

FROM python:3.12-alpine3.23
RUN apk add --no-cache ca-certificates libstdc++ \
    && addgroup -g 10001 app && adduser -D -H -u 10001 -G app app
COPY --from=build /venv /venv
WORKDIR /app
COPY python_backend/sattel /app/python_backend/sattel
COPY assets /app/assets
COPY --from=frontend /src/frontend/dist /app/frontend
USER 10001:10001
ENV PATH=/venv/bin:$PATH PYTHONPATH=/app/python_backend PYTHONDONTWRITEBYTECODE=1 \
    BIND_ADDR=0.0.0.0:8081 SATELLITE_FEED=demo FRONTEND_DIR=/app/frontend
EXPOSE 8081
HEALTHCHECK --interval=30s --timeout=3s CMD wget -q -O /dev/null http://127.0.0.1:8081/health || exit 1
ENTRYPOINT ["python", "-m", "sattel"]
