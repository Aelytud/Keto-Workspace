# syntax=docker/dockerfile:1.7
# Standard Kronos server image (identical in every app except APP; source: KronosUI/template).
ARG APP=keto

FROM rust:1.100-bookworm AS build
ARG APP
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin ${APP} \
 && install -D target/release/${APP} /out/app

FROM gcr.io/distroless/cc-debian12:nonroot
ARG APP
COPY --from=build /out/app /usr/local/bin/app
ENV KETO_CONFIG=/etc/keto/keto.yaml
USER 65532:65532
# 8080 API, 8081 stream proxy, 9090 admin (health, metrics)
EXPOSE 8080 8081 9090
ENTRYPOINT ["/usr/local/bin/app"]
CMD ["serve"]
