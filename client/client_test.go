package jmpp

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"regexp"
	"strings"
	"testing"
	"testing/synctest"
	"time"
)

func TestNewID(t *testing.T) {
	first, second := NewID(), NewID()
	form := regexp.MustCompile(`^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`)
	if !form.MatchString(first) || first == second {
		t.Fatalf("not UUIDv7: %s, %s", first, second)
	}
}

func TestSend(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/stanzas" || r.Header.Get("Authorization") != "Bearer secret" {
			t.Errorf("unexpected request: %s %v", r.URL, r.Header)
		}
		var stanza Stanza
		_ = json.NewDecoder(r.Body).Decode(&stanza)
		if stanza.Target == "nobody@a.test" {
			w.WriteHeader(http.StatusNotFound)
			fmt.Fprintf(w, `{"id":%q,"type":"error","struct":"jmpp:error",
				"data":{"code":404,"reason":"not-found","text":"no"}}`, stanza.ID)
			return
		}
		fmt.Fprintf(w, `{"id":%q,"type":"service","struct":"jmpp:service#ack","data":{}}`, stanza.ID)
	}))
	defer server.Close()
	client := Client{API: server.URL, Token: "secret"}

	if _, err := client.Say(t.Context(), "bob@a.test", "hi"); err != nil {
		t.Fatal(err)
	}
	_, err := client.Say(t.Context(), "nobody@a.test", "hi")
	var refusal *Error
	if !errors.As(err, &refusal) || refusal.Reason != "not-found" || refusal.Transient() {
		t.Fatalf("got %v", err)
	}
}

func TestListenResumes(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		var resumed []string
		transport := roundTrip(func(r *http.Request) (*http.Response, error) {
			resumed = append(resumed, r.Header.Get("Last-Event-ID"))
			body := ""
			switch len(resumed) {
			case 1:
				body = "data: {\"struct\":\"jmpp:service#ready\",\"seq\":4}\n\n" +
					": keep-alive\n\nid: 5\nevent: stanza\ndata: {\"struct\":\"jmpp:message\",\"seq\":5}\n\n"
			case 2:
				return nil, errors.New("the network is down")
			case 3:
				body = "data: {\"struct\":\"jmpp:presence\"}\n\n"
			default:
				return &http.Response{StatusCode: 401, Body: io.NopCloser(strings.NewReader(""))}, nil
			}
			return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(body))}, nil
		})
		client := Client{API: "http://a.test", HTTP: &http.Client{Transport: transport}}
		var got []string
		start := time.Now()
		err := client.Listen(context.Background(), func(s Stanza) { got = append(got, s.Struct) })
		var refusal *Error
		if !errors.As(err, &refusal) || refusal.Code != 401 {
			t.Errorf("got %v", err)
		}
		if want := "jmpp:service#ready jmpp:message jmpp:presence"; strings.Join(got, " ") != want {
			t.Errorf("got %v", got)
		}
		if fmt.Sprint(resumed) != "[ 5 5 5]" {
			t.Errorf("resumed from %q", resumed)
		}
		if waited := time.Since(start); waited != 7*time.Second {
			t.Errorf("waited for %v", waited)
		}
	})
}

type roundTrip func(*http.Request) (*http.Response, error)

func (f roundTrip) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }
