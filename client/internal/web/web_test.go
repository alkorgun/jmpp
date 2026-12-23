package web

import (
	"bufio"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"testing"
	"testing/fstest"
	"time"
)

// fake is a JMPP server that knows one user and records what it was asked.
type fake struct {
	*httptest.Server
	requests []*http.Request
	bodies   []string
}

func newFake(t *testing.T) *fake {
	f := &fake{}
	mux := http.NewServeMux()
	mux.HandleFunc("POST /jmpp/v1/sessions", func(w http.ResponseWriter, r *http.Request) {
		if body, _ := io.ReadAll(r.Body); !strings.Contains(string(body), `"password":"right"`) {
			w.WriteHeader(http.StatusUnauthorized)
			fmt.Fprint(w, `{"id":"1","type":"error","struct":"jmpp:error","data":{"code":401,"reason":"unauthorized","text":"no"}}`)
			return
		}
		w.WriteHeader(http.StatusCreated)
		fmt.Fprint(w, `{"address":"alice@a.test","session":"s1","token":"secret"}`)
	})
	mux.HandleFunc("DELETE /jmpp/v1/sessions/current", func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusNoContent)
	})
	mux.HandleFunc("POST /jmpp/v1/stanzas", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Access-Control-Allow-Origin", "*")
		fmt.Fprint(w, `{"id":"1","type":"bin","struct":"jmpp:bin:send#answer","data":{"url":"https://public.test/jmpp/v1/files/x/cat.png","token":"slot"}}`)
	})
	mux.HandleFunc("PUT /jmpp/v1/files/x/cat.png", func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusCreated)
		fmt.Fprint(w, `{"url":"https://public.test/jmpp/v1/files/x/cat.png","name":"cat.png","mime":"image/png","size":4}`)
	})
	mux.HandleFunc("GET /jmpp/v1/files/x/cat.png", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Security-Policy", "sandbox")
		fmt.Fprint(w, "meow")
	})
	mux.HandleFunc("GET /jmpp/v1/stream", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/event-stream")
		fmt.Fprint(w, "data: {}\n\n")
		w.(http.Flusher).Flush()
		<-r.Context().Done()
	})
	f.Server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		r.Body = io.NopCloser(strings.NewReader(string(body)))
		f.requests = append(f.requests, r)
		f.bodies = append(f.bodies, string(body))
		mux.ServeHTTP(w, r)
	}))
	t.Cleanup(f.Close)
	return f
}

func (f *fake) last() *http.Request { return f.requests[len(f.requests)-1] }

func newSite(t *testing.T, f *fake, adjust func(*Config)) *httptest.Server {
	base, _ := url.Parse(f.URL)
	config := Config{Server: base, Files: fstest.MapFS{
		"index.html":       {Data: []byte("<!doctype html>")},
		"assets/app-1a.js": {Data: []byte("1")},
	}}
	if adjust != nil {
		adjust(&config)
	}
	site := httptest.NewServer(New(config))
	t.Cleanup(site.Close)
	return site
}

func do(t *testing.T, method, url, body string, header http.Header) *http.Response {
	t.Helper()
	request, err := http.NewRequestWithContext(t.Context(), method, url, strings.NewReader(body))
	if err != nil {
		t.Fatal(err)
	}
	for name, values := range header {
		request.Header[name] = values
	}
	response, err := http.DefaultClient.Do(request)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { response.Body.Close() })
	return response
}

var signedIn = http.Header{"Cookie": {"__Host-jmpp=secret"}}

func TestLoginKeepsTheTokenFromScripts(t *testing.T) {
	site := newSite(t, newFake(t), nil)
	response := do(t, "POST", site.URL+"/api/login", `{"user":"alice","password":"right"}`, nil)
	body, _ := io.ReadAll(response.Body)
	if response.StatusCode != 200 || strings.Contains(string(body), "secret") {
		t.Fatalf("%d %s", response.StatusCode, body)
	}
	cookie := response.Cookies()[0]
	if cookie.Name != "__Host-jmpp" || cookie.Value != "secret" || !cookie.HttpOnly || !cookie.Secure ||
		cookie.SameSite != http.SameSiteStrictMode {
		t.Fatalf("unsafe cookie: %v", cookie)
	}
	response = do(t, "POST", site.URL+"/api/login", `{"user":"alice","password":"wrong"}`, nil)
	if response.StatusCode != 401 || len(response.Cookies()) != 0 {
		t.Fatalf("%d %v", response.StatusCode, response.Cookies())
	}
}

