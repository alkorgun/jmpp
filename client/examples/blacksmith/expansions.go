package main

import (
	"context"
	"errors"
	"fmt"
	"maps"
	"math/rand/v2"
	"os"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"time"
	"unicode"

	jmpp "github.com/alkorgun/jmpp/client"
)

var expansions = []expansion{
	{"bot_sends", []command{
		{"test", "", "checking bot \"liveliness\"", test},
	}},
	{"game", []command{
		{"roll", "(sides)", "roll a die", roll},
	}},
	{"get_iq", []command{
		{"ping", "(nick/address/domain)", "how far a server is, yours by default", ping},
	}},
	{"help", []command{
		{"help", "(command)", "the list of commands, or how to use one", help},
	}},
	{"info", []command{
		{"seen", "[nick]", "when somebody has last spoken", seen},
		{"who", "", "who is in the room", who},
	}},
	{"session_stats", []command{
		{"botup", "", "bot's uptime", botup},
		{"stat", "", "statistics of the bot", stat},
	}},
	{"turn", []command{
		{"turn", "(text)", "text typed in the wrong layout (EN <-> RU), your last message by default", turn},
	}},
}

func test(_ context.Context, b *bot, _ jmpp.Stanza, _ string) (string, error) {
	switch {
	case b.errors == 0:
		return "I am okay! (0 errors)", nil
	case b.errors < 3:
		return fmt.Sprintf("Private %s is seriously injured, but I have the rotation! (%d errors)", nick, b.errors), nil
	default:
		return fmt.Sprintf("I am a dead man, brother, you should escape, I'll delay them... (%d errors)", b.errors), nil
	}
}

func roll(_ context.Context, _ *bot, _ jmpp.Stanza, args string) (string, error) {
	sides := 6
	if args != "" {
		n, err := strconv.Atoi(args)
		if err != nil || n < 2 || n > 1_000_000 {
			return "A die has 2 to 1000000 sides.", nil
		}
		sides = n
	}
	return fmt.Sprintf("🎲 %d of %d", rand.IntN(sides)+1, sides), nil
}

// ping asks a server, as accounts have nothing to answer with: their devices come and go.
func ping(ctx context.Context, b *bot, s jmpp.Stanza, args string) (string, error) {
	whom := args
	if whom == "" {
		whom = s.Author()
	} else if jmpp.IsRoom(s.Source) {
		list, err := b.members(ctx, s.Source)
		if err != nil {
			return "", err
		}
		for _, m := range list {
			if strings.EqualFold(m.Nick, args) {
				whom = m.Address
			}
		}
	}
	domain := whom[strings.LastIndex(whom, "@")+1:]
	start := time.Now()
	_, err := b.client.Get(ctx, "jmpp:ping", domain, nil)
	var refusal *jmpp.Error
	if errors.As(err, &refusal) {
		return fmt.Sprintf("No pong from %s: %s.", domain, refusal.Text), nil
	} else if err != nil {
		return "", err
	}
	return fmt.Sprintf("Pong from %s - %.3f sec.", domain, time.Since(start).Seconds()), nil
}

func help(_ context.Context, b *bot, _ jmpp.Stanza, args string) (string, error) {
	if args != "" {
		c, known := b.commands[strings.ToLower(strings.TrimPrefix(args, prefix))]
		if !known {
			return "There is no such command.", nil
		}
		return fmt.Sprintf("%s\nSyntax:\n>>> %s", c.help, strings.TrimSpace(prefix+c.name+" "+c.syntax)), nil
	}
	lines := []string{"Full commands-list (Command prefix - '" + prefix + "'):"}
	for _, name := range slices.Sorted(maps.Keys(b.commands)) {
		lines = append(lines, prefix+name+" - "+b.commands[name].help)
	}
	return strings.Join(lines, "\n"), nil
}

func seen(_ context.Context, b *bot, s jmpp.Stanza, args string) (string, error) {
	if args == "" {
		return "Whom?", nil
	}
	at, known := b.seen[[2]string{s.Source, strings.ToLower(args)}]
	if !known {
		return "I have not heard from " + args + ".", nil
	}
	return fmt.Sprintf("%s spoke %s ago.", args, spell(time.Since(at))), nil
}

func who(ctx context.Context, b *bot, s jmpp.Stanza, _ string) (string, error) {
	if !jmpp.IsRoom(s.Source) {
		return "Just the two of us.", nil
	}
	list, err := b.members(ctx, s.Source)
	if err != nil {
		return "", err
	}
	names := make([]string, len(list))
	for i, m := range list {
		names[i] = m.Nick
	}
	return strings.Join(names, ", "), nil
}

type member struct{ Address, Nick, Role string }

func (b *bot) members(ctx context.Context, room string) ([]member, error) {
	answer, err := b.client.Get(ctx, "jmpp:room#members", room, nil)
	if err != nil {
		return nil, err
	}
	var list []member
	err = answer.This(&list)
	return slices.DeleteFunc(list, func(m member) bool { return m.Role == "banned" }), err
}

func botup(_ context.Context, b *bot, _ jmpp.Stanza, _ string) (string, error) {
	return "Bot's uptime: " + spell(time.Since(b.started)) + " - Working without restarts!", nil
}

func stat(_ context.Context, b *bot, _ jmpp.Stanza, _ string) (string, error) {
	var memory runtime.MemStats
	runtime.ReadMemStats(&memory)
	return strings.Join([]string{
		fmt.Sprintf("*// Session statistics (Pid: %d):", os.Getpid()),
		fmt.Sprintf("# Bot's uptime %s", spell(time.Since(b.started))),
		fmt.Sprintf("# Serve %d rooms", b.joined),
		fmt.Sprintf("# Obtained %d messages", b.obtained),
		fmt.Sprintf("# Executed %d commands", b.executed),
		fmt.Sprintf("# Sent %d messages", b.sent),
		fmt.Sprintf("# Happened %d errors", b.errors),
		fmt.Sprintf("# Used %.1f megabytes RAM", float64(memory.Sys)/(1<<20)),
	}, "\n"), nil
}

var toRussian, toLatin = layouts(
	"`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?@#$^&",
	"ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,\"№;:?",
)

func layouts(latin, russian string) (there, back map[rune]rune) {
	there, back = map[rune]rune{}, map[rune]rune{}
	keys := []rune(russian)
	for i, l := range []rune(latin) {
		there[l], back[keys[i]] = keys[i], l
	}
	return there, back
}

func turn(_ context.Context, b *bot, s jmpp.Stanza, args string) (string, error) {
	if args != "" {
		return retype(args), nil
	}
	last, known := b.last[[2]string{s.Source, s.Author()}]
	if !known {
		return "You have not said anything yet.", nil
	}
	return fmt.Sprintf("[%s] %s", last.at.Format(time.TimeOnly), retype(last.text)), nil
}

// retype goes by the majority of letters, as the layouts share the punctuation.
func retype(text string) string {
	balance := 0
	for _, r := range text {
		if unicode.Is(unicode.Cyrillic, r) {
			balance++
		} else if unicode.Is(unicode.Latin, r) {
			balance--
		}
	}
	table := toRussian
	if balance > 0 {
		table = toLatin
	}
	return strings.Map(func(r rune) rune {
		if key, found := table[r]; found {
			return key
		}
		return r
	}, text)
}
