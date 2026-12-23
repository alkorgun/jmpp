package main

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	jmpp "github.com/alkorgun/jmpp/client"
)

// smithy is a bot at a server that knows one room and remembers what was said.
func smithy(t *testing.T) (*bot, func(source, author, text string) string) {
	t.Helper()
	var said string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var s jmpp.Stanza
		if err := json.NewDecoder(r.Body).Decode(&s); err != nil {
			t.Error(err)
		}
		answer := jmpp.Stanza{ID: s.ID, Type: jmpp.IQ, Data: jmpp.Data{"this": nil}}
		switch {
		case s.Struct == "jmpp:message":
			said = s.Data.Text("this")
		case s.Struct == "jmpp:room#members":
			answer.Data["this"] = []member{
				{"smith@a.test", nick, "member"}, {"bob@b.test", "Bob", "owner"}, {"eve@c.test", "Eve", "banned"},
			}
		case s.Target == "nowhere.test":
			w.WriteHeader(http.StatusBadGateway)
			answer.Data = jmpp.Data{"code": 502, "reason": "unreachable", "text": "nobody is there"}
		}
		_ = json.NewEncoder(w).Encode(answer)
	}))
	t.Cleanup(server.Close)
	b := newBot(console{out: t.Output()})
	b.loadExpansions(expansions)
	b.client, b.address = &jmpp.Client{API: server.URL}, "smith@a.test"
	return b, func(source, author, text string) string {
		said = ""
		b.handle(t.Context(), jmpp.Stanza{
			ID: "1", Type: jmpp.Message, Struct: "jmpp:message", Source: source,
			Data: jmpp.Data{"this": text, "author": author, "nick": "Bob"},
		})
		return said
	}
}

func TestCommands(t *testing.T) {
	const room = "#talks@a.test"
	_, say := smithy(t)
	for _, c := range []struct{ source, text, want string }{
		{room, "!turn", "You have not said anything yet."},
		{room, "Ghbdtn? rfr ltkf&", ""},
		{room, "!turn", "] Привет, как дела?"},
		{room, "!test", "I am okay! (0 errors)"},
		{room, "BlackSmith: TEST", "I am okay! (0 errors)"},
		{room, "test", ""},
		{room, "!nonsense", ""},
		{"bob@b.test", "test", "I am okay! (0 errors)"},
		{room, "!ping", "Pong from b.test - 0."},
		{room, "!ping bob", "Pong from b.test - 0."},
		{room, "!ping c.test", "Pong from c.test - 0."},
		{room, "!ping nowhere.test", "No pong from nowhere.test: nobody is there."},
		{room, "!who", "BlackSmith, Bob"},
		{room, "!seen BOB", "BOB spoke 0 Seconds ago."},
		{room, "!seen Eve", "I have not heard from Eve."},
		{room, "!roll 1", "A die has 2 to 1000000 sides."},
		{room, "!roll 20", " of 20"},
		{room, "!help", "\n!ping - "},
		{room, "!help ping", ">>> !ping (nick/address/domain)"},
		{room, "!help nonsense", "There is no such command."},
		{room, "!botup", "Bot's uptime: "},
		{room, "!stat", "# Happened 0 errors"},
		{"bob@b.test", "who", "Just the two of us."},
	} {
		got := say(c.source, "bob@b.test", c.text)
		if !strings.Contains(got, c.want) || c.want == "" && got != "" {
			t.Errorf("%s: got %q, want %q", c.text, got, c.want)
		}
	}
	if got := say(room, "smith@a.test", "!test"); got != "" {
		t.Errorf("talks to itself: %q", got)
	}
}

func TestErrorsAreCounted(t *testing.T) {
	b, say := smithy(t)
	b.commands["fail"] = command{run: func(context.Context, *bot, jmpp.Stanza, string) (string, error) {
		return "", context.DeadlineExceeded
	}}
	for _, want := range []string{"injured, but I have the rotation! (1 ", "(2 ", "I am a dead man, brother"} {
		if got := say("bob@b.test", "", "fail"); got != "When executing 'fail' --> error happened!" {
			t.Errorf("got %q", got)
		}
		if got := say("bob@b.test", "", "test"); !strings.Contains(got, want) {
			t.Errorf("got %q, want %q", got, want)
		}
	}
}

func TestExpansionsDoNotOverrideEachOther(t *testing.T) {
	var out bytes.Buffer
	b := newBot(console{out: &out, colors: true})
	first, second := command{name: "test", help: "first"}, command{name: "test", help: "second"}
	b.loadExpansions([]expansion{{"one", []command{first}}, {"two", []command{{name: "new"}, second}}})
	want := "\x1b[34;1m\n\nExpansions loading...\n\x1b[0m\n" +
		"\x1b[32mone - successfully loaded!\x1b[0m\n" +
		"\x1b[31;1mCan't load - two!\n\t* there is another command 'test'\x1b[0m\n"
	if out.String() != want {
		t.Errorf("got %q", out.String())
	}
	if len(b.commands) != 1 || b.commands["test"].help != "first" {
		t.Errorf("got %v", b.commands)
	}
}

func TestRetype(t *testing.T) {
	for from, to := range map[string]string{
		"ghbdtn": "привет", "руддщ, цщкдв!": "hello? world!", "123": "123", `"Ё`: "@~",
	} {
		if got := retype(from); got != to {
			t.Errorf("%s: got %q, want %q", from, got, to)
		}
	}
}

func TestSpell(t *testing.T) {
	for d, want := range map[time.Duration]string{
		0:                            "0 Seconds",
		61 * time.Second:             "1 Minute 1 Second",
		50*time.Hour + 2*time.Second: "2 Days 2 Hours 2 Seconds",
		time.Hour - time.Millisecond: "59 Minutes 59 Seconds",
	} {
		if got := spell(d); got != want {
			t.Errorf("%v: got %q, want %q", d, got, want)
		}
	}
}
