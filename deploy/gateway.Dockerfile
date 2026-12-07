FROM nginx:stable-alpine
COPY deploy/nginx.conf /etc/nginx/nginx.conf
RUN mkdir -p /results && chown 10001:10001 /results
USER 101:101
EXPOSE 8080
ENTRYPOINT ["nginx", "-g", "daemon off;"]
