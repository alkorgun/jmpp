package main

import (
	"context"
	"fmt"
	"strings"
	"time"

	jmpp "github.com/alkorgun/jmpp/client"
)

const (
	nick   = "BlackSmith"
	prefix = "!"

	// Stanzas are handled one by one, so none may take long.
	patience = 10 * time.Second
)

// An expansion is a set of commands that belong together.
type expansion struct {
	name     string
	commands []command
}

type command struct {
	name   string
	syntax string // of the arguments: (optional) or [mandatory]
	help   string
	run    func(ctx context.Context, b *bot, s jmpp.Stanza, args string) (string, error)
}

// spoken is the last thing somebody said that was not a command.
type spoken struct {
	at   time.Time
	text string
}

type bot struct {
	console
	server, user string
	rooms        []string

	client   *jmpp.Client
	address  string
	commands map[string]command
	started  time.Time
	seen     map[[2]string]time.Time // by room and nick
	last     map[[2]string]spoken    // by conversation and author

	joined, obtained, executed, sent, errors int
}

func newBot(c console) *bot {
	return &bot{
		console:  c,
		commands: map[string]command{},
		started:  time.Now(),
		seen:     map[[2]string]time.Time{},
		last:     map[[2]string]spoken{},
	}
}

func (b *bot) loadExpansions(list []expansion) {
	b.print(blue, "\n\nExpansions loading...\n")
	for _, e := range list {
		if err := b.load(e); err != nil {
			b.fail("Can't load - %s!\n\t* %v", e.name, err)
			continue
		}
		b.print(green, "%s - successfully loaded!", e.name)
	}
}

func (b *bot) load(e expansion) error {
	for _, c := range e.commands {
		if _, taken := b.commands[c.name]; taken {
			return fmt.Errorf("there is another command '%s'", c.name)
		}
	}
	for _, c := range e.commands {
		b.commands[c.name] = c
	}
	return nil
}

// fail tells the console about an error and counts it for the command test.
func (b *bot) fail(format string, args ...any) {
	b.errors++
	b.print(red, format, args...)
}

func (b *bot) handle(ctx context.Context, s jmpp.Stanza) {
	if s.Struct != "jmpp:message" || s.Author() == b.address {
		return
	}
	b.obtained++
	text := strings.TrimSpace(s.Data.Text("this"))
	b.seen[[2]string{s.Source, strings.ToLower(s.Data.Text("nick"))}] = time.Now()
	name, args := parse(text, !jmpp.IsRoom(s.Source))
	command, known := b.commands[name]
	if !known {
		b.last[[2]string{s.Source, s.Author()}] = spoken{time.Now(), text}
		return
	}

	b.executed++
	limited, cancel := context.WithTimeout(ctx, patience)
	defer cancel()
	answer, err := command.run(limited, b, s, args)
	if ctx.Err() != nil {
		return // on the way out
	}
	if err != nil {
		b.fail("\n\nWhen executing '%s' --> error happened!\n\t* %v", name, err)
		answer = fmt.Sprintf("When executing '%s' --> error happened!", name)
	}
	// Answers go where the question came from, be it a room or a chat.
	_, err = b.client.Send(ctx, jmpp.Stanza{
		Type: jmpp.Message, Struct: "jmpp:message", Target: s.Source,
		Data: jmpp.Data{"this": answer, "reply": s.ID},
	})
	if err != nil {
		b.fail("\n\nCan't answer to %s!\n\t* %v", s.Source, err)
		return
	}
	b.sent++
}

// parse finds a command: "!ping", "BlackSmith: ping", or just "ping" when there is nobody else to talk to.
func parse(text string, private bool) (name, args string) {
	addressed := private
	if len(text) > len(nick) && strings.EqualFold(text[:len(nick)], nick) && strings.ContainsRune(":,>", rune(text[len(nick)])) {
		text, addressed = strings.TrimSpace(text[len(nick)+1:]), true
	}
	text, prefixed := strings.CutPrefix(text, prefix)
	if !addressed && !prefixed {
		return "", ""
	}
	if end := strings.IndexAny(text, " \t\n"); end >= 0 {
		text, args = text[:end], strings.TrimSpace(text[end:])
	}
	return strings.ToLower(text), args
}
