// Package web serves the user interface and stands between the browser and the JMPP server.
//
// The browser never sees the token of the session: it is kept in a cookie that scripts cannot read,
// and added to the requests here.
package web

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io/fs"
	"log/slog"
	"net/http"
	"net/http/httputil"
	"net/url"
	"strings"
	"time"

	jmpp "github.com/alkorgun/jmpp/client"
)

const maxCredentials = 8 << 10

// Config of the handler.
type Config struct {
	// Server is the base URL of the JMPP server as seen from here.
	Server *url.URL
	// Files of the user interface.
	Files fs.FS
	// Insecure allows the cookie to travel over plain HTTP.
	Insecure bool
	// TrustProxy passes X-Forwarded-For of the request on.
	TrustProxy bool
}

type handler struct {
	Config
	client *http.Client
}

// New returns the handler of the whole site.
func New(config Config) http.Handler {
	// Joining a path to an empty one would result in a relative path.
	config.Server = config.Server.JoinPath("/")
	h := &handler{Config: config, client: &http.Client{}}
	proxy := h.proxy()

	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte("ok"))
	})
	mux.HandleFunc("GET /api/config", h.config)
	mux.HandleFunc("POST /api/login", h.open((*jmpp.Client).Login))
	mux.HandleFunc("POST /api/register", h.open((*jmpp.Client).Register))
	mux.HandleFunc("POST /api/logout", h.logout)
	mux.HandleFunc("POST /api/upload", h.upload)
	mux.Handle("POST /api/stanzas", proxy)
	mux.Handle("GET /api/stream", proxy)
	mux.HandleFunc("/api/", func(w http.ResponseWriter, _ *http.Request) {
		fail(w, &jmpp.Error{Code: http.StatusNotFound, Reason: "not-found", Text: "there is nothing here"})
	})
	mux.Handle("GET /files/", proxy)
	mux.Handle("/", static(config.Files))

	// The cookie comes along with every request, so those of other sites must be told apart.
	return harden(config.Insecure, http.NewCrossOriginProtection().Handler(mux))
}

func harden(insecure bool, next http.Handler) http.Handler {
	remote := "https:" // pictures on other servers, once the user has asked for them
	if insecure {
		remote += " http:"
	}
	policy := strings.Join([]string{
		"default-src 'self'",
		"img-src 'self' blob: " + remote,
		"object-src 'none'",
		"base-uri 'none'",
		"form-action 'self'",
		"frame-ancestors 'none'",
	}, "; ")
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		header := w.Header()
		header.Set("Content-Security-Policy", policy)
		header.Set("Referrer-Policy", "no-referrer")
		header.Set("X-Content-Type-Options", "nosniff")
		next.ServeHTTP(w, r)
	})
}

func static(files fs.FS) http.Handler {
	server := http.FileServerFS(files)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if strings.HasPrefix(r.URL.Path, "/assets/") {
			// The names contain hashes of the content.
			w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
		} else {
			w.Header().Set("Cache-Control", "no-cache")
		}
		if r.URL.Path == "/" {
			if _, err := fs.Stat(files, "index.html"); err != nil {
				http.Error(w, "The user interface is not built. Run `make ui`.", http.StatusNotFound)
				return
			}
		}
		server.ServeHTTP(w, r)
	})
}

// ---- Session ------------------------------------------------------------------------------------

func (h *handler) cookieName() string {
	if h.Insecure {
		return "jmpp"
	}
	return "__Host-jmpp" // browsers insist on Secure and on no other host having set it
}

func (h *handler) setCookie(w http.ResponseWriter, token string) {
	cookie := &http.Cookie{
		Name:     h.cookieName(),
		Value:    token,
		Path:     "/",
		HttpOnly: true,
		Secure:   !h.Insecure,
		SameSite: http.SameSiteStrictMode,
		MaxAge:   400 * 24 * 3600, // the longest that browsers allow; the server decides anyway
	}
	if token == "" {
		cookie.MaxAge = -1
	}
	http.SetCookie(w, cookie)
}

func (h *handler) token(r *http.Request) string {
	cookie, err := r.Cookie(h.cookieName())
	if err != nil {
		return ""
	}
	return cookie.Value
}

// forwarded returns X-Forwarded-For for a request to the server.
func (h *handler) forwarded(r *http.Request) string {
	host := r.RemoteAddr
	if at := strings.LastIndexByte(host, ':'); at >= 0 {
		host = strings.Trim(host[:at], "[]")
	}
	if before := r.Header.Values("X-Forwarded-For"); h.TrustProxy && len(before) > 0 {
		return strings.Join(before, ", ") + ", " + host
	}
	return host
}

func (h *handler) jmpp(r *http.Request) *jmpp.Client {
	return &jmpp.Client{
		API:    h.Server.JoinPath("/jmpp/v1").String(),
		Token:  h.token(r),
		HTTP:   h.client,
		Header: http.Header{"X-Forwarded-For": {h.forwarded(r)}},
	}
}

