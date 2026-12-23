# The program is written in Rust and built by GitHub Actions (.github/workflows/rust.yml); update.sh puts the finished program
# next to this file as `construction-bin`. The server itself never compiles it (it is too small for that).
FROM debian:bookworm-slim

ENV CONSTRUCTION_DATA=/data \
    CONSTRUCTION_STATIC=/app/static

WORKDIR /app
COPY construction-bin /app/construction
COPY static static
# A program that does not start on this machine stops the build, so it never replaces the running app.
RUN chmod 0755 /app/construction && /app/construction version && /app/construction check

VOLUME /data
EXPOSE 8085
CMD ["/app/construction", "serve", "--host", "0.0.0.0", "--port", "8085"]