func TestLogoutDropsTheCookie(t *testing.T) {
	f := newFake(t)
	site := newSite(t, f, nil)
	response := do(t, "POST", site.URL+"/api/logout", "", signedIn)
	if response.StatusCode != 204 || response.Cookies()[0].MaxAge >= 0 {
		t.Fatalf("%d %v", response.StatusCode, response.Cookies())
	}
	if got := f.last().Header.Get("Authorization"); got != "Bearer secret" {
		t.Fatalf("got %q", got)
	}
}

func TestProxySwapsTheCookieForTheToken(t *testing.T) {
	f := newFake(t)
	site := newSite(t, f, nil)
	header := signedIn.Clone()
	header.Set("X-Forwarded-For", "6.6.6.6")
	response := do(t, "POST", site.URL+"/api/stanzas", `{}`, header)
	if response.StatusCode != 200 || response.Header.Get("Access-Control-Allow-Origin") != "" {
		t.Fatalf("%d %v", response.StatusCode, response.Header)
	}
	got := f.last().Header
	if got.Get("Authorization") != "Bearer secret" || got.Get("Cookie") != "" || got.Get("X-Forwarded-For") != "127.0.0.1" {
		t.Fatalf("got %v", got)
	}

	trusting := newSite(t, f, func(c *Config) { c.TrustProxy = true })
	do(t, "POST", trusting.URL+"/api/stanzas", `{}`, header)
	if got := f.last().Header.Get("X-Forwarded-For"); got != "6.6.6.6, 127.0.0.1" {
		t.Fatalf("got %q", got)
	}
}

func TestOtherSitesAreRefused(t *testing.T) {
	f := newFake(t)
	site := newSite(t, f, nil)
	header := signedIn.Clone()
	header.Set("Sec-Fetch-Site", "cross-site")
	response := do(t, "POST", site.URL+"/api/stanzas", `{}`, header)
	if response.StatusCode != 403 || len(f.requests) != 0 {
		t.Fatalf("%d, %d requests passed", response.StatusCode, len(f.requests))
	}
}

func TestStreamIsNotHeldBack(t *testing.T) {
	site := newSite(t, newFake(t), nil)
	response := do(t, "GET", site.URL+"/api/stream", "", signedIn)
	line := make(chan string, 1)
	go func() {
		text, _ := bufio.NewReader(response.Body).ReadString('\n')
		line <- text
	}()
	select {
	case got := <-line:
		if got != "data: {}\n" {
			t.Fatalf("got %q", got)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("nothing has come through")
	}
}

func TestFiles(t *testing.T) {
	f := newFake(t)
	site := newSite(t, f, nil)
	header := signedIn.Clone()
	header.Set("Content-Type", "image/png")
	response := do(t, "POST", site.URL+"/api/upload?type=file&name=cat.png", "meow", header)
	if response.StatusCode != 201 {
		t.Fatalf("got %d", response.StatusCode)
	}
	// The bytes go straight to the server, with the token of the slot.
	if f.last().Header.Get("Authorization") != "Bearer slot" || f.bodies[len(f.bodies)-1] != "meow" {
		t.Fatalf("got %v %q", f.last().Header, f.bodies)
	}
	response = do(t, "GET", site.URL+"/files/x/cat.png", "", signedIn)
	if got := strings.Join(response.Header.Values("Content-Security-Policy"), "|"); !strings.Contains(got, "sandbox") {
		t.Fatalf("got %q", got)
	}
	if got := f.last().Header.Get("Authorization"); got != "" {
		t.Fatalf("a file does not need %q", got)
	}
}

func TestStatic(t *testing.T) {
	site := newSite(t, newFake(t), nil)
	for path, want := range map[string]string{
		"/":                 "no-cache",
		"/assets/app-1a.js": "public, max-age=31536000, immutable",
	} {
		response := do(t, "GET", site.URL+path, "", nil)
		if got := response.Header.Get("Cache-Control"); response.StatusCode != 200 || got != want {
			t.Errorf("%s: %d %q", path, response.StatusCode, got)
		}
		if !strings.Contains(response.Header.Get("Content-Security-Policy"), "default-src 'self'") {
			t.Errorf("%s: no policy", path)
		}
	}
	empty := newSite(t, newFake(t), func(c *Config) { c.Files = fstest.MapFS{} })
	if response := do(t, "GET", empty.URL+"/", "", nil); response.StatusCode != 404 {
		t.Errorf("got %d", response.StatusCode)
	}
}

func TestServerIsDown(t *testing.T) {
	f := newFake(t)
	site := newSite(t, f, nil)
	f.Close()
	for _, path := range []string{"/api/login", "/api/stanzas"} {
		response := do(t, "POST", site.URL+path, `{}`, nil)
		body, _ := io.ReadAll(response.Body)
		if response.StatusCode != 502 || !strings.Contains(string(body), "remote-unavailable") {
			t.Errorf("%s: %d %s", path, response.StatusCode, body)
		}
	}
}
