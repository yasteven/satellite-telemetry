FROM python:3.12-alpine3.23
WORKDIR /app
COPY test_rig/requirements.txt ./requirements.txt
RUN pip install --no-cache-dir -r requirements.txt \
    && addgroup -g 10001 app && adduser -D -H -u 10001 -G app app \
    && mkdir /results && chown app:app /results
COPY test_rig /app/test_rig
USER 10001:10001
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
ENTRYPOINT ["python", "test_rig/job.py"]
