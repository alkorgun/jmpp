# Two images from one file: `--target jmppd` and `--target jmpp-web`.

FROM rust:1-slim-trixie AS server
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev cmake make perl
WORKDIR /src
COPY server/Cargo.toml server/Cargo.lock ./
# Dependencies change less often than the code, so they get a layer of their own.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
    && cargo build --release --locked && rm -r src
COPY server/src src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked && mkdir /data

FROM node:lts-slim AS ui
WORKDIR /src
COPY client/ui/package.json client/ui/package-lock.json ./
RUN npm ci
COPY client/ui .
RUN npm run build

FROM golang:1-trixie AS web
WORKDIR /src
COPY client .
COPY --from=ui /src/dist ui/dist
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /jmpp-web ./cmd/jmpp-web

FROM gcr.io/distroless/static-debian13:nonroot AS jmpp-web
COPY --from=web /jmpp-web /usr/local/bin/jmpp-web
ENV JMPP_WEB_LISTEN=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["jmpp-web"]

FROM gcr.io/distroless/cc-debian13:nonroot AS jmppd
COPY --from=server /src/target/release/jmppd /usr/local/bin/jmppd
COPY --from=server --chown=nonroot:nonroot /data /data
ENV JMPP_LISTEN=0.0.0.0:5280
ENV JMPP_DATA_DIR=/data
VOLUME /data
EXPOSE 5280
ENTRYPOINT ["jmppd"]
