.PHONY: all server ui web test lint format clean

all: server web

server:
	cd server && cargo build --release --locked

ui: client/ui/node_modules
	cd client/ui && npm run build

web: ui
	cd client && CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o bin/jmpp-web ./cmd/jmpp-web

client/ui/node_modules: client/ui/package-lock.json
	cd client/ui && npm ci
	touch $@

test: client/ui/node_modules
	cd server && cargo test --locked
	cd client && go test -race ./...
	cd client/ui && npm test

lint: client/ui/node_modules
	cd server && cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings
	cd client && go vet ./... && golangci-lint run ./...
	cd client/ui && npm run check && npm run lint

format: client/ui/node_modules
	cd server && cargo fmt
	cd client && gofmt -w .
	cd client/ui && npm run format

clean:
	cd server && cargo clean
	git clean -fdX client/bin client/ui/dist
