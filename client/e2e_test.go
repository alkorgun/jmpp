package jmpp_test

import (
	"context"
	"net/http"
	"os"
	"strings"
	"testing"
	"time"

	jmpp "github.com/alkorgun/jmpp/client"
)

// TestAgainstServer needs a jmppd with open registration: JMPP_TEST_SERVER=http://127.0.0.1:5280.
func TestAgainstServer(t *testing.T) {
	base := os.Getenv("JMPP_TEST_SERVER")
	if base == "" {
		t.Skip("JMPP_TEST_SERVER is not set")
	}
	ctx, cancel := context.WithTimeout(t.Context(), 30*time.Second)
	defer cancel()
	suffix := jmpp.NewID()[24:]
	register := func(name string) (*jmpp.Client, jmpp.Session) {
		client, err := jmpp.Discover(ctx, base)
		if err != nil {
			t.Fatal(err)
		}
		session, err := client.Register(ctx, name+suffix, "correct horse battery", "test")
		if err != nil {
			t.Fatal(err)
		}
		return client, session
	}
	alice, _ := register("alice")
	bob, bobSession := register("bob")

	arrived := make(chan jmpp.Stanza, 16)
	listening, stop := context.WithCancel(ctx)
	defer stop()
	go func() { _ = bob.Listen(listening, func(s jmpp.Stanza) { arrived <- s }) }()
	next := func(name string) jmpp.Stanza {
		for {
			select {
			case s := <-arrived:
				if s.Struct == name {
					return s
				}
			case <-ctx.Done():
				t.Fatalf("no %s", name)
			}
		}
	}
	next("jmpp:service#ready")
	if _, err := alice.Say(ctx, bobSession.Address, "hello"); err != nil {
		t.Fatal(err)
	}
	if got := next("jmpp:message"); got.Data.Text("this") != "hello" {
		t.Fatalf("got %+v", got)
	}

	file, err := alice.Upload(ctx, "file", "note.txt", "text/plain", 5, strings.NewReader("bytes"))
	if err != nil {
		t.Fatal(err)
	}
	response, err := http.Get(file.URL)
	if err != nil || response.StatusCode != http.StatusOK || response.ContentLength != 5 {
		t.Fatalf("%v %v", response, err)
	}
	response.Body.Close()

	answer, err := alice.Get(ctx, "jmpp:archive", "", jmpp.Data{"with": bobSession.Address})
	if err != nil {
		t.Fatal(err)
	}
	var page struct{ Stanzas []jmpp.Stanza }
	if err := answer.This(&page); err != nil || len(page.Stanzas) != 1 {
		t.Fatalf("%v %+v", err, page)
	}
	if err := alice.Logout(ctx); err != nil {
		t.Fatal(err)
	}
	if _, err := alice.Get(ctx, "jmpp:ping", "", nil); err == nil {
		t.Fatal("the session is still open")
	}
}
