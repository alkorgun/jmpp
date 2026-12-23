// Command jmpp-web is a web client for a JMPP server.
package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"log/slog"
	"net/http"
	"net/url"
	"os"
	"os/signal"
	"strconv"
	"syscall"
	"time"

	"github.com/alkorgun/jmpp/client/internal/web"
	"github.com/alkorgun/jmpp/client/ui"
)

func main() {
	if err := run(); err != nil {
		slog.Error("jmpp-web has failed", "error", err)
		os.Exit(1)
	}
}

func run() error {
	listen := flag.String("listen", env("JMPP_WEB_LISTEN", "127.0.0.1:8080"), "address and port to listen on")
	server := flag.String("server", env("JMPP_WEB_SERVER", "http://127.0.0.1:5280"), "base URL of the JMPP server")
	insecure := flag.Bool("insecure", envBool("JMPP_WEB_INSECURE"), "send the cookie over plain HTTP; for tests only")
	trust := flag.Bool("trust-proxy", envBool("JMPP_WEB_TRUST_PROXY"), "believe X-Forwarded-For; set it behind a reverse proxy")
	flag.Parse()

	base, err := url.Parse(*server)
	if err != nil || base.Host == "" || (base.Scheme != "http" && base.Scheme != "https") {
		return fmt.Errorf("not a base URL: %q", *server)
	}
	site := &http.Server{
		Addr: *listen,
		Handler: web.New(web.Config{
			Server:     base,
			Files:      ui.Files(),
			Insecure:   *insecure,
			TrustProxy: *trust,
		}),
		// No limit for whole requests: streams do not end, and uploads take long.
		ReadHeaderTimeout: 10 * time.Second,
		IdleTimeout:       2 * time.Minute,
	}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	failed := make(chan error, 1)
	go func() { failed <- site.ListenAndServe() }()
	slog.Info("jmpp-web is up", "listen", *listen, "server", *server)
	select {
	case err := <-failed:
		return err
	case <-ctx.Done():
	}
	grace, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	if err := site.Shutdown(grace); errors.Is(err, context.DeadlineExceeded) {
		return site.Close() // only streams are left
	} else if err != nil {
		return err
	}
	return nil
}

func env(name, otherwise string) string {
	if value := os.Getenv(name); value != "" {
		return value
	}
	return otherwise
}

func envBool(name string) bool {
	value, _ := strconv.ParseBool(os.Getenv(name))
	return value
}