func (h *handler) config(w http.ResponseWriter, r *http.Request) {
	ctx, cancel := context.WithTimeout(r.Context(), 10*time.Second)
	defer cancel()
	info, err := jmpp.FetchInfo(ctx, h.client, h.Server.String())
	if err != nil {
		fail(w, err)
		return
	}
	reply(w, http.StatusOK, info)
}

type opener func(c *jmpp.Client, ctx context.Context, user, password, resource string) (jmpp.Session, error)

func (h *handler) open(open opener) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		var credentials struct{ User, Password, Resource string }
		body := http.MaxBytesReader(w, r.Body, maxCredentials)
		if err := json.NewDecoder(body).Decode(&credentials); err != nil {
			fail(w, &jmpp.Error{Code: http.StatusBadRequest, Reason: "bad-request", Text: "malformed JSON"})
			return
		}
		client := h.jmpp(r)
		client.Token = ""
		session, err := open(client, r.Context(), credentials.User, credentials.Password, credentials.Resource)
		if err != nil {
			fail(w, err)
			return
		}
		h.setCookie(w, session.Token)
		reply(w, http.StatusOK, map[string]string{"address": session.Address, "session": session.Session})
	}
}

func (h *handler) logout(w http.ResponseWriter, r *http.Request) {
	err := h.jmpp(r).Logout(r.Context())
	var refusal *jmpp.Error
	if err != nil && (!errors.As(err, &refusal) || refusal.Code != http.StatusUnauthorized) {
		// Without the cookie the session would live on unseen.
		fail(w, err)
		return
	}
	h.setCookie(w, "")
	w.WriteHeader(http.StatusNoContent)
}

// upload negotiates a transfer and passes the body on.
func (h *handler) upload(w http.ResponseWriter, r *http.Request) {
	if r.ContentLength <= 0 {
		fail(w, &jmpp.Error{Code: http.StatusLengthRequired, Reason: "bad-request", Text: "the size is unknown"})
		return
	}
	mime := r.Header.Get("Content-Type")
	if mime == "" {
		mime = "application/octet-stream"
	}
	query := r.URL.Query()
	file, err := h.jmpp(r).Upload(r.Context(), query.Get("type"), query.Get("name"), mime, r.ContentLength, r.Body)
	if err != nil {
		fail(w, err)
		return
	}
	reply(w, http.StatusCreated, file)
}

// ---- Proxy --------------------------------------------------------------------------------------

func (h *handler) proxy() http.Handler {
	return &httputil.ReverseProxy{
		Rewrite: func(r *httputil.ProxyRequest) {
			path := strings.TrimPrefix(r.In.URL.Path, "/api")
			target := h.Server.JoinPath("/jmpp/v1", path)
			target.RawQuery = r.In.URL.RawQuery
			r.Out.URL = target
			r.Out.Host = ""
			r.Out.Header.Del("Cookie")
			r.Out.Header.Del("Authorization")
			r.Out.Header.Set("X-Forwarded-For", h.forwarded(r.In))
			if token := h.token(r.In); token != "" && !strings.HasPrefix(path, "/files/") {
				r.Out.Header.Set("Authorization", "Bearer "+token)
			}
		},
		// Files keep the stricter Content-Security-Policy of the server next to ours; browsers obey both.
		ModifyResponse: func(response *http.Response) error {
			for name := range response.Header {
				if strings.HasPrefix(name, "Access-Control-") {
					response.Header.Del(name)
				}
			}
			return nil
		},
		ErrorHandler: func(w http.ResponseWriter, r *http.Request, err error) {
			if r.Context().Err() == nil {
				slog.Warn("cannot reach the server", "error", err)
			}
			fail(w, &jmpp.Error{Code: http.StatusBadGateway, Reason: "remote-unavailable", Text: "the server is unreachable"})
		},
	}
}

// ---- Answers ------------------------------------------------------------------------------------

func reply(w http.ResponseWriter, status int, body any) {
	var buffer bytes.Buffer
	if err := json.NewEncoder(&buffer).Encode(body); err != nil {
		http.Error(w, "internal error", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(status)
	_, _ = w.Write(buffer.Bytes())
}

// fail answers with an error stanza, just as the server would.
func fail(w http.ResponseWriter, err error) {
	var refusal *jmpp.Error
	if !errors.As(err, &refusal) {
		slog.Warn("cannot reach the server", "error", err)
		refusal = &jmpp.Error{Code: http.StatusBadGateway, Reason: "remote-unavailable", Text: "the server is unreachable"}
	}
	reply(w, refusal.Code, map[string]any{
		"id": jmpp.NewID(), "type": jmpp.ErrorType, "struct": "jmpp:error", "data": refusal,
	})
}
